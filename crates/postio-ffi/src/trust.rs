#[uniffi::export]
pub fn set_trust_anchors(certificates: Vec<Vec<u8>>) {
    tracing::info!(
        certificates = certificates.len(),
        "S/MIME trust anchors from the platform"
    );
    postio_session::signature::provide_anchors(certificates);
}
