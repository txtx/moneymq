use serde::{Deserialize, Serialize};

/// Network identifier for Solana x402 payments.
pub const NETWORK: &str = "solana";

/// Legacy v1 client payment header.
pub const X402_V1_PAYMENT_HEADER: &str = "X-PAYMENT";

/// Legacy v1 settlement response header.
pub const X402_V1_PAYMENT_RESPONSE_HEADER: &str = "X-PAYMENT-RESPONSE";

/// v2 client payment header.
pub const X402_V2_PAYMENT_HEADER: &str = "PAYMENT-SIGNATURE";

/// v2 payment-required header (server → client).
pub const X402_V2_PAYMENT_REQUIRED_HEADER: &str = "PAYMENT-REQUIRED";

/// v2 settlement response header.
pub const X402_V2_PAYMENT_RESPONSE_HEADER: &str = "PAYMENT-RESPONSE";

/// Back-compat alias for the legacy v1 payment header.
pub const X402_PAYMENT_HEADER: &str = X402_V1_PAYMENT_HEADER;

/// Back-compat alias for the legacy v1 payment-required header name used by
/// older x402 Solana integrations in this workspace.
pub const X402_PAYMENT_REQUIRED_HEADER: &str = "X-PAYMENT-REQUIRED";

/// Default RPC URLs per network.
pub fn default_rpc_url(network: &str) -> &'static str {
    match network {
        "devnet" => "https://api.devnet.solana.com",
        "localnet" => "http://localhost:8899",
        _ => "https://api.mainnet-beta.solana.com",
    }
}

/// Well-known program addresses.
pub mod programs {
    pub const TOKEN_PROGRAM: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
    pub const TOKEN_2022_PROGRAM: &str = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb";
    pub const ASSOCIATED_TOKEN_PROGRAM: &str = "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL";
    pub const SYSTEM_PROGRAM: &str = "11111111111111111111111111111111";
    pub const MEMO_PROGRAM: &str = "MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr";
}

/// Solana payment requirements normalized for the Rust client.
///
/// Canonical x402 v2 transports carry a `PaymentRequired` wrapper in the
/// `PAYMENT-REQUIRED` header, while legacy v1 transports carry a 402 JSON body.
/// This struct is the normalized Solana requirement entry selected from either
/// source.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentRequirements {
    /// Network identifier (e.g. "solana").
    pub network: String,

    /// Solana cluster: mainnet-beta, devnet, or localnet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cluster: Option<String>,

    /// Base58-encoded recipient public key.
    pub recipient: String,

    /// Amount in base units (lamports or token smallest unit).
    pub amount: String,

    /// Currency: "SOL", "USDC", or a mint address.
    pub currency: String,

    /// Token decimals (required for SPL tokens).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,

    /// Token program address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_program: Option<String>,

    /// Unique resource identifier for this payment.
    pub resource: String,

    /// Human-readable description of what is being paid for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,

    /// Maximum age in seconds for the payment to remain valid.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_age: Option<u64>,

    /// Server-provided recent blockhash.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recent_blockhash: Option<String>,

    /// If true, server pays transaction fees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fee_payer: Option<bool>,

    /// Server's fee payer public key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fee_payer_key: Option<String>,

    /// Extra protocol-specific data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<serde_json::Value>,
}

/// Solana scheme payload after the client signs a transaction.
///
/// This is the mechanism-specific payload nested inside the versioned transport
/// envelope:
/// - v1 envelope: sent in `X-PAYMENT`
/// - v2 envelope: sent in `PAYMENT-SIGNATURE`
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentPayload {
    /// Network identifier (must match requirements).
    pub network: String,

    /// The payment proof.
    #[serde(flatten)]
    pub proof: PaymentProof,
}

/// Payment proof — either a signed transaction or a confirmed signature.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PaymentProof {
    /// Client sends signed transaction bytes for server to broadcast.
    #[serde(rename = "transaction")]
    Transaction {
        /// Base64-encoded serialized signed transaction.
        transaction: String,
    },
    /// Client broadcasts and sends confirmed signature.
    #[serde(rename = "signature")]
    Signature {
        /// Base58-encoded transaction signature.
        signature: String,
    },
}

/// Server-side payment configuration for x402-protected resources.
#[derive(Debug, Clone)]
pub struct PaymentConfig {
    /// Base58-encoded recipient public key.
    pub recipient: String,
    /// Solana cluster.
    pub cluster: String,
    /// RPC URL (overrides default for the cluster).
    pub rpc_url: Option<String>,
    /// Currency: "SOL", "USDC", or a mint address.
    pub currency: String,
    /// Token decimals.
    pub decimals: Option<u8>,
    /// Token program address.
    pub token_program: Option<String>,
    /// Amount in base units.
    pub amount: String,
    /// Resource identifier.
    pub resource: String,
    /// Human-readable description.
    pub description: Option<String>,
    /// Maximum age in seconds for payment validity.
    pub max_age: Option<u64>,
}

impl PaymentConfig {
    /// Get the effective RPC URL.
    pub fn rpc_url(&self) -> String {
        self.rpc_url
            .clone()
            .unwrap_or_else(|| default_rpc_url(&self.cluster).to_string())
    }

    /// Get the effective token program.
    pub fn token_program(&self) -> &str {
        self.token_program
            .as_deref()
            .unwrap_or(programs::TOKEN_PROGRAM)
    }

    /// Build the `PaymentRequirements` to include in a 402 response.
    pub fn to_requirements(&self) -> PaymentRequirements {
        PaymentRequirements {
            network: NETWORK.to_string(),
            cluster: Some(self.cluster.clone()),
            recipient: self.recipient.clone(),
            amount: self.amount.clone(),
            currency: self.currency.clone(),
            decimals: self.decimals,
            token_program: self.token_program.clone(),
            resource: self.resource.clone(),
            description: self.description.clone(),
            max_age: self.max_age,
            recent_blockhash: None,
            fee_payer: None,
            fee_payer_key: None,
            extra: None,
        }
    }
}
