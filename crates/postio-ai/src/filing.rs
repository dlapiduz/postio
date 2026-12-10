use std::sync::Arc;

use postio_classify::{
    BodyMessage, FiledMessage, ModelLayer, NeedsAction, OwnText, ReasonKind, Unavailable,
};
use postio_model::Message;
use serde_json::Value;

use crate::client::{Model, Question};
use crate::schema::{Field, Kind, Schema};

const SCHEMA: Schema = Schema {
    name: "filing",
    fields: &[Field {
        name: "file",
        kind: Kind::Choice(&[
            "inbox",
            "promotion",
            "notification",
            "receipt",
            "shipping",
            "social",
        ]),
    }],
};

const ASKED: &str = "You help one person keep their inbox for mail that needs them. Say \
    where the email you are given belongs.\n\
    - \"inbox\": written by a person to them; anything that asks them to read, answer, \
    decide or act; anything about their health, money, home, school, work or a booking \
    that needs them; and anything you are unsure of.\n\
    - \"promotion\": marketing, offers, sales and recommendations.\n\
    - \"notification\": an automated update that needs nothing from them: activity, \
    summaries, reminders a service sends.\n\
    - \"receipt\": a confirmation of a payment or purchase.\n\
    - \"shipping\": a parcel's progress.\n\
    - \"social\": an update from a social network.\n\
    When unsure, answer \"inbox\".";

/// Answers only the filter question; the needs-action question goes to the detector. It is told
/// the sender's domain, never the address: what kind of sender matters, not who.
#[derive(Debug, Clone)]
pub struct FilingModel {
    model: Arc<dyn Model>,
}

impl FilingModel {
    pub fn new(model: Arc<dyn Model>) -> Self {
        Self { model }
    }
}

impl ModelLayer for FilingModel {
    fn filter(&self, message: &FiledMessage<'_>) -> Result<Option<ReasonKind>, Unavailable> {
        let mail = message.message;
        let answer = self
            .model
            .ask(&Question {
                schema: &SCHEMA,
                instructions: ASKED,
                data: &by_sender_domain_not_address(mail),
                account: Some(mail.account_id),
                image: None,
            })
            .map_err(|_| Unavailable)?;
        Ok(match answer.get("file").and_then(Value::as_str) {
            Some("promotion") => Some(ReasonKind::Promotion),
            Some("notification") => Some(ReasonKind::Notification),
            Some("receipt") => Some(ReasonKind::Receipt),
            Some("shipping") => Some(ReasonKind::Shipping),
            Some("social") => Some(ReasonKind::Social),
            _ => None,
        })
    }

    fn needs_action(
        &self,
        _: &BodyMessage<'_>,
        _: &OwnText<'_>,
    ) -> Result<Option<NeedsAction>, Unavailable> {
        Err(Unavailable)
    }
}

fn by_sender_domain_not_address(mail: &Message) -> String {
    let sender = mail.from.first();
    let name = sender.and_then(|from| from.name.as_deref()).unwrap_or("");
    let domain = sender
        .and_then(|from| from.address.rsplit_once('@'))
        .map_or("", |(_, domain)| domain);
    let mut text = format!(
        "From: {name} (at {domain})\nSubject: {}\n",
        mail.subject.as_deref().unwrap_or("")
    );
    if mail.list_id.is_some() {
        text.push_str("Sent to a mailing list.\n");
    }
    if let Some(preview) = &mail.preview {
        text.push('\n');
        text.push_str(preview);
    }
    text
}

#[cfg(test)]
mod tests {
    use postio_model::{AccountId, EmailAddress, MailboxId, MailboxRole};

    use super::*;
    use crate::System;
    use crate::fake::FakeSystemModel;

    fn letter() -> Message {
        let at = jiff::Timestamp::from_second(1_790_000_000).unwrap();
        let mut message = Message::new(AccountId::new(1), MailboxId::new(1), at);
        message.from = vec![EmailAddress::new(
            Some("Brightside Coffee"),
            "hello@brightside.example",
        )];
        message.subject = Some("New autumn roasts are here".to_owned());
        message.preview = Some("Free shipping this week.".to_owned());
        message.list_id = Some("<news.brightside.example>".to_owned());
        message
    }

    fn filed(answer: &str) -> (Result<Option<ReasonKind>, Unavailable>, FakeSystemModel) {
        let fake = FakeSystemModel::always(Ok(format!(r#"{{"file":"{answer}"}}"#)));
        let model = FilingModel::new(Arc::new(System::new(Arc::new(fake.clone()))));
        let message = letter();
        let answer = model.filter(&FiledMessage {
            message: &message,
            thread: None,
            role: MailboxRole::Inbox,
        });
        (answer, fake)
    }

    #[test]
    fn a_kind_files_the_message_and_inbox_keeps_it() {
        assert_eq!(filed("promotion").0, Ok(Some(ReasonKind::Promotion)));
        assert_eq!(filed("shipping").0, Ok(Some(ReasonKind::Shipping)));
        assert_eq!(filed("inbox").0, Ok(None));
    }

    #[test]
    fn the_model_is_told_the_sender_s_domain_never_its_address() {
        let (_, fake) = filed("inbox");
        let data = &fake.asks()[0].data;
        assert!(data.contains("(at brightside.example)"), "{data}");
        assert!(data.contains("Sent to a mailing list."), "{data}");
        assert!(!data.contains("hello@"), "{data}");
    }
}
