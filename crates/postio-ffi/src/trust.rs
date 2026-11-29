//! The certificates the platform trusts to sign mail, read by the frontend and pushed down: Rust
//! validates chains and the platform only observes its own store.

/// Replaces what is read from disk with these DER certificates. Call before opening a session: mail
/// checked earlier stays as it was checked.
#[uniffi::export]
pub fn set_trust_anchors(certificates: Vec<Vec<u8>>) {
    tracing::info!(
        certificates = certificates.len(),
        "S/MIME trust anchors from the platform"
    );
    postio_session::signature::provide_anchors(certificates);
}
