//! Focus, Today, digest, local-model, and vault request handlers for [`Inner::answer`].

use postio_client::protocol::{Req, Resp};

use crate::{Inner, compose, done, focus};

impl Inner {
    pub(super) async fn answer_focus(&self, request: Req) -> Resp {
        match request {
            Req::NeedsYou { now } => compose::needs_you(&self.wiring.database, now)
                .await
                .map_or_else(Resp::Failed, Resp::NeedsYou),
            Req::FocusCounts => compose::focus_counts(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::FocusCounts),
            Req::FollowUpsWaiting => compose::follow_ups_waiting(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::FollowUpsWaiting),
            Req::BillsDue => compose::bills_due(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::BillsDue),
            Req::OnTheWay { now } => compose::on_the_way(&self.wiring.database, now)
                .await
                .map_or_else(Resp::Failed, Resp::OnTheWay),
            Req::TodayWhy(messages) => focus::today_why(self, messages)
                .await
                .map_or_else(Resp::Failed, Resp::TodayWhy),
            Req::TodayOrder(messages) => focus::today_order(self, messages)
                .await
                .map_or_else(Resp::Failed, Resp::TodayOrder),
            Req::OrderReading(orders) => focus::order_reading(self, orders)
                .await
                .map_or_else(Resp::Failed, Resp::OrderReading),
            Req::DigestPreview { queries, since } => focus::rules::preview(self, &queries, since)
                .await
                .map_or_else(Resp::Failed, Resp::DigestPreview),
            Req::SaveDigestRule { replacing, rule } => {
                done(focus::rules::save(self, replacing, rule).await)
            }
            Req::TakeBackFilter { entry, kind } => done(
                match kind {
                    None => {
                        self.wiring
                            .focus
                            .pin(&self.wiring.database, &entry, false)
                            .await
                    }
                    Some(kind) => {
                        self.wiring
                            .focus
                            .stop_marker(&self.wiring.database, &entry, &kind, false)
                            .await
                    }
                }
                .map(|_| ())
                .map_err(postio_model::listing::StoreError::new),
            ),
            Req::DeleteDigestRule(name) => focus::rules::delete(self, name)
                .await
                .map_or_else(Resp::Failed, Resp::Count),
            Req::DigestLikeThis(message) => focus::like_this(self, message)
                .await
                .map_or_else(Resp::Failed, Resp::DigestLikeThis),
            Req::DescribeImage(attachment) => focus::describe_image(self, attachment)
                .await
                .map_or_else(Resp::Failed, Resp::ImageDescription),
            Req::RulesFromWords(sentence) => focus::rules::from_words(self, sentence)
                .await
                .map_or_else(Resp::Failed, Resp::RulesFromWords),
            Req::ComingUp(now) => focus::event::coming_up(self, now)
                .await
                .map_or_else(Resp::Failed, Resp::ComingUp),
            Req::EventFromProse(message) => focus::event::from_prose(self, message)
                .await
                .map_or_else(Resp::Failed, Resp::EventFromProse),
            Req::ContactFromSignature(message) => {
                focus::event::contact_from_signature(self, message)
                    .await
                    .map_or_else(Resp::Failed, Resp::ContactFromSignature)
            }
            Req::SaveFilterRules(rules) => done(focus::rules::save_filter_rules(self, rules).await),
            Req::UnsaveFilterRules(rules) => {
                done(focus::rules::unsave_filter_rules(self, rules).await)
            }
            Req::SuggestReply { message, draft } => focus::suggest_reply(self, message, draft)
                .await
                .map_or_else(Resp::Failed, Resp::SuggestReply),
            Req::Rewrite { style, text } => focus::rewrite(self, style, text)
                .await
                .map_or_else(Resp::Failed, Resp::Rewrite),
            Req::CatchUp { away } => focus::catch_me_up(self, away)
                .await
                .map_or_else(Resp::Failed, Resp::CaughtUp),
            Req::AskMail { question, query } => focus::ask_mail(self, question, query)
                .await
                .map_or_else(Resp::Failed, Resp::AskedMail),
            Req::SuggestQuery {
                words,
                saved,
                stamp,
            } => Resp::SuggestedQuery(focus::suggest_query(self, words, saved, stamp).await),
            Req::ModelInput => Resp::ModelInput(focus::last_model_input(self)),
            Req::ThreadSummary(message) => focus::thread_summary(self, message)
                .await
                .map_or_else(Resp::Failed, Resp::ThreadSummary),
            Req::AttachmentSummary(attachment) => focus::attachment_summary(self, attachment)
                .await
                .map_or_else(Resp::Failed, Resp::AttachmentSummary),
            Req::DigestSummary(delivery) => focus::digest_summary(self, delivery)
                .await
                .map_or_else(Resp::Failed, Resp::DigestSummary),
            Req::Watched(message) => focus::watched(self, message)
                .await
                .map_or_else(Resp::Failed, Resp::Watched),
            Req::DismissWarning(message) => focus::dismiss_warning(self, message)
                .await
                .map_or_else(Resp::Failed, |()| Resp::Done),
            Req::CanTranslate => Resp::Translates(focus::can_translate(self)),
            Req::TranslateMessage { message, target } => {
                focus::translate_message(self, message, target).await
            }
            Req::TranslateReply { answering, draft } => {
                focus::translate_reply(self, answering, draft).await
            }
            Req::EmbeddingProgress => focus::embedding_progress(self)
                .await
                .map_or_else(Resp::Failed, Resp::EmbeddingProgress),
            Req::Surfaced => focus::surfaced(self)
                .await
                .map_or_else(Resp::Failed, Resp::Surfaced),
            Req::Held(messages) => focus::digests::held(self, &messages)
                .await
                .map_or_else(Resp::Failed, Resp::Held),
            Req::DigestWaiting(rules) => focus::digests::waiting(self, &rules)
                .await
                .map_or_else(Resp::Failed, Resp::Counts),
            Req::DeliveryMessages(delivery) => focus::digests::delivery_messages(self, delivery)
                .await
                .map_or_else(Resp::Failed, Resp::Rows),
            Req::FilteredTabs => focus::filtered::tabs(self)
                .await
                .map_or_else(Resp::Failed, Resp::FilteredTabs),
            Req::Filtered {
                reason,
                offset,
                limit,
            } => focus::filtered::page(self, reason, offset, limit)
                .await
                .map_or_else(Resp::Failed, Resp::Filtered),
            Req::Vault { subject } => focus::vault::picture(self, subject)
                .await
                .map_or_else(Resp::Failed, Resp::Vault),
            Req::CaptureTask { project, task } => focus::vault::capture_task(self, project, task)
                .await
                .map_or_else(Resp::Failed, Resp::Captured),
            Req::CaptureNote { note, entry } => focus::vault::capture_note(self, note, entry)
                .await
                .map_or_else(Resp::Failed, Resp::Captured),
            Req::SweepPreview => match self.wiring.focus.config() {
                Some(config) => {
                    postio_session::focus::sweep_preview(&self.wiring.database, &config)
                        .await
                        .map_or_else(
                            |sentence| {
                                Resp::Failed(postio_model::listing::StoreError::new(sentence))
                            },
                            Resp::Count,
                        )
                }
                None => Resp::Failed(postio_model::listing::StoreError::new(
                    "Filtering the inbox needs Postio Focus",
                )),
            },
            _ => unreachable!("routed by answer::mod"),
        }
    }
}
