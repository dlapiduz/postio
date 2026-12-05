//! Layer 3: files a message away before its body exists, asked in order: the server's `$Junk`, the
//! table's subjects the person acts on, its automated senders, then headers. An invitation is never
//! filed on a guess and anything else stays in the inbox; a header not yet known is no evidence.

use postio_model::Flag;
use postio_model::promoted::{AUTO_SUBMITTED, PRECEDENCE_BULK, PRECEDENCE_JUNK};

use crate::input::FiledMessage;
use crate::outcome::{Layer, Reason, ReasonKind, SourceName};
use crate::rules::Rules;
use crate::senders::Kept;

pub(crate) enum Filing {
    File(Reason),
    Keep,
    Open,
}

pub(crate) fn filing(filed: &FiledMessage<'_>, rules: &dyn Rules) -> Filing {
    let message = filed.message;
    if message.flags.contains(&Flag::Junk) {
        return Filing::File(Reason {
            kind: ReasonKind::Spam,
            source: source_of(filed),
            layer: Layer::Server,
            waits_until: None,
        });
    }
    // An invitation is a real action: past the server's verdict, nothing here files one away.
    if filed.has_calendar() {
        return Filing::Open;
    }
    let automation = filed.automation().unwrap_or(0);
    let bulk = automation & (PRECEDENCE_BULK | PRECEDENCE_JUNK) != 0
        || (filed.unsubscribe_offered() == Some(true) && message.list_id.is_none());
    let kept = message
        .subject
        .as_deref()
        .and_then(|subject| rules.senders().keeping(subject, bulk));
    let waits_until = match kept {
        Some(Kept::Always) => return Filing::Keep,
        Some(Kept::Hours(hours)) => {
            Some(message.received_at + jiff::SignedDuration::from_hours(i64::from(hours)))
        }
        None => None,
    };
    match reason(filed, rules, automation, bulk) {
        Some(reason) => Filing::File(Reason {
            waits_until,
            ..reason
        }),
        None if kept.is_some() => Filing::Keep,
        None => Filing::Open,
    }
}

fn reason(
    filed: &FiledMessage<'_>,
    rules: &dyn Rules,
    automation: u8,
    bulk: bool,
) -> Option<Reason> {
    if let Some((sender, kind)) = filed
        .message
        .from
        .iter()
        .filter_map(|from| rules.senders().find(from))
        .find_map(|sender| Some((sender, sender.reason()?)))
    {
        return Some(Reason {
            kind,
            source: sender.source().cloned().or_else(|| source_of(filed)),
            layer: Layer::Senders,
            waits_until: None,
        });
    }
    let kind = if automation & AUTO_SUBMITTED != 0 {
        ReasonKind::Notification
    } else if bulk {
        ReasonKind::Promotion
    } else {
        return None;
    };
    Some(Reason {
        kind,
        source: source_of(filed),
        layer: Layer::Header,
        waits_until: None,
    })
}

fn source_of(filed: &FiledMessage<'_>) -> Option<SourceName> {
    let from = filed.message.from.first()?;
    from.name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .or_else(|| from.domain().map(str::to_ascii_lowercase))
        .map(SourceName)
}

#[cfg(test)]
mod tests {
    use postio_model::promoted::{PRECEDENCE_BULK, PromotedHeaders};
    use postio_model::{AccountId, EmailAddress, MailboxId, MailboxRole, Message};

    use super::*;
    use crate::senders::Senders;

    struct Shipped;

    impl Rules for Shipped {
        fn senders(&self) -> &Senders {
            Senders::shipped()
        }
    }

    fn statement(automation: u8) -> Message {
        let mut message =
            Message::new(AccountId::new(1), MailboxId::new(1), jiff::Timestamp::now());
        message.from = vec![EmailAddress::new(
            Some("Bank"),
            "statements@email.bank.example",
        )];
        message.promoted = Some(PromotedHeaders {
            unsubscribe_offered: false,
            automation,
        });
        message
    }

    fn filing_of(message: &Message) -> Filing {
        filing(
            &FiledMessage {
                message,
                thread: None,
                role: MailboxRole::Inbox,
            },
            &Shipped,
        )
    }

    fn filed(message: &Message) -> Option<Reason> {
        match filing_of(message) {
            Filing::File(reason) if reason.waits_until.is_none() => Some(reason),
            _ => None,
        }
    }

    fn from_a_machine(subject: &str, unsubscribe_offered: bool) -> Message {
        let mut message =
            Message::new(AccountId::new(1), MailboxId::new(1), jiff::Timestamp::now());
        message.from = vec![EmailAddress::new(
            Some("Service"),
            "no-reply@service.example",
        )];
        message.subject = Some(subject.to_owned());
        message.promoted = Some(PromotedHeaders {
            unsubscribe_offered,
            automation: 0,
        });
        message
    }

    fn waits(message: &Message) -> Option<jiff::SignedDuration> {
        match filing_of(message) {
            Filing::File(reason) => reason.waits_until.map(|until| until - message.received_at),
            _ => None,
        }
    }

    const A_DAY: Option<jiff::SignedDuration> = Some(jiff::SignedDuration::from_hours(24));

    #[test]
    fn time_sensitive_mail_from_a_no_reply_sender_waits_a_day_before_it_is_filed() {
        for subject in [
            "Confirm your email address",
            "Verify Your Explore Account",
            "Your verification code",
            "Reset your password",
            "Online Check-In reminder",
            "Important Information for Ada, Res#: 40213377",
            "Your flight from LAS",
            "Reservation confirmed for Wednesday, December 2",
            "Shipped 1 item: Home & Kitchen",
            "Your order has been delivered",
            "Out for delivery today",
            "Appointment reminder for Friday",
        ] {
            assert_eq!(waits(&from_a_machine(subject, false)), A_DAY, "{subject}");
        }
    }

    #[test]
    fn a_support_case_stays_in_the_inbox() {
        for subject in [
            "[Case 558201934410027] New correspondence added",
            "RE:[CASE 558201934410027] SES: Production Access",
            "You have opened a new Support case: 5582019344100",
        ] {
            assert!(
                matches!(filing_of(&from_a_machine(subject, false)), Filing::Keep),
                "{subject}"
            );
        }
    }

    #[test]
    fn alerts_statements_and_receipts_from_a_no_reply_sender_are_filed_at_once() {
        for subject in [
            "New login from macOS (Firefox)",
            "Your account eStatement is available",
            "Review Your Statement",
            "Your Thursday evening trip",
            "Pull request #2591 merged",
            "Protect your code with Push Protection",
        ] {
            assert_eq!(
                filed(&from_a_machine(subject, false)).map(|reason| reason.layer),
                Some(Layer::Senders),
                "{subject}"
            );
        }
    }

    #[test]
    fn bulk_mail_is_filed_at_once_unless_it_confirms_an_account() {
        assert!(
            filed(&from_a_machine("Your flight to the sun, from $99", true)).is_some(),
            "a fare sale is bulk mail"
        );
        assert_eq!(
            waits(&from_a_machine("Confirm your email address", true)),
            A_DAY,
            "a sign-up's confirmation is sent the way the newsletter will be"
        );
    }

    #[test]
    fn time_sensitive_mail_no_rule_would_file_stays() {
        let mut message = from_a_machine("Your order has shipped", false);
        message.from = vec![EmailAddress::new(Some("Shop"), "orders@shop.example")];

        assert!(matches!(filing_of(&message), Filing::Keep));
    }

    #[test]
    fn a_machine_the_table_gives_no_reason_is_left_to_the_headers() {
        assert_eq!(filed(&statement(0)), None, "a statement stays in the inbox");
        assert_eq!(
            filed(&statement(PRECEDENCE_BULK)).map(|reason| (reason.kind, reason.layer)),
            Some((ReasonKind::Promotion, Layer::Header)),
            "and its headers still decide"
        );
    }
}
