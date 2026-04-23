use std::str::FromStr;

use solana_hash::Hash;
use solana_instruction::{AccountMeta, Instruction};
use solana_keychain::SolanaSigner;
use solana_message::v0;
use solana_message::VersionedMessage;
use solana_pubkey::Pubkey;
use solana_rpc_client::rpc_client::RpcClient;
use solana_signature::Signature;
use solana_system_interface::instruction as system_instruction;
use solana_transaction::versioned::VersionedTransaction;

use crate::{
    error::Error,
    protocol::methods::solana::{
        programs, PaymentPayload, PaymentProof, PaymentRequirements, NETWORK,
    },
};

/// Build a payment transaction from x402 payment requirements.
///
/// Returns a `PaymentPayload` with the signed transaction,
/// ready to be serialized as the `X-PAYMENT` header value.
pub async fn build_payment(
    signer: &dyn SolanaSigner,
    rpc: &RpcClient,
    requirements: &PaymentRequirements,
) -> Result<PaymentPayload, Error> {
    let amount: u64 = requirements
        .amount
        .parse()
        .map_err(|_| Error::Other(format!("Invalid amount: {}", requirements.amount)))?;

    let signer_pubkey = signer.pubkey();

    let recipient = Pubkey::from_str(&requirements.recipient)
        .map_err(|e| Error::Other(format!("Invalid recipient: {e}")))?;

    let use_fee_payer =
        requirements.fee_payer.unwrap_or(false) && requirements.fee_payer_key.is_some();

    let fee_payer_pubkey = if use_fee_payer {
        let key = requirements.fee_payer_key.as_ref().unwrap();
        Some(Pubkey::from_str(key).map_err(|e| Error::Other(format!("Invalid fee payer: {e}")))?)
    } else {
        None
    };

    let mut instructions = Vec::new();

    // Compute budget — limit MUST come before price (server validates by index).
    instructions.push(compute_unit_limit_ix(200_000));
    instructions.push(compute_unit_price_ix(1));

    let cluster = requirements.cluster.as_deref();
    let mint = resolve_mint(&requirements.currency, cluster);

    if let Some(mint_str) = mint {
        build_spl_instructions(
            &mut instructions,
            &signer_pubkey,
            &recipient,
            mint_str,
            requirements,
            amount,
            fee_payer_pubkey.as_ref(),
        )?;
    } else {
        build_sol_instructions(&mut instructions, &signer_pubkey, &recipient, amount)?;
    }

    // Memo with random nonce — matches x402 TypeScript reference:
    // crypto.getRandomValues(16 bytes) → hex string, no signer accounts.
    {
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce)
            .map_err(|e| Error::Other(format!("Failed to generate nonce: {e}")))?;
        let memo_hex: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
        instructions.push(Instruction {
            program_id: Pubkey::from_str(programs::MEMO_PROGRAM)
                .map_err(|e| Error::Other(e.to_string()))?,
            accounts: vec![],
            data: memo_hex.into_bytes(),
        });
    }

    // Build v0 versioned transaction (matches x402 TypeScript reference).
    let blockhash = if let Some(bh) = &requirements.recent_blockhash {
        Hash::from_str(bh).map_err(|e| Error::Other(format!("Invalid blockhash: {e}")))?
    } else {
        rpc.get_latest_blockhash()
            .map_err(|e| Error::Rpc(e.to_string()))?
    };

    let actual_fee_payer = fee_payer_pubkey.unwrap_or(signer_pubkey);

    let v0_message = v0::Message::try_compile(
        &actual_fee_payer,
        &instructions,
        &[], // no address lookup tables
        blockhash,
    )
    .map_err(|e| Error::Other(format!("Failed to compile v0 message: {e}")))?;

    let versioned_message = VersionedMessage::V0(v0_message);

    // Create transaction with placeholder signatures.
    let num_signers = versioned_message.header().num_required_signatures as usize;
    let mut tx = VersionedTransaction {
        signatures: vec![Signature::default(); num_signers],
        message: versioned_message,
    };

    // Sign with the client's key (the transfer authority).
    let msg_bytes = tx.message.serialize();
    let sig_bytes = signer
        .sign_message(&msg_bytes)
        .await
        .map_err(|e| Error::Other(format!("Signing failed: {e}")))?;
    let sig = Signature::from(<[u8; 64]>::from(sig_bytes));

    let signer_index = tx
        .message
        .static_account_keys()
        .iter()
        .position(|k| k == &signer_pubkey)
        .ok_or_else(|| Error::Other("Signer not found in transaction accounts".to_string()))?;
    tx.signatures[signer_index] = sig;

    let serialized =
        bincode::serialize(&tx).map_err(|e| Error::Other(format!("Serialization failed: {e}")))?;
    let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &serialized);

    Ok(PaymentPayload {
        network: NETWORK.to_string(),
        proof: PaymentProof::Transaction {
            transaction: encoded,
        },
    })
}

/// Build a payment and return the base64-encoded v2 `PAYMENT-SIGNATURE`
/// header value, ready to use directly with the x402 protocol.
///
/// This encodes the canonical v2 wire format expected by x402 facilitators:
/// `base64({ x402Version: 2, accepted, payload, resource? })`
pub async fn build_payment_header(
    signer: &dyn SolanaSigner,
    rpc: &RpcClient,
    requirements: &PaymentRequirements,
) -> Result<String, Error> {
    let payload = build_payment(signer, rpc, requirements).await?;

    let tx_base64 = match &payload.proof {
        PaymentProof::Transaction { transaction } => transaction.clone(),
        PaymentProof::Signature { signature } => signature.clone(),
    };

    // Build the `accepted` field — echo back the selected PaymentRequirements
    // so the server knows which option we chose (required by x402 v2 facilitators).
    let accepted = serde_json::json!({
        "scheme": "exact",
        "network": requirements.cluster.as_deref().unwrap_or("solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp"),
        "amount": requirements.amount,
        "asset": requirements.currency,
        "payTo": requirements.recipient,
        "maxTimeoutSeconds": requirements.max_age.unwrap_or(300),
        "extra": {
            "feePayer": requirements.fee_payer_key,
        }
    });

    let envelope = serde_json::json!({
        "x402Version": 2,
        "payload": {
            "transaction": tx_base64,
        },
        "accepted": accepted,
        "resource": {
            "url": requirements.resource,
            "description": requirements.description,
        }
    });

    let json = serde_json::to_string(&envelope)
        .map_err(|e| Error::Other(format!("JSON serialization failed: {e}")))?;
    Ok(base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        json.as_bytes(),
    ))
}

/// Parse an x402 challenge from response headers and/or body.
///
/// Checks for:
/// 1. `X-PAYMENT-REQUIRED` header containing JSON `PaymentRequirements`
/// 2. Response body with `{ "accepts": [...] }` (x402-express format)
///
/// Returns `None` if no Solana x402 challenge is found.
pub fn parse_x402_challenge(
    headers: &[(String, String)],
    body: Option<&str>,
) -> Option<PaymentRequirements> {
    parse_x402_challenge_for_network(headers, body, None)
}

/// Parse an x402 challenge, preferring a specific Solana network.
///
/// `preferred_network` is a CAIP-2 chain ID (e.g. `"solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp"`)
/// or a shorthand (`"solana"` for mainnet). When `None`, defaults to mainnet.
pub fn parse_x402_challenge_for_network(
    headers: &[(String, String)],
    body: Option<&str>,
    preferred_network: Option<&str>,
) -> Option<PaymentRequirements> {
    // Try X-PAYMENT-REQUIRED header first
    if let Some(header) = headers.iter().find(|(k, _)| k == "x-payment-required") {
        if let Ok(req) = serde_json::from_str::<PaymentRequirements>(&header.1) {
            return Some(req);
        }
    }

    // Try response body (x402 v2 / x402-express format)
    if let Some(body) = body {
        if let Some(req) = parse_accepts_body(body, preferred_network) {
            return Some(req);
        }
    }

    None
}

/// x402-express response body format.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct X402ResponseBody {
    #[serde(default)]
    accepts: Vec<X402Accept>,
}

/// A single entry in the x402 `accepts` array.
///
/// Supports both x402-express format (`maxAmountRequired`) and x402 v2
/// format (`amount`). The `amount` alias handles the v2 schema used by
/// AgentCash/PaySponge endpoints.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct X402Accept {
    network: Option<String>,
    /// x402-express uses `maxAmountRequired`, x402 v2 uses `amount`.
    #[serde(alias = "amount")]
    max_amount_required: Option<String>,
    resource: Option<String>,
    description: Option<String>,
    pay_to: Option<String>,
    asset: Option<String>,
    max_timeout_seconds: Option<u64>,
    extra: Option<X402Extra>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct X402Extra {
    fee_payer: Option<String>,
    recent_blockhash: Option<String>,
    token_program: Option<String>,
    decimals: Option<u8>,
}

/// Solana mainnet CAIP-2 genesis hash.
const SOLANA_MAINNET_CAIP2: &str = "solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp";

/// Parse the x402 body `{ "accepts": [...] }` into `PaymentRequirements`.
///
/// `preferred_network` filters for a specific CAIP-2 chain (e.g.
/// `"solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp"` for mainnet). When `None`,
/// defaults to mainnet. Falls back to any Solana entry if the preferred
/// network isn't found. Picks the cheapest entry when multiple match.
fn parse_accepts_body(body: &str, preferred_network: Option<&str>) -> Option<PaymentRequirements> {
    let parsed: X402ResponseBody = serde_json::from_str(body).ok()?;

    let solana_accepts: Vec<_> = parsed
        .accepts
        .iter()
        .filter(|a| {
            a.network
                .as_deref()
                .is_some_and(|n| n.starts_with("solana"))
        })
        .collect();

    let preferred = preferred_network.unwrap_or(SOLANA_MAINNET_CAIP2);

    fn is_network_match(net: &str, preferred: &str) -> bool {
        net == preferred
            || (preferred == SOLANA_MAINNET_CAIP2 && net == "solana")
            || (preferred == "solana" && net == SOLANA_MAINNET_CAIP2)
    }

    fn parse_amount(a: &X402Accept) -> u64 {
        a.max_amount_required
            .as_deref()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(u64::MAX)
    }

    // Prefer the requested network, cheapest entry. Fall back to any Solana entry.
    let preferred_matches: Vec<_> = solana_accepts
        .iter()
        .filter(|a| {
            a.network
                .as_deref()
                .is_some_and(|n| is_network_match(n, preferred))
        })
        .collect();

    let accept = if !preferred_matches.is_empty() {
        preferred_matches
            .into_iter()
            .min_by_key(|a| parse_amount(a))
            .unwrap()
    } else {
        solana_accepts.iter().min_by_key(|a| parse_amount(a))?
    };

    let network_raw = accept.network.as_deref()?;

    // Map CAIP-2 chain IDs and shorthand names to cluster slugs.
    let cluster = match network_raw {
        "solana" => "mainnet-beta",
        "solana-devnet" => "devnet",
        // CAIP-2: solana:<genesis-hash>
        s if s.starts_with("solana:") => s,
        _ => network_raw,
    };

    let extra = accept.extra.as_ref();
    let decimals = extra.and_then(|e| e.decimals).unwrap_or(6);

    Some(PaymentRequirements {
        network: NETWORK.to_string(),
        cluster: Some(cluster.to_string()),
        recipient: accept.pay_to.clone().unwrap_or_default(),
        amount: accept.max_amount_required.clone().unwrap_or_default(),
        currency: accept.asset.clone().unwrap_or("SOL".to_string()),
        decimals: Some(decimals),
        token_program: extra.and_then(|e| e.token_program.clone()),
        resource: accept.resource.clone().unwrap_or_default(),
        description: accept.description.clone(),
        max_age: accept.max_timeout_seconds,
        recent_blockhash: extra.and_then(|e| e.recent_blockhash.clone()),
        fee_payer: extra.and_then(|e| e.fee_payer.as_ref()).map(|_| true),
        fee_payer_key: extra.and_then(|e| e.fee_payer.clone()),
        extra: None,
    })
}

// ── Compute budget instructions ──

fn compute_unit_price_ix(micro_lamports: u64) -> Instruction {
    let program_id = Pubkey::from_str("ComputeBudget111111111111111111111111111111").unwrap();
    let mut data = vec![3u8]; // SetComputeUnitPrice discriminator
    data.extend_from_slice(&micro_lamports.to_le_bytes());
    Instruction {
        program_id,
        accounts: vec![],
        data,
    }
}

fn compute_unit_limit_ix(units: u32) -> Instruction {
    let program_id = Pubkey::from_str("ComputeBudget111111111111111111111111111111").unwrap();
    let mut data = vec![2u8]; // SetComputeUnitLimit discriminator
    data.extend_from_slice(&units.to_le_bytes());
    Instruction {
        program_id,
        accounts: vec![],
        data,
    }
}

// ── Private helpers ──

fn build_sol_instructions(
    instructions: &mut Vec<Instruction>,
    signer_pubkey: &Pubkey,
    recipient: &Pubkey,
    amount: u64,
) -> Result<(), Error> {
    instructions.push(system_instruction::transfer(
        signer_pubkey,
        recipient,
        amount,
    ));
    Ok(())
}

fn build_spl_instructions(
    instructions: &mut Vec<Instruction>,
    signer_pubkey: &Pubkey,
    recipient: &Pubkey,
    spl: &str,
    requirements: &PaymentRequirements,
    amount: u64,
    fee_payer: Option<&Pubkey>,
) -> Result<(), Error> {
    let mint = Pubkey::from_str(spl).map_err(|e| Error::Other(format!("Invalid mint: {e}")))?;
    let token_program = Pubkey::from_str(
        requirements
            .token_program
            .as_deref()
            .unwrap_or(programs::TOKEN_PROGRAM),
    )
    .map_err(|e| Error::Other(format!("Invalid token program: {e}")))?;
    let decimals = requirements.decimals.unwrap_or(6);

    let source_ata = get_associated_token_address(signer_pubkey, &mint, &token_program);
    let dest_ata = get_associated_token_address(recipient, &mint, &token_program);

    // Don't create the destination ATA — the x402 facilitator handles that.
    // The server expects TransferChecked at instruction index 2.

    instructions.push(transfer_checked_ix(
        &token_program,
        &source_ata,
        &mint,
        &dest_ata,
        signer_pubkey,
        amount,
        decimals,
    ));

    Ok(())
}

/// Derive the Associated Token Account address (PDA).
fn get_associated_token_address(owner: &Pubkey, mint: &Pubkey, token_program: &Pubkey) -> Pubkey {
    let ata_program = Pubkey::from_str(programs::ASSOCIATED_TOKEN_PROGRAM).unwrap();
    let seeds = &[owner.as_ref(), token_program.as_ref(), mint.as_ref()];
    Pubkey::find_program_address(seeds, &ata_program).0
}

/// Build a CreateAssociatedTokenAccountIdempotent instruction.
fn create_associated_token_account_idempotent(
    payer: &Pubkey,
    owner: &Pubkey,
    mint: &Pubkey,
    token_program: &Pubkey,
) -> Instruction {
    let ata = get_associated_token_address(owner, mint, token_program);
    let ata_program = Pubkey::from_str(programs::ASSOCIATED_TOKEN_PROGRAM).unwrap();
    let system_program = Pubkey::from_str(programs::SYSTEM_PROGRAM).unwrap();

    Instruction {
        program_id: ata_program,
        accounts: vec![
            AccountMeta::new(*payer, true),
            AccountMeta::new(ata, false),
            AccountMeta::new_readonly(*owner, false),
            AccountMeta::new_readonly(*mint, false),
            AccountMeta::new_readonly(system_program, false),
            AccountMeta::new_readonly(*token_program, false),
        ],
        data: vec![1], // CreateIdempotent discriminator
    }
}

/// Build a TransferChecked instruction.
fn transfer_checked_ix(
    token_program: &Pubkey,
    source: &Pubkey,
    mint: &Pubkey,
    destination: &Pubkey,
    authority: &Pubkey,
    amount: u64,
    decimals: u8,
) -> Instruction {
    let mut data = vec![12u8];
    data.extend_from_slice(&amount.to_le_bytes());
    data.push(decimals);

    Instruction {
        program_id: *token_program,
        accounts: vec![
            AccountMeta::new(*source, false),
            AccountMeta::new_readonly(*mint, false),
            AccountMeta::new(*destination, false),
            AccountMeta::new_readonly(*authority, true),
        ],
        data,
    }
}

/// Resolve a currency to an optional mint address.
///
/// Returns `None` for native SOL, or `Some(mint_address)` for SPL tokens.
fn resolve_mint<'a>(currency: &'a str, cluster: Option<&str>) -> Option<&'a str> {
    match currency.to_uppercase().as_str() {
        "SOL" => None,
        "USDC" => Some(match cluster {
            Some("devnet") => "4zMMC9srt5Ri5X14GAgXhaHii3GnPAEERYPJgZJDncDU",
            _ => "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
        }),
        "PYUSD" => Some(match cluster {
            Some("devnet") => "CXk2AMBfi3TwaEL2468s6zP8xq9NxTXjp9gjMgzeUynM",
            _ => "2b1kV6DkPAnxd5ixfnxCpjxmKwqjjaYmCZfHsFu24GXo",
        }),
        _ => Some(currency),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_x402_express_body() {
        let body = r#"{
            "x402Version": 1,
            "error": "X-PAYMENT header is required",
            "accepts": [{
                "scheme": "exact",
                "network": "solana-devnet",
                "maxAmountRequired": "1000",
                "resource": "http://localhost:3402/x402/joke",
                "description": "A random joke",
                "payTo": "CXhrFZJLKqjzmP3sjYLcF4dTeXWKCy9e2SXXZ2Yo6MPY",
                "maxTimeoutSeconds": 60,
                "asset": "4zMMC9srt5Ri5X14GAgXhaHii3GnPAEERYPJgZJDncDU",
                "extra": { "feePayer": "6AfzJJo1KfhNWKe56wa5EWszTNQ7B1W5Kfh5SY2JkRGQ" }
            }]
        }"#;

        let req = parse_accepts_body(body, None).unwrap();
        assert_eq!(req.amount, "1000");
        assert_eq!(
            req.recipient,
            "CXhrFZJLKqjzmP3sjYLcF4dTeXWKCy9e2SXXZ2Yo6MPY"
        );
        assert_eq!(req.cluster.as_deref(), Some("devnet"));
        assert_eq!(req.fee_payer, Some(true));
        assert_eq!(
            req.fee_payer_key.as_deref(),
            Some("6AfzJJo1KfhNWKe56wa5EWszTNQ7B1W5Kfh5SY2JkRGQ")
        );
        assert_eq!(req.currency, "4zMMC9srt5Ri5X14GAgXhaHii3GnPAEERYPJgZJDncDU");
    }

    #[test]
    fn parse_x402_express_body_no_solana() {
        let body = r#"{ "accepts": [{ "network": "base-sepolia" }] }"#;
        assert!(parse_accepts_body(body, None).is_none());
    }

    #[test]
    fn parse_x402_header_format() {
        let json = serde_json::json!({
            "network": "solana",
            "recipient": "CXhrFZJLKqjzmP3sjYLcF4dTeXWKCy9e2SXXZ2Yo6MPY",
            "amount": "10000",
            "currency": "USDC",
            "resource": "/api/v1/data",
            "decimals": 6
        });

        let headers = vec![("x-payment-required".to_string(), json.to_string())];

        let req = parse_x402_challenge(&headers, None).unwrap();
        assert_eq!(req.amount, "10000");
        assert_eq!(req.currency, "USDC");
    }

    #[test]
    fn parse_x402_challenge_from_body() {
        let body = r#"{
            "x402Version": 1,
            "accepts": [{
                "network": "solana",
                "maxAmountRequired": "5000",
                "payTo": "abc123",
                "asset": "SOL",
                "resource": "/test"
            }]
        }"#;

        let headers: Vec<(String, String)> = vec![];
        let req = parse_x402_challenge(&headers, Some(body)).unwrap();
        assert_eq!(req.amount, "5000");
        assert_eq!(req.recipient, "abc123");
        assert_eq!(req.cluster.as_deref(), Some("mainnet-beta"));
    }

    #[test]
    fn parse_x402_v2_body_with_amount_field() {
        // x402 v2 (AgentCash/PaySponge) uses `amount` instead of `maxAmountRequired`,
        // and CAIP-2 network IDs like `solana:5eykt4...`.
        let body = r#"{
            "x402Version": 2,
            "accepts": [
                {
                    "scheme": "exact",
                    "network": "eip155:8453",
                    "amount": "10000",
                    "asset": "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913",
                    "payTo": "0x325bdF6F7efAB24a2210c48c1b64cAb2eAe1d430"
                },
                {
                    "scheme": "exact",
                    "network": "solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp",
                    "amount": "10000",
                    "asset": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                    "payTo": "6cvgmdrsVxyiuPzqMCSBnS7fAmA5Mk2VG4BcfVhC8jdC",
                    "maxTimeoutSeconds": 300,
                    "extra": {
                        "feePayer": "AepWpq3GQwL8CeKMtZyKtKPa7W91Coygh3ropAJapVdU",
                        "decimals": 6,
                        "recentBlockhash": "DXCiqUErQnmFfuX1Wc9db3iHakDv3JMVP3DpmnUagq2i",
                        "tokenProgram": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
                    }
                }
            ]
        }"#;

        let headers: Vec<(String, String)> = vec![];
        let req = parse_x402_challenge(&headers, Some(body)).unwrap();
        assert_eq!(
            req.amount, "10000",
            "should parse `amount` field from v2 accepts"
        );
        assert_eq!(
            req.recipient,
            "6cvgmdrsVxyiuPzqMCSBnS7fAmA5Mk2VG4BcfVhC8jdC"
        );
        assert_eq!(req.currency, "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v");
        assert_eq!(
            req.cluster.as_deref(),
            Some("solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp")
        );
        assert_eq!(req.fee_payer, Some(true));
        assert_eq!(
            req.fee_payer_key.as_deref(),
            Some("AepWpq3GQwL8CeKMtZyKtKPa7W91Coygh3ropAJapVdU")
        );
        assert_eq!(
            req.recent_blockhash.as_deref(),
            Some("DXCiqUErQnmFfuX1Wc9db3iHakDv3JMVP3DpmnUagq2i")
        );
        assert_eq!(
            req.token_program.as_deref(),
            Some("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA")
        );
    }

    #[test]
    fn parse_x402_challenge_prefers_header() {
        let header_json = serde_json::json!({
            "network": "solana",
            "recipient": "from-header",
            "amount": "100",
            "currency": "SOL",
            "resource": "/test"
        });
        let headers = vec![("x-payment-required".to_string(), header_json.to_string())];
        let body = r#"{ "accepts": [{ "network": "solana", "payTo": "from-body", "maxAmountRequired": "999", "asset": "SOL", "resource": "/test" }] }"#;

        let req = parse_x402_challenge(&headers, Some(body)).unwrap();
        assert_eq!(req.recipient, "from-header");
        assert_eq!(req.amount, "100");
    }

    #[test]
    fn parse_accepts_prefers_mainnet_over_devnet() {
        let body = r#"{
            "accepts": [
                {
                    "network": "solana:EtWTRABZaYq6iMfeYKouRu166VU2xqa1",
                    "amount": "1000",
                    "payTo": "devnet-recipient",
                    "asset": "devnet-usdc"
                },
                {
                    "network": "solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp",
                    "amount": "5000",
                    "payTo": "mainnet-recipient",
                    "asset": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"
                }
            ]
        }"#;

        // Default (None) should prefer mainnet
        let req = parse_accepts_body(body, None).unwrap();
        assert_eq!(req.recipient, "mainnet-recipient");
        assert_eq!(req.amount, "5000");

        // Explicitly requesting mainnet
        let req = parse_accepts_body(body, Some(SOLANA_MAINNET_CAIP2)).unwrap();
        assert_eq!(req.recipient, "mainnet-recipient");

        // Explicitly requesting devnet
        let req =
            parse_accepts_body(body, Some("solana:EtWTRABZaYq6iMfeYKouRu166VU2xqa1")).unwrap();
        assert_eq!(req.recipient, "devnet-recipient");
        assert_eq!(req.amount, "1000");
    }

    #[test]
    fn parse_accepts_picks_cheapest_on_same_network() {
        let body = r#"{
            "accepts": [
                {
                    "network": "solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp",
                    "amount": "10000000",
                    "payTo": "expensive",
                    "asset": "USDC"
                },
                {
                    "network": "solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp",
                    "amount": "1000",
                    "payTo": "cheap",
                    "asset": "USDC"
                }
            ]
        }"#;

        let req = parse_accepts_body(body, None).unwrap();
        assert_eq!(req.recipient, "cheap");
        assert_eq!(req.amount, "1000");
    }

    #[test]
    fn parse_invalid_returns_none() {
        assert!(parse_accepts_body("not json", None).is_none());
        assert!(parse_x402_challenge(&[], None).is_none());
        assert!(parse_x402_challenge(&[], Some("garbage")).is_none());
    }

    #[test]
    fn resolve_mint_known_symbols() {
        assert_eq!(resolve_mint("SOL", None), None);
        assert_eq!(resolve_mint("sol", None), None);
        assert_eq!(
            resolve_mint("USDC", None),
            Some("EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v")
        );
        assert_eq!(
            resolve_mint("USDC", Some("devnet")),
            Some("4zMMC9srt5Ri5X14GAgXhaHii3GnPAEERYPJgZJDncDU")
        );
    }

    #[test]
    fn resolve_mint_passthrough() {
        let addr = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
        assert_eq!(resolve_mint(addr, None), Some(addr));
    }
}
