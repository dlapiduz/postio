//! What surrounds the body in the Mac's message window, composed by the functions GTK's open
//! message uses so the two windows word a message alike. Swift lays it out and words nothing.

use postio_core::CommandId;
use postio_model::listing::MailStore as _;
use postio_model::{EmailAddress, MessageId};
use postio_ui::focus_dialog;

use crate::Session;
use crate::focus_list::{FocusRowActionFfi, LabelPillFfi, MarkerLineFfi};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FocusPersonFfi {
    pub name: Option<String>,
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FocusFieldFfi {
    pub field: String,
    pub people: Vec<FocusPersonFfi>,
    /// How many more there are, said: "and 4 others".
    pub more: Option<String>,
    /// Everyone in it, for the tooltip.
    pub all: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FocusVerbFfi {
    pub command: String,
    pub label: String,
    /// Whether it moves into More in a window narrower than the fold.
    pub folds: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FocusAttachmentFfi {
    /// The part, as `save_part` and `open_part` name it.
    pub id: i64,
    /// Its file name, or its type when the sender gave none.
    pub name: String,
    /// Its size, in the words the reader uses: "48 KB".
    pub size: String,
    /// The name a save offers it under, made safe to write (`postio_ui::reader::parts::save_name`).
    pub save_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FocusMessageViewFfi {
    pub message: i64,
    /// Its subject, or "(no subject)".
    pub subject: String,
    /// "Message 5 of 60", with the account when several are enabled. Where
    /// the message stands in its thread is the controller's kicker.
    pub position: String,
    pub labels: Vec<LabelPillFfi>,
    pub add_label: FocusRowActionFfi,
    pub fields: Vec<FocusFieldFfi>,
    /// When it was sent: "Today, 15:22".
    pub date: String,
    pub marker: Option<MarkerLineFfi>,
    pub dismiss: FocusRowActionFfi,
    /// The sentence a model flagged, with the verb that dismisses it. Absent is not an
    /// all-clear: most mail was never asked about.
    pub warning: Option<crate::ThreadBannerFfi>,
    pub actions: Vec<FocusVerbFfi>,
    pub more: Option<FocusRowActionFfi>,
    pub attachments: Vec<FocusAttachmentFfi>,
    pub signed: Option<SignedMarkFfi>,
    /// The one-time code the reader can show, when detected.
    pub validation_code: Option<String>,
    /// The contextual action's words, shared with the row.
    pub copy_code_label: String,
    /// The label for the code itself, shared with the row.
    pub code_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SignedMarkFfi {
    pub label: String,
    pub accessible_name: String,
    pub command: String,
}

#[uniffi::export]
impl Session {
    /// Shown from row `index` of `total`; `message` is the row's own or one `[` or `]` stepped to.
    /// A store read, so never on the main actor.
    pub fn focus_message_view(&self, message: i64, index: u32, total: u32) -> FocusMessageViewFfi {
        let row = self.focus_row_of(message);
        crate::session::blocking(async {
            let reading = self.reading_of(message).await;
            self.focus_message_answers(message, index, total, row, reading.as_ref())
                .await
        })
    }
}

impl Session {
    pub(crate) fn focus_row_of(&self, message: i64) -> Option<crate::FocusRowFfi> {
        // The marker is the list row's: found by the message, not by `index`, which counts messages
        // where the list also draws digest rows.
        self.focus_driver()
            .row_of(message)
            .filter(|row| row.id == message)
    }

    /// Everything a pane draws of `message` -- its body, its row, its send
    /// state -- on one reader turn of the store's owner. `None` with no
    /// store to ask.
    pub(crate) async fn reading_of(
        &self,
        message: i64,
    ) -> Option<postio_client::protocol::Reading> {
        self.client()?
            .readings(vec![MessageId::new(message)], self.is_offline())
            .await
            .ok()
            .and_then(|mut readings| readings.pop())
    }

    pub(crate) async fn focus_message_answers(
        &self,
        message: i64,
        index: u32,
        total: u32,
        row: Option<crate::FocusRowFfi>,
        reading: Option<&postio_client::protocol::Reading>,
    ) -> FocusMessageViewFfi {
        let id = MessageId::new(message);
        let client = self.client();
        let summary = match &client {
            Some(client) => client
                .message_rows(vec![id])
                .await
                .ok()
                .and_then(|rows| rows.into_iter().next()),
            None => None,
        };
        let thread = summary.as_ref().and_then(|summary| summary.thread);
        let warned = match &client {
            Some(client) => client.watched(id).await.ok().and_then(|seen| seen.warning),
            None => None,
        };
        let warning = warned.map(|sentence| {
            let key = postio_ui::hints::key(&self.keymap(), CommandId::DismissWarning)
                .map(|key| postio_ui::hints::short(&key));
            let banner = postio_ui::reader::watched::banner(&sentence, key);
            crate::ThreadBannerFfi {
                text: banner.text,
                action: banner.action,
                key: banner.key,
            }
        });
        let labels = match (&client, thread) {
            (Some(client), Some(thread)) => client
                .thread_labels(vec![thread])
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|(_, label)| LabelPillFfi {
                    name: label.name,
                    color: label.color,
                })
                .collect(),
            _ => Vec::new(),
        };
        let account = match (&client, reading.and_then(|r| r.row.as_deref())) {
            (Some(client), Some(row)) => {
                let accounts = client.accounts().await.unwrap_or_default();
                let enabled: Vec<_> = accounts.iter().filter(|account| account.enabled).collect();
                (enabled.len() > 1)
                    .then(|| {
                        enabled
                            .iter()
                            .find(|account| account.id == row.account_id)
                            .map(|account| account.address.address.clone())
                    })
                    .flatten()
            }
            _ => None,
        };

        let send_state = reading.and_then(|reading| reading.send_state);
        let from_today = self.focus_driver().section() == postio_focus::Section::Today;
        let place = focus_dialog::origin_line(from_today, total as usize).map_or_else(
            || focus_dialog::position_line(index as usize, total as usize, 1, 0, true, send_state),
            str::to_owned,
        );
        let position = focus_dialog::with_account(&place, account.as_deref());

        let envelope = reading.and_then(|reading| reading.row.as_deref());
        let subject = postio_ui::reader::header::subject_text(
            envelope
                .and_then(|row| row.subject.as_deref())
                .or_else(|| summary.as_ref().and_then(|s| s.subject.as_deref())),
        );
        let mut fields = Vec::new();
        let mut date = String::new();
        let mut attachments = Vec::new();
        if let Some(envelope) = envelope {
            if let Some(field) = field(
                focus_dialog::FIELD_FROM,
                &envelope.from[..envelope.from.len().min(1)],
            ) {
                fields.push(field);
            }
            fields.extend(field(focus_dialog::FIELD_TO, &envelope.to));
            fields.extend(field(focus_dialog::FIELD_CC, &envelope.cc));
            date = postio_ui::focus_row::message_date(
                envelope.date.unwrap_or(envelope.received_at),
                (postio_ui::clock::now()).clone(),
            );
            attachments = chips(
                envelope.content_type.as_deref(),
                &envelope.body,
                &envelope.attachments,
            );
        }

        let (actions, more) = match focus_dialog::send_verbs(send_state) {
            Some(verbs) => (
                focus_dialog::SEND_TOOLBAR
                    .iter()
                    .filter(|verb| verbs.contains(&verb.command))
                    .map(|verb| FocusVerbFfi {
                        command: verb.command.to_string(),
                        label: verb.label.to_owned(),
                        folds: false,
                    })
                    .collect(),
                None,
            ),
            None => (
                focus_dialog::open_toolbar(self.can_translate())
                    .iter()
                    .filter(|verb| verb.command != CommandId::MoreActions)
                    .map(|verb| FocusVerbFfi {
                        command: verb.command.to_string(),
                        label: verb.label.to_owned(),
                        folds: focus_dialog::FOLDED.contains(&verb.command),
                    })
                    .collect(),
                focus_dialog::open_toolbar(self.can_translate())
                    .iter()
                    .find(|verb| verb.command == CommandId::MoreActions)
                    .map(|verb| action(verb.command, verb.label)),
            ),
        };

        FocusMessageViewFfi {
            message,
            subject,
            position,
            labels,
            add_label: action(CommandId::AddLabel, focus_dialog::ADD_LABEL),
            fields,
            date,
            marker: row.and_then(|row| row.marker),
            dismiss: action(CommandId::DismissMarker, focus_dialog::DISMISS),
            warning,
            actions,
            more,
            attachments,
            signed: reading.and_then(|reading| {
                let mark = reading.authenticity.mark?;
                let address = envelope
                    .and_then(|envelope| envelope.from.first())
                    .map_or("", |from| from.address.as_str());
                Some(SignedMarkFfi {
                    label: mark.label().to_owned(),
                    accessible_name: mark.accessible_name(address),
                    command: CommandId::ViewSource.to_string(),
                })
            }),
            validation_code: summary
                .as_ref()
                .and_then(|summary| summary.validation_code.clone()),
            copy_code_label: postio_ui::reader::header::COPY_CODE.to_owned(),
            code_label: postio_ui::reader::header::CODE_LABEL.to_owned(),
        }
    }
}

pub(crate) fn chips(
    content_type: Option<&str>,
    body: &postio_model::MessageBody,
    attachments: &[postio_model::Attachment],
) -> Vec<FocusAttachmentFfi> {
    chip_nodes(content_type, body, attachments)
        .into_iter()
        .filter_map(|node| {
            Some(FocusAttachmentFfi {
                id: node.attachment?.get(),
                name: node.label().to_owned(),
                size: postio_ui::format::human_size(node.size),
                save_name: postio_ui::reader::parts::save_name(&node),
            })
        })
        .collect()
}

pub(crate) fn chip_nodes(
    content_type: Option<&str>,
    body: &postio_model::MessageBody,
    attachments: &[postio_model::Attachment],
) -> Vec<postio_ui::reader::parts::Node> {
    let root = postio_ui::reader::parts::root_type(content_type, body, attachments);
    postio_ui::reader::parts::tree(&root, attachments)
        .into_iter()
        .filter(postio_ui::reader::parts::Node::is_leaf)
        .filter(|node| !(node.mime.starts_with("text/") && node.filename.is_none()))
        .filter(|node| node.attachment.is_some())
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OpenChoicesFfi {
    pub links: Vec<OpenLinkFfi>,
    pub parts: Vec<FocusAttachmentFfi>,
    pub nothing: Option<String>,
    pub save: String,
    pub save_all: String,
    /// The heading over asking a model what each part says; `None` where no model can answer.
    pub whats_in_it: Option<String>,
    /// `None` where no model takes images, and for a message with no picture attached.
    pub describe: Option<DescribeOfferFfi>,
}

/// The heading over asking a model to describe a picture, and the parts that are pictures.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DescribeOfferFfi {
    pub heading: String,
    pub attachments: Vec<i64>,
}

/// A model's statements about an attachment, or the sentence that says why there are none.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AttachmentSaidFfi {
    Said {
        title: String,
        statements: Vec<AttachmentStatementFfi>,
    },
    Notice {
        words: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AttachmentStatementFfi {
    pub text: String,
    /// "Page 3", as search names the passage.
    pub place: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OpenLinkFfi {
    pub words: String,
    /// Where it goes, in full: `http`, `https` or `mailto`.
    pub target: String,
}

fn action(command: CommandId, label: &str) -> FocusRowActionFfi {
    FocusRowActionFfi {
        command: command.to_string(),
        label: label.to_owned(),
    }
}

/// `None` when nobody is in it: a message with no Cc has no Cc line.
fn field(name: &str, addresses: &[EmailAddress]) -> Option<FocusFieldFfi> {
    use postio_ui::reader::header::{RECIPIENTS_SHOWN, address_list, others};
    if addresses.is_empty() {
        return None;
    }
    let people = addresses
        .iter()
        .take(RECIPIENTS_SHOWN)
        .map(|address| FocusPersonFfi {
            name: address
                .name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned),
            address: address.address.clone(),
        })
        .collect();
    Some(FocusFieldFfi {
        field: name.to_owned(),
        people,
        more: (addresses.len() > RECIPIENTS_SHOWN)
            .then(|| others(addresses.len() - RECIPIENTS_SHOWN)),
        all: address_list(addresses),
    })
}

impl crate::Session {
    pub(crate) fn pictures(&self, message: &postio_model::Message) -> Vec<i64> {
        if !self.focus_config().describes_images() {
            return Vec::new();
        }
        chip_nodes(
            message.content_type.as_deref(),
            &message.body,
            &message.attachments,
        )
        .into_iter()
        .filter(|node| node.mime.to_ascii_lowercase().starts_with("image/"))
        .filter_map(|node| Some(node.attachment?.get()))
        .collect()
    }
}
