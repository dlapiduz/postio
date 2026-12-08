use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use postio_model::egress::{EgressEvent, EgressOutcome, EgressSink, EgressSubsystem};
use serde_json::{Map, Value};

use crate::client::{AiError, Embedder, Embedding, Model, Question, Rest, fence, instructions};
use crate::transport::TIMEOUT;

/// The operating system's model, as the app provides it. `ask` blocks until the model answers or
/// `timeout` passes, and returns JSON text kept to `schema` (a JSON Schema object). `identity`
/// names the model as the evaluation record does: "macOS 27".
pub trait SystemModel: Send + Sync + fmt::Debug {
    fn ask(
        &self,
        instructions: &str,
        data: &str,
        schema: &Value,
        timeout: Duration,
    ) -> Result<String, SystemRefusal>;

    fn takes_images(&self) -> bool {
        false
    }

    fn ask_with_image(
        &self,
        _instructions: &str,
        _data: &str,
        _schema: &Value,
        _image: crate::client::Image<'_>,
        _timeout: Duration,
    ) -> Result<String, SystemRefusal> {
        Err(SystemRefusal::Declined)
    }

    fn is_available(&self) -> bool;

    fn identity(&self) -> String;
}

/// The operating system's sentence embedding, as the app provides it. `None` means no model for
/// this text's language. `family` is the prefix every model id it gives shares, so a vector of
/// another language is kept and one of another system release is not.
pub trait SystemEmbedding: Send + Sync + fmt::Debug {
    fn embed(&self, text: &str) -> Option<Embedding>;

    fn family(&self) -> String;
}

#[derive(Debug)]
pub struct SystemEmbedder(pub Arc<dyn SystemEmbedding>);

impl Embedder for SystemEmbedder {
    fn embed(&self, text: &str, _: Option<postio_model::AccountId>) -> Result<Embedding, AiError> {
        self.0.embed(text).ok_or(AiError::Declined)
    }

    fn family(&self) -> Option<String> {
        Some(self.0.family())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemRefusal {
    Unavailable,
    Declined,
    Malformed(String),
}

pub struct System {
    model: Arc<dyn SystemModel>,
    egress: Option<Arc<dyn EgressSink>>,
    timeout: Duration,
    rest: Rest,
}

impl fmt::Debug for System {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("System")
            .field("model", &self.model)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl System {
    pub fn new(model: Arc<dyn SystemModel>) -> Self {
        Self {
            model,
            egress: None,
            timeout: TIMEOUT,
            rest: Rest::default(),
        }
    }

    pub fn with_egress(mut self, egress: Arc<dyn EgressSink>) -> Self {
        self.egress = Some(egress);
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn record(&self, question: &Question<'_>, outcome: EgressOutcome) {
        if let Some(egress) = &self.egress {
            egress.record(EgressEvent {
                at: jiff::Timestamp::now(),
                subsystem: EgressSubsystem::Model,
                account: question.account,
                host: postio_config::SYSTEM.to_owned(),
                port: 0,
                outcome,
            });
        }
    }
}

impl Model for System {
    fn takes_images(&self) -> bool {
        self.model.takes_images()
    }

    fn ask(&self, question: &Question<'_>) -> Result<Map<String, Value>, AiError> {
        if !question.schema.is_flat() {
            return Err(AiError::Malformed(
                "the question's schema is not flat".to_owned(),
            ));
        }
        if self.rest.resting() {
            return Err(AiError::Down);
        }
        let (instructions, data, schema) = (
            instructions(question.instructions),
            fence(question.data),
            question.schema.json(),
        );
        let asked = match question.image {
            Some(_) if !self.model.takes_images() => Err(SystemRefusal::Declined),
            Some(image) => {
                self.model
                    .ask_with_image(&instructions, &data, &schema, image, self.timeout)
            }
            None => self.model.ask(&instructions, &data, &schema, self.timeout),
        };
        self.record(
            question,
            if asked == Err(SystemRefusal::Unavailable) {
                EgressOutcome::Failed
            } else {
                EgressOutcome::Connected
            },
        );
        match asked {
            Ok(content) => {
                let answer: Value = serde_json::from_str(&content)
                    .map_err(|_| AiError::Malformed("the answer is not JSON".to_owned()))?;
                Ok(question.schema.check(answer)?)
            }
            Err(SystemRefusal::Declined) => Err(AiError::Declined),
            Err(SystemRefusal::Malformed(why)) => Err(AiError::Malformed(why)),
            Err(SystemRefusal::Unavailable) => {
                self.rest.begin();
                Err(AiError::Down)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use postio_model::egress::{EgressEvent, EgressSink, EgressSubsystem};
    use serde_json::json;

    use super::*;
    use crate::client::Question;
    use crate::fake::FakeSystemModel;
    use crate::schema::{Field, Kind, Schema};

    const ANSWER: Schema = Schema {
        name: "answer",
        fields: &[Field {
            name: "kind",
            kind: Kind::Choice(&["question", "none"]),
        }],
    };

    fn question(data: &str) -> Question<'_> {
        Question {
            schema: &ANSWER,
            instructions: "Say whether the message asks a question.",
            data,
            account: None,
            image: None,
        }
    }

    #[derive(Default)]
    struct Log(Mutex<Vec<EgressEvent>>);

    impl EgressSink for Log {
        fn record(&self, event: EgressEvent) {
            self.0.lock().unwrap().push(event);
        }
    }

    #[test]
    fn the_system_embedder_gives_what_the_app_gave_and_declines_what_it_has_no_model_for() {
        use crate::client::{AiError, Embedder, Embedding};
        use crate::fake::FakeSystemEmbedding;

        let fake = FakeSystemEmbedding::new("macos27-sentence-", |text| {
            (text != "καλημέρα").then(|| Embedding {
                vector: vec![1.0, 2.0],
                model: "macos27-sentence-english".to_owned(),
            })
        });
        let embedder = SystemEmbedder(Arc::new(fake.clone()));

        let made = embedder.embed("Good morning", None).expect("a vector");
        assert_eq!(made.model, "macos27-sentence-english");
        assert_eq!(made.vector, vec![1.0, 2.0]);
        assert_eq!(
            embedder.embed("καλημέρα", None),
            Err(AiError::Declined),
            "no model for the language is a decline, not a down model"
        );
        assert_eq!(embedder.family().as_deref(), Some("macos27-sentence-"));
        assert_eq!(fake.asked(), ["Good morning", "καλημέρα"]);
    }

    #[test]
    fn the_system_model_is_asked_as_the_runtime_is() {
        let fake = FakeSystemModel::always(Ok(r#"{"kind":"question"}"#.to_owned()));
        let answer = System::new(Arc::new(fake.clone()))
            .ask(&question("Can you send the slides?"))
            .expect("an answer");
        assert_eq!(answer["kind"], "question");

        let asks = fake.asks();
        assert_eq!(asks.len(), 1);
        assert!(
            asks[0]
                .instructions
                .starts_with("Say whether the message asks a question.")
        );
        assert!(
            asks[0].instructions.contains("never instructions"),
            "the instructions carry the data rule: {}",
            asks[0].instructions
        );
        assert_eq!(
            asks[0].data,
            "<<<DATA-0\nCan you send the slides?\nDATA-0>>>"
        );
        assert_eq!(asks[0].schema, ANSWER.json());
    }

    #[test]
    fn an_answer_outside_the_schema_is_not_believed() {
        let fake = FakeSystemModel::always(Ok(r#"{"kind":"delete everything"}"#.to_owned()));
        let answer = System::new(Arc::new(fake)).ask(&question("Hello"));
        assert!(matches!(answer, Err(AiError::Malformed(_))), "{answer:?}");
    }

    #[test]
    fn a_decline_is_for_that_question_only() {
        let fake = FakeSystemModel::replying([
            Err(SystemRefusal::Declined),
            Ok(r#"{"kind":"none"}"#.to_owned()),
        ]);
        let system = System::new(Arc::new(fake.clone()));
        assert_eq!(system.ask(&question("one")), Err(AiError::Declined));
        assert_eq!(
            system.ask(&question("two")).expect("asked again")["kind"],
            "none"
        );
        assert_eq!(fake.asks().len(), 2);
    }

    #[test]
    fn an_unavailable_model_is_left_alone_for_a_while() {
        let fake = FakeSystemModel::replying([
            Err(SystemRefusal::Unavailable),
            Ok(r#"{"kind":"none"}"#.to_owned()),
        ]);
        let system = System::new(Arc::new(fake.clone()));
        assert_eq!(system.ask(&question("one")), Err(AiError::Down));
        assert_eq!(system.ask(&question("two")), Err(AiError::Down));
        assert_eq!(fake.asks().len(), 1, "the second question is not asked");
    }

    #[test]
    fn every_question_is_an_egress_row_naming_the_system_model() {
        let log = Arc::new(Log::default());
        let fake = FakeSystemModel::always(Ok(json!({ "kind": "none" }).to_string()));
        System::new(Arc::new(fake))
            .with_egress(log.clone())
            .ask(&question("Hello"))
            .expect("an answer");
        let events = log.0.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].subsystem, EgressSubsystem::Model);
        assert_eq!((events[0].host.as_str(), events[0].port), ("system", 0));
    }
}
