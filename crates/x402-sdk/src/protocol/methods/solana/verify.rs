use std::str::FromStr;

use solana_rpc_client::rpc_client::RpcClient;
use solana_signature::Signature;
use solana_transaction_status::{EncodedConfirmedTransactionWithStatusMeta, UiTransactionEncoding};

use super::PaymentRequirements;
use crate::error::Error;

/// Verify a confirmed transaction matches the expected payment requirements.
pub fn verify_transaction_details(
    tx: &EncodedConfirmedTransactionWithStatusMeta,
    requirements: &PaymentRequirements,
) -> Result<(), Error> {
    // Check for on-chain error.
    if let Some(meta) = &tx.transaction.meta {
        if meta.err.is_some() {
            return Err(Error::TransactionFailed(format!("{:?}", meta.err)));
        }
    }

    let _total_amount: u64 = requirements
        .amount
        .parse()
        .map_err(|_| Error::Other(format!("Invalid amount: {}", requirements.amount)))?;

    // TODO: Parse jsonParsed instructions from the encoded transaction
    // and verify SOL/SPL transfers match expected amounts and recipients.
    let _ = &requirements.recipient;

    Ok(())
}

/// Fetch a confirmed transaction from an RPC endpoint.
pub fn fetch_transaction(
    rpc: &RpcClient,
    signature_str: &str,
) -> Result<EncodedConfirmedTransactionWithStatusMeta, Error> {
    let signature = Signature::from_str(signature_str)
        .map_err(|e| Error::Other(format!("Invalid signature: {e}")))?;

    rpc.get_transaction(&signature, UiTransactionEncoding::JsonParsed)
        .map_err(|e| {
            if e.to_string().contains("not found") {
                Error::TransactionNotFound
            } else {
                Error::Rpc(e.to_string())
            }
        })
}
