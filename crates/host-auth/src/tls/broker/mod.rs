//! Host-owned, TLS-1.3-server-only signing over a private same-user IPC connection.
//! The wire carries only a transcript hash, never an arbitrary signing message.
//! Host lifecycle wiring and the signing store remain the embedding owner's job.
mod client;
mod server;
#[cfg(windows)]
mod windows;

pub use client::TlsServerSigningKey;
pub use server::SigningBroker;

use anyhow::{ensure, Result};
use std::time::Duration;

const VERSION: u8 = 1;
const TIMEOUT: Duration = Duration::from_secs(5);
const CONTEXT: &[u8] = b"TLS 1.3, server CertificateVerify\0";
const PREFIX_LEN: usize = 64 + CONTEXT.len();

fn signing_message(hash: &[u8]) -> Result<Vec<u8>> {
    ensure!(matches!(hash.len(), 32 | 48), "invalid TLS transcript hash");
    let mut message = vec![b' '; 64];
    message.extend_from_slice(CONTEXT);
    message.extend_from_slice(hash);
    Ok(message)
}

fn transcript_hash(message: &[u8]) -> Result<&[u8]> {
    ensure!(
        matches!(message.len(), n if n == PREFIX_LEN + 32 || n == PREFIX_LEN + 48)
            && message[..64] == [b' '; 64]
            && &message[64..PREFIX_LEN] == CONTEXT,
        "only TLS 1.3 server CertificateVerify is allowed"
    );
    Ok(&message[PREFIX_LEN..])
}

#[cfg(test)]
mod tests;
