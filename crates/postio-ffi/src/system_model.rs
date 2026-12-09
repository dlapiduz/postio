use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum SystemModelError {
    #[error("the model is not available")]
    Unavailable,
    #[error("the model would not answer this question")]
    Declined,
    #[error("{message}")]
    Malformed { message: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for SystemModelError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Malformed {
            message: error.reason,
        }
    }
}

/// `ask` blocks its caller, a Rust thread off the runtime, until the model answers or
/// `timeout_ms` passes. `schema` is a JSON Schema object; the answer is JSON text kept to it.
#[uniffi::export(with_foreign)]
pub trait SystemModelFfi: Send + Sync {
    fn ask(
        &self,
        instructions: String,
        data: String,
        schema: String,
        timeout_ms: u64,
    ) -> Result<String, SystemModelError>;

    fn takes_images(&self) -> bool;

    fn ask_with_image(
        &self,
        instructions: String,
        data: String,
        schema: String,
        mime_type: String,
        image: Vec<u8>,
        timeout_ms: u64,
    ) -> Result<String, SystemModelError>;

    fn is_available(&self) -> bool;

    fn identity(&self) -> String;
}

fn refusal(error: SystemModelError) -> postio_ai::SystemRefusal {
    match error {
        SystemModelError::Unavailable => postio_ai::SystemRefusal::Unavailable,
        SystemModelError::Declined => postio_ai::SystemRefusal::Declined,
        SystemModelError::Malformed { message } => postio_ai::SystemRefusal::Malformed(message),
    }
}

pub(crate) struct Provided(pub(crate) Arc<dyn SystemModelFfi>);

impl std::fmt::Debug for Provided {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Provided")
    }
}

impl postio_ai::SystemModel for Provided {
    fn ask(
        &self,
        instructions: &str,
        data: &str,
        schema: &serde_json::Value,
        timeout: Duration,
    ) -> Result<String, postio_ai::SystemRefusal> {
        self.0
            .ask(
                instructions.to_owned(),
                data.to_owned(),
                schema.to_string(),
                u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
            )
            .map_err(refusal)
    }

    fn takes_images(&self) -> bool {
        self.0.takes_images()
    }

    fn ask_with_image(
        &self,
        instructions: &str,
        data: &str,
        schema: &serde_json::Value,
        image: postio_ai::Image<'_>,
        timeout: Duration,
    ) -> Result<String, postio_ai::SystemRefusal> {
        self.0
            .ask_with_image(
                instructions.to_owned(),
                data.to_owned(),
                schema.to_string(),
                image.mime.to_owned(),
                image.bytes.to_vec(),
                u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
            )
            .map_err(refusal)
    }

    fn is_available(&self) -> bool {
        self.0.is_available()
    }

    fn identity(&self) -> String {
        self.0.identity()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct TallyFfi {
    pub right: u32,
    pub wrong_marks: u32,
    pub missed: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct EvaluationFfi {
    pub messages: u32,
    pub model: TallyFfi,
    pub without_model: TallyFfi,
    pub fell_back: u32,
    pub passes: bool,
}

impl From<postio_ai::evaluation::Tally> for TallyFfi {
    fn from(tally: postio_ai::evaluation::Tally) -> Self {
        Self {
            right: tally.right,
            wrong_marks: tally.wrong_marks,
            missed: tally.missed,
        }
    }
}

#[cfg(feature = "testing")]
fn measured(evaluation: postio_ai::evaluation::Evaluation) -> EvaluationFfi {
    EvaluationFfi {
        messages: evaluation.messages,
        model: evaluation.model.into(),
        without_model: evaluation.without_model.into(),
        fell_back: evaluation.fell_back,
        passes: evaluation.passes(),
    }
}

/// E1 for the filter question: `model` against the guards and rules alone on the labelled set.
#[cfg(feature = "testing")]
#[uniffi::export]
pub fn evaluate_filing(model: Arc<dyn SystemModelFfi>) -> EvaluationFfi {
    measured(postio_ai::evaluation::filing(system(model)))
}

#[cfg(feature = "testing")]
fn system(model: Arc<dyn SystemModelFfi>) -> Arc<postio_ai::System> {
    Arc::new(postio_ai::System::new(Arc::new(Provided(model))))
}

/// E1 for the needs-action question: `model` against the built-in detector on the labelled set.
#[cfg(feature = "testing")]
#[uniffi::export]
pub fn evaluate_needs_action(model: Arc<dyn SystemModelFfi>) -> EvaluationFfi {
    measured(postio_ai::evaluation::needs_action(system(model)))
}

/// E1 for the order of Needs you: `model` against the rule order on the labelled lists.
#[cfg(feature = "testing")]
#[uniffi::export]
pub fn evaluate_pressing(model: Arc<dyn SystemModelFfi>) -> EvaluationFfi {
    measured(postio_ai::evaluation::pressing(system(model)))
}

/// E1 for the follow-up question: `model` against bringing nothing back, on the labelled set.
#[cfg(feature = "testing")]
#[uniffi::export]
pub fn evaluate_follow_ups(model: Arc<dyn SystemModelFfi>) -> EvaluationFfi {
    measured(postio_ai::evaluation::follow_ups(system(model)))
}

/// E1 for the scam question: `model` against warning on nothing, judged mostly on false alarms.
#[cfg(feature = "testing")]
#[uniffi::export]
pub fn evaluate_scam_warnings(model: Arc<dyn SystemModelFfi>) -> EvaluationFfi {
    measured(postio_ai::evaluation::scam_warnings(system(model)))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use postio_ai::{SystemModel, SystemRefusal};

    use super::*;

    struct Swiftish {
        reply: Result<String, SystemModelError>,
        asked: Mutex<Vec<(String, u64)>>,
    }

    impl SystemModelFfi for Swiftish {
        fn ask(
            &self,
            _: String,
            _: String,
            schema: String,
            timeout_ms: u64,
        ) -> Result<String, SystemModelError> {
            self.asked.lock().unwrap().push((schema, timeout_ms));
            self.reply.clone()
        }

        fn takes_images(&self) -> bool {
            true
        }

        fn ask_with_image(
            &self,
            _: String,
            _: String,
            schema: String,
            mime_type: String,
            image: Vec<u8>,
            timeout_ms: u64,
        ) -> Result<String, SystemModelError> {
            self.asked
                .lock()
                .unwrap()
                .push((format!("{schema} {mime_type} {}", image.len()), timeout_ms));
            self.reply.clone()
        }

        fn is_available(&self) -> bool {
            true
        }

        fn identity(&self) -> String {
            "macOS 27".to_owned()
        }
    }

    fn provided(reply: Result<String, SystemModelError>) -> (Provided, Arc<Swiftish>) {
        let swift = Arc::new(Swiftish {
            reply,
            asked: Mutex::default(),
        });
        (Provided(swift.clone()), swift)
    }

    #[test]
    fn the_schema_crosses_as_json_text_and_the_deadline_in_milliseconds() {
        let (model, swift) = provided(Ok(r#"{"kind":"none"}"#.to_owned()));
        let schema = serde_json::json!({ "type": "object" });
        let answer = model.ask("Say.", "data", &schema, Duration::from_secs(30));
        assert_eq!(answer.as_deref(), Ok(r#"{"kind":"none"}"#));
        assert_eq!(
            swift.asked.lock().unwrap().as_slice(),
            [(r#"{"type":"object"}"#.to_owned(), 30_000)]
        );
    }

    #[test]
    fn an_image_crosses_with_its_type_and_the_mac_says_whether_it_takes_one() {
        let (model, swift) = provided(Ok(r#"{"description":"A harbor."}"#.to_owned()));
        assert!(model.takes_images());
        let schema = serde_json::json!({ "type": "object" });
        let image = postio_ai::Image {
            mime: "image/png",
            bytes: b"png!",
        };
        let answer = model.ask_with_image("Say.", "data", &schema, image, Duration::from_secs(30));
        assert_eq!(answer.as_deref(), Ok(r#"{"description":"A harbor."}"#));
        assert_eq!(
            swift.asked.lock().unwrap().as_slice(),
            [(r#"{"type":"object"} image/png 4"#.to_owned(), 30_000)]
        );
    }

    #[test]
    fn each_refusal_from_swift_keeps_its_meaning() {
        for (from_swift, meant) in [
            (SystemModelError::Unavailable, SystemRefusal::Unavailable),
            (SystemModelError::Declined, SystemRefusal::Declined),
            (
                SystemModelError::Malformed {
                    message: "no JSON".to_owned(),
                },
                SystemRefusal::Malformed("no JSON".to_owned()),
            ),
        ] {
            let (model, _) = provided(Err(from_swift));
            let answer = model.ask("Say.", "data", &serde_json::json!({}), Duration::ZERO);
            assert_eq!(answer, Err(meant));
        }
    }
}
