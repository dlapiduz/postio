use postio_account::backend::BackendError;

use io_jmap::client::JmapClientStdError;

/// `UidValidityChanged` never comes out of here: JMAP ids have no generations (ADR 0018 Q2).
pub(crate) fn backend_error(context: &str, error: JmapClientStdError) -> BackendError {
    match error {
        JmapClientStdError::Io(source) => BackendError::Io {
            context: context.to_owned(),
            reason: source.to_string(),
        },
        other => {
            let reason = other.to_string();
            if reads_as_throttling(&reason) {
                return BackendError::RateLimited {
                    retry_after: None,
                    reason,
                };
            }
            // A session fetch failing with an auth status is a credential problem, not a retry.
            if reason.contains("401") || reason.contains("403") {
                BackendError::Auth {
                    account: String::new(),
                    reason,
                }
            } else {
                BackendError::Protocol { reason }
            }
        }
    }
}

fn reads_as_throttling(reason: &str) -> bool {
    const PHRASES: &[&str] = &[
        "429",
        "too many requests",
        "urn:ietf:params:jmap:error:limit",
    ];
    let lowered = reason.to_ascii_lowercase();
    PHRASES.iter().any(|phrase| lowered.contains(phrase))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_asking_us_to_slow_down_is_rate_limiting_not_a_protocol_failure() {
        for reason in [
            "HTTP status 429 Too Many Requests",
            "request failed: urn:ietf:params:jmap:error:limit (maxConcurrentRequests)",
        ] {
            assert!(reads_as_throttling(reason), "{reason:?}");
        }
        assert!(!reads_as_throttling(
            "HTTP status 500 Internal Server Error"
        ));
    }
}
