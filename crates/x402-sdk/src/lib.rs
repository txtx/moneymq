//! Solana payment method for the x402 (HTTP 402) protocol.
//!
//! This crate implements Solana-based payments for the x402 protocol,
//! where a server responds with HTTP 402 Payment Required and the client
//! builds and submits a payment transaction to unlock the resource.
//!
//! # Features
//!
//! - `server` — Server-side verification and middleware (enabled by default)
//! - `client` — Client-side transaction building and HTTP retry (enabled by default)

pub mod protocol;

#[cfg(feature = "client")]
pub mod client;

pub mod error;

// Re-export crates callers need to use with the payment builder.
pub use solana_keychain;
pub use solana_rpc_client;
