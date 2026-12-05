//! Focus's filing pass (spec 007 T102): classifies each arrival in the transaction that files it,
//! then holds it under its digest or archives it with the move queued.
//! A user-written rule wins over a guessed reason. With no Archive folder, filtered mail stays in
//! the inbox so the decision and the list agree.
//! At most four statements per arrival; a message no rule would act on costs no read.

use postio_classify::{Digests, Facts, Layer, Outcome, ReasonKind, Rules, Senders};
use postio_config::{FocusConfig, FocusFilter};
use postio_model::{AccountId, EmailAddress, MailboxId, MailboxRole, MessageId, ThreadId};
use postio_storage::Connection;
use postio_storage::actions::{self, Relocation};
use postio_storage::repository::{
    CorrespondentRepository, DigestRepository, FilterDecision, FilterDecisionRepository,
    FilterLayer, FilterReason, IdentityRepository, MailboxRepository, MessageRepository,
    ReminderRepository, ThreadRepository,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::facts::Known;
use super::{FiledMessage, FilingEffects, FilingPass};
use crate::drain::SyncError;

/// A classifier's filing stage; `BuiltIn` is Postio's own.
/// An implementation must be monotone in its facts: answering `true` to a question can only keep
/// mail where it is. The pass relies on it to skip reads.
pub trait Classifier: Send + Sync + std::fmt::Debug {
    fn at_filing(&self, message: &FiledMessage<'_>, facts: &dyn Facts) -> Outcome;
}

#[derive(Debug, Clone, Default)]
pub struct BuiltIn {
    digests: Digests,
}

impl BuiltIn {
    pub fn from_config(config: &FocusConfig) -> Self {
        let applicable = config.applicable_digests();
        BuiltIn {
            digests: Digests::new(
                applicable
                    .iter()
                    .map(|(rule, _)| (rule.name.as_str(), rule.queries.as_slice())),
                jiff::ZonedDateTime::now().date(),
            ),
        }
    }
}

impl Classifier for BuiltIn {
    fn at_filing(&self, message: &FiledMessage<'_>, facts: &dyn Facts) -> Outcome {
        postio_classify::at_filing(message, facts, self)
    }
}

impl Rules for BuiltIn {
    fn senders(&self) -> &Senders {
        Senders::shipped()
    }

    fn digests(&self) -> &Digests {
        &self.digests
    }
}

#[derive(Debug, Clone)]
pub struct FocusFiling {
    classifier: Arc<dyn Classifier>,
    filtering: bool,
    filter: FocusFilter,
    blocked: BTreeSet<String>,
    filtered_out: BTreeMap<String, String>,
}

impl Default for FocusFiling {
    fn default() -> Self {
        FocusFiling::with_classifier(Arc::new(BuiltIn::default()))
    }
}

impl FocusFiling {
    pub fn from_config(config: &FocusConfig) -> Self {
        FocusFiling::with_classifier(Arc::new(BuiltIn::from_config(config))).configured(config)
    }

    pub fn with_classifier(classifier: Arc<dyn Classifier>) -> Self {
        FocusFiling {
            classifier,
            filtering: true,
            filter: FocusFilter::default(),
            blocked: BTreeSet::new(),
            filtered_out: BTreeMap::new(),
        }
    }

    pub fn configured(mut self, config: &FocusConfig) -> Self {
        self.filtering = config.filtering;
        self.filter = config.filter.clone();
        self.blocked = config.blocked_addresses();
        self.filtered_out = config.filtered_out_addresses();
        self
    }

    fn blocks(&self, message: &postio_model::Message) -> bool {
        !self.blocked.is_empty()
            && message
                .from
                .iter()
                .any(|sender| self.blocked.contains(&sender.address.to_lowercase()))
    }

    fn filtered_out_by(&self, message: &postio_model::Message) -> Option<&str> {
        message.from.iter().find_map(|sender| {
            self.filtered_out
                .get(&sender.address.to_lowercase())
                .map(String::as_str)
        })
    }

    fn acts(&self, outcome: &Outcome) -> bool {
        outcome.hold.is_some() || (self.filtering && outcome.filter.is_some())
    }

    pub fn reads() -> Vec<String> {
        vec![
            IdentityRepository::explain_own_addresses().to_owned(),
            CorrespondentRepository::explain_written_to(1),
            ThreadRepository::explain_took_part().to_owned(),
            MailboxRepository::explain_by_role(),
            ReminderRepository::explain_standing_on(2),
        ]
    }

    /// `own` is the person's own domains, read by the first arrival that needs them and shared by
    /// the rest.
    async fn decide(
        &self,
        transaction: &Connection,
        filed: &FiledMessage<'_>,
        own: &mut Option<Arc<BTreeSet<String>>>,
    ) -> Result<Outcome, SyncError> {
        let never = |address: &EmailAddress| self.filter.never_filters(address);
        let senders = &filed.message.from;
        let mut known = Known::new(senders, filed.thread, &never);
        let optimistic = self.classifier.at_filing(filed, known.assuming(false));
        if !self.acts(&optimistic) {
            return Ok(optimistic);
        }
        loop {
            let outcome = self.classifier.at_filing(filed, known.assuming(true));
            let wanted = known.wanted();
            if wanted.is_empty() {
                return Ok(outcome);
            }
            if wanted.own_domain {
                if own.is_none() {
                    *own = Some(Arc::new(own_domains(transaction).await?));
                }
                known.own_domains = own.clone();
            }
            if wanted.wrote_to {
                known.written = Some(written_to(transaction, senders).await?);
            }
            if wanted.took_part
                && let Some(thread) = filed.thread
            {
                known.took_part = Some(ThreadRepository::new(transaction).took_part(thread).await?);
            }
        }
    }
}

async fn own_domains(transaction: &Connection) -> Result<BTreeSet<String>, SyncError> {
    Ok(IdentityRepository::new(transaction)
        .own_addresses()
        .await?
        .iter()
        .filter_map(EmailAddress::domain)
        .map(str::to_ascii_lowercase)
        .collect())
}

async fn written_to(
    transaction: &Connection,
    senders: &[EmailAddress],
) -> Result<BTreeSet<String>, SyncError> {
    Ok(CorrespondentRepository::new(transaction)
        .written_to(senders)
        .await?
        .into_iter()
        .collect())
}

struct Decided {
    reason: FilterReason,
    source: Option<String>,
    layer: FilterLayer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FilingMoment {
    Arrival,
    Sweep,
}

#[derive(Default)]
struct Plan<'m> {
    blocks: Vec<&'m postio_model::Message>,
    holds: Vec<(MessageId, postio_classify::RuleName)>,
    filings: Vec<(&'m postio_model::Message, Decided, MailboxId)>,
    deferred: Vec<MessageId>,
    settled: Vec<MessageId>,
}

const RESUME_BATCH: u32 = 50;

impl FocusFiling {
    /// A sweep of the inbox: filtering with every guard, and no digest rule or block, since those
    /// act on later arrivals; a block offers its own move (`Command::BlockSweep`).
    pub fn sweeping(config: &FocusConfig) -> Self {
        let mut config = config.clone();
        config.digests.clear();
        let mut pass = FocusFiling::from_config(&config);
        pass.blocked.clear();
        pass.filtered_out.clear();
        pass
    }

    /// Which of `filed` this pass would file away, writing nothing; decides exactly as `file_away`,
    /// so the preview count is what the sweep moves.
    pub async fn would_file_away(
        &self,
        connection: &Connection,
        filed: &[FiledMessage<'_>],
    ) -> Result<Vec<MessageId>, SyncError> {
        let plan = self.plan(connection, filed, FilingMoment::Sweep).await?;
        Ok(plan
            .blocks
            .iter()
            .map(|message| message.id)
            .chain(plan.filings.iter().map(|(message, _, _)| message.id))
            .collect())
    }

    pub async fn outcomes(
        &self,
        connection: &Connection,
        filed: &[FiledMessage<'_>],
    ) -> Result<Vec<Outcome>, SyncError> {
        let mut own = None;
        let mut outcomes = Vec::with_capacity(filed.len());
        for message in filed {
            outcomes.push(self.decide(connection, message, &mut own).await?);
        }
        Ok(outcomes)
    }

    pub async fn file_away(
        &self,
        transaction: &Connection,
        filed: &[FiledMessage<'_>],
    ) -> Result<FilingEffects, SyncError> {
        let plan = self.plan(transaction, filed, FilingMoment::Sweep).await?;
        self.carry_out(transaction, plan, false, jiff::Timestamp::now())
            .await
    }

    pub async fn resume_deferred(
        &self,
        transaction: &Connection,
        now: jiff::Timestamp,
    ) -> Result<FilingEffects, SyncError> {
        let mut effects = FilingEffects::default();
        let mut after = None;
        let mailboxes = MailboxRepository::new(transaction);
        loop {
            let ids = MessageRepository::new(transaction)
                .auto_filing_resume_after(after, RESUME_BATCH)
                .await?;
            if ids.is_empty() {
                return Ok(effects);
            }
            after = ids.last().copied();
            let mut rows = Vec::with_capacity(ids.len());
            let mut roles = Vec::with_capacity(ids.len());
            for id in &ids {
                let Some(row) = MessageRepository::new(transaction).get(*id).await? else {
                    continue;
                };
                let role = mailboxes
                    .get(row.mailbox_id)
                    .await?
                    .map_or(MailboxRole::Regular, |mailbox| mailbox.role);
                roles.push(role);
                rows.push(row);
            }
            let filed: Vec<FiledMessage<'_>> = rows
                .iter()
                .zip(&roles)
                .map(|(row, role)| FiledMessage {
                    message: row,
                    thread: row.thread_id,
                    role: *role,
                })
                .collect();
            let mut plan = self.automatic_plan(transaction, &filed).await?;
            plan.settled = ids.clone();
            let settled = self.carry_out(transaction, plan, false, now).await?;
            for (row, role) in rows.iter().zip(&roles) {
                if *role == MailboxRole::Inbox && !settled.filtered.contains(&row.id) {
                    effects
                        .stayed_in_inbox
                        .push((row.account_id, row.mailbox_id, row.id));
                }
            }
            effects.filtered.extend(settled.filtered);
            effects.held.extend(settled.held);
            effects.blocked.extend(settled.blocked);
            effects.accounts.extend(settled.accounts);
        }
    }

    async fn automatic_plan<'m>(
        &self,
        transaction: &Connection,
        filed: &[FiledMessage<'m>],
    ) -> Result<Plan<'m>, SyncError> {
        let mut own: Option<Arc<BTreeSet<String>>> = None;
        let mut archives: BTreeMap<AccountId, Option<MailboxId>> = BTreeMap::new();
        let mut plan = Plan::default();
        for message in filed {
            if message.role != MailboxRole::Inbox || message.message.validation_code.is_some() {
                continue;
            }
            let outcome = self.decide(transaction, message, &mut own).await?;
            let Some(reason) = outcome.filter.filter(|_| self.filtering) else {
                continue;
            };
            let account = message.message.account_id;
            let archive = match archives.get(&account) {
                Some(archive) => *archive,
                None => {
                    let archive = MailboxRepository::new(transaction)
                        .by_role(account, MailboxRole::Archive)
                        .await?
                        .map(|mailbox| mailbox.id);
                    archives.insert(account, archive);
                    archive
                }
            };
            let Some(archive) = archive else {
                continue;
            };
            if message.message.mailbox_id == archive {
                continue;
            }
            plan.filings.push((
                message.message,
                Decided {
                    reason: stored_reason(reason.kind),
                    source: reason.source.as_ref().map(|name| name.as_str().to_owned()),
                    layer: stored_layer(reason.layer),
                },
                archive,
            ));
        }
        Ok(plan)
    }

    async fn plan<'m>(
        &self,
        transaction: &Connection,
        filed: &[FiledMessage<'m>],
        moment: FilingMoment,
    ) -> Result<Plan<'m>, SyncError> {
        let mut own: Option<Arc<BTreeSet<String>>> = None;
        let mut archives: BTreeMap<AccountId, Option<MailboxId>> = BTreeMap::new();
        let mut plan = Plan::default();
        for message in filed {
            if self.blocks(message.message) {
                plan.blocks.push(message.message);
                continue;
            }
            let outcome = self.decide(transaction, message, &mut own).await?;
            if let Some(rule) = outcome.hold {
                plan.holds.push((message.message.id, rule));
                continue;
            }
            let explicit = self.filtered_out_by(message.message).map(|name| Decided {
                reason: FilterReason::Chosen,
                source: Some(name.to_owned()),
                layer: FilterLayer::Contact,
            });
            let automatic = !explicit.is_some();
            let decided = match explicit {
                Some(decided) => Some(decided),
                None => {
                    if message.message.validation_code.is_some() {
                        None
                    } else {
                        outcome
                            .filter
                            .filter(|_| self.filtering)
                            .map(|reason| Decided {
                                reason: stored_reason(reason.kind),
                                source: reason.source.as_ref().map(|name| name.as_str().to_owned()),
                                layer: stored_layer(reason.layer),
                            })
                    }
                }
            };
            let account = message.message.account_id;
            let archive = match archives.get(&account) {
                Some(archive) => *archive,
                None => {
                    let archive = MailboxRepository::new(transaction)
                        .by_role(account, MailboxRole::Archive)
                        .await?
                        .map(|mailbox| mailbox.id);
                    archives.insert(account, archive);
                    archive
                }
            };
            let Some(archive) = archive else {
                continue;
            };
            if message.message.mailbox_id == archive {
                continue;
            }
            let Some(decided) = decided else {
                continue;
            };
            if automatic
                && moment == FilingMoment::Arrival
                && message.role == MailboxRole::Inbox
                && message.message.validation_checked_at.is_none()
            {
                plan.deferred.push(message.message.id);
                continue;
            }
            plan.filings.push((message.message, decided, archive));
        }
        Ok(plan)
    }

    /// One move is queued per folder left, as a multi-select archive does.
    async fn carry_out(
        &self,
        transaction: &Connection,
        plan: Plan<'_>,
        holding: bool,
        now: jiff::Timestamp,
    ) -> Result<FilingEffects, SyncError> {
        let mut effects = FilingEffects::default();
        let mut blocking: BTreeMap<AccountId, BTreeMap<MailboxId, Vec<MessageId>>> =
            BTreeMap::new();
        for message in plan.blocks {
            blocking
                .entry(message.account_id)
                .or_default()
                .entry(message.mailbox_id)
                .or_default()
                .push(message.id);
            effects.blocked.push(message.id);
            effects.accounts.insert(message.account_id);
        }
        for (account, mut by_source) in blocking {
            let folder = actions::blocked_folder(transaction, account, now).await?;
            by_source.remove(&folder);
            if !by_source.is_empty() {
                actions::relocate(
                    transaction,
                    account,
                    &by_source,
                    folder,
                    Relocation::Move,
                    now,
                )
                .await?;
            }
        }
        if holding {
            for (message, rule) in plan.holds {
                DigestRepository::new(transaction)
                    .hold(message, rule.as_str(), now)
                    .await?;
                effects.held.push(message);
            }
        }
        let mut leaving: BTreeMap<(AccountId, MailboxId), BTreeMap<MailboxId, Vec<MessageId>>> =
            BTreeMap::new();
        let mut marking: BTreeMap<(AccountId, FilterReason), Vec<&postio_model::Message>> =
            BTreeMap::new();
        for (message, decided, archive) in plan.filings {
            let stored = decided.reason;
            FilterDecisionRepository::new(transaction)
                .record(&FilterDecision {
                    message: message.id,
                    reason: stored,
                    source: decided.source,
                    layer: decided.layer,
                    decided_at: now,
                })
                .await?;
            marking
                .entry((message.account_id, stored))
                .or_default()
                .push(message);
            leaving
                .entry((message.account_id, archive))
                .or_default()
                .entry(message.mailbox_id)
                .or_default()
                .push(message.id);
            effects.filtered.push(message.id);
            effects.accounts.insert(message.account_id);
        }
        // Queued before the moves so the server moves messages that already say why (#2076).
        for ((account, reason), messages) in &marking {
            actions::mark_filtered(transaction, *account, messages, Some(*reason), now).await?;
        }
        for ((account, archive), by_source) in &leaving {
            actions::relocate(
                transaction,
                *account,
                by_source,
                *archive,
                Relocation::Move,
                now,
            )
            .await?;
        }
        let messages = MessageRepository::new(transaction);
        for id in &plan.deferred {
            messages.set_auto_filing_pending(*id, true).await?;
        }
        effects.deferred.extend(plan.deferred);
        for id in plan.settled {
            messages.set_auto_filing_pending(id, false).await?;
        }
        Ok(effects)
    }
}

#[async_trait::async_trait]
impl FilingPass for FocusFiling {
    async fn file(
        &self,
        transaction: &Connection,
        filed: &[FiledMessage<'_>],
    ) -> Result<FilingEffects, SyncError> {
        let now = jiff::Timestamp::now();
        let plan = self.plan(transaction, filed, FilingMoment::Arrival).await?;
        let effects = self.carry_out(transaction, plan, true, now).await?;
        answer_reminders(transaction, filed, now).await?;
        if !effects.filtered.is_empty() || !effects.held.is_empty() || !effects.blocked.is_empty() {
            tracing::debug!(
                arrivals = filed.len(),
                blocked = effects.blocked.len(),
                filtered = effects.filtered.len(),
                held = effects.held.len(),
                "Focus filed arrivals"
            );
        }
        Ok(effects)
    }

    async fn sweep(
        &self,
        transaction: &Connection,
        filed: &[FiledMessage<'_>],
    ) -> Result<FilingEffects, SyncError> {
        let now = jiff::Timestamp::now();
        let plan = self.plan(transaction, filed, FilingMoment::Sweep).await?;
        let effects = self.carry_out(transaction, plan, true, now).await?;
        answer_reminders(transaction, filed, now).await?;
        Ok(effects)
    }

    async fn resume(
        &self,
        transaction: &Connection,
        now: jiff::Timestamp,
    ) -> Result<FilingEffects, SyncError> {
        self.resume_deferred(transaction, now).await
    }
}

/// A reply names what it answers (`In-Reply-To` or `References`), is not in the person's own
/// folders and not in Junk, where a stranger's mail threaded by subject would count.
/// A subject-threaded reply is not missed: the due timer asks before it fires.
fn may_answer(message: &FiledMessage<'_>) -> bool {
    let replies = message.message.in_reply_to.is_some() || !message.message.references.is_empty();
    replies
        && !matches!(
            message.role,
            MailboxRole::Sent | MailboxRole::Drafts | MailboxRole::Outbox | MailboxRole::Junk
        )
}

/// A reply from somebody else cancels the reminder waiting on it, and settles one that had surfaced
/// (spec 007 FR-044).
/// One read per call, and the person's own addresses only when a reminder stands, to tell their own
/// follow-up from an answer.
async fn answer_reminders(
    transaction: &Connection,
    filed: &[FiledMessage<'_>],
    now: jiff::Timestamp,
) -> Result<(), SyncError> {
    let mut threads: Vec<ThreadId> = filed
        .iter()
        .filter(|message| may_answer(message))
        .filter_map(|message| message.thread)
        .collect();
    threads.sort_unstable();
    threads.dedup();
    if threads.is_empty() {
        return Ok(());
    }
    let reminders = ReminderRepository::new(transaction);
    let standing = reminders.standing_on(&threads).await?;
    if standing.is_empty() {
        return Ok(());
    }
    let own: BTreeSet<String> = IdentityRepository::new(transaction)
        .own_addresses()
        .await?
        .iter()
        .map(EmailAddress::normalized)
        .collect();
    for reminder in standing {
        let replied = filed.iter().any(|message| {
            message.thread == Some(reminder.thread)
                && may_answer(message)
                && message
                    .message
                    .from
                    .iter()
                    .any(|from| !own.contains(&from.normalized()))
        });
        if !replied {
            continue;
        }
        if reminder.fired_at.is_some() {
            reminders.settle(reminder.id, now).await?;
        } else {
            reminders.cancel(reminder.id, now).await?;
        }
    }
    Ok(())
}

/// A classifier's reason as the store spells it (`filter_decisions`); one vocabulary in two crates,
/// held equal by a test.
pub(crate) fn stored_reason(kind: ReasonKind) -> FilterReason {
    match kind {
        ReasonKind::Spam => FilterReason::Spam,
        ReasonKind::Promotion => FilterReason::Promotion,
        ReasonKind::Notification => FilterReason::Notification,
        ReasonKind::Receipt => FilterReason::Receipt,
        ReasonKind::Shipping => FilterReason::Shipping,
        ReasonKind::Social => FilterReason::Social,
    }
}

pub(crate) fn stored_layer(layer: Layer) -> FilterLayer {
    match layer {
        Layer::Header => FilterLayer::Header,
        Layer::Senders => FilterLayer::Senders,
        Layer::Server => FilterLayer::Server,
        Layer::Model => FilterLayer::Model,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_store_spells_every_reason_the_classifier_gives_as_the_classifier_does() {
        for kind in ReasonKind::ALL {
            assert_eq!(stored_reason(kind).as_str(), kind.as_str(), "{kind:?}");
        }
        let mut reached: Vec<&str> = ReasonKind::ALL
            .into_iter()
            .map(|kind| stored_reason(kind).as_str())
            .chain([FilterReason::Chosen.as_str()])
            .collect();
        reached.sort_unstable();
        let mut stored: Vec<&str> = FilterReason::ALL
            .into_iter()
            .map(FilterReason::as_str)
            .collect();
        stored.sort_unstable();
        assert_eq!(reached, stored);
    }

    #[test]
    fn the_store_spells_every_layer_the_classifier_names_as_the_classifier_does() {
        for layer in Layer::ALL {
            assert_eq!(stored_layer(layer).as_str(), layer.as_str(), "{layer:?}");
        }
        let mut reached: Vec<&str> = Layer::ALL
            .into_iter()
            .map(|layer| stored_layer(layer).as_str())
            .chain([FilterLayer::Contact.as_str()])
            .collect();
        reached.sort_unstable();
        let mut stored: Vec<&str> = FilterLayer::ALL
            .into_iter()
            .map(FilterLayer::as_str)
            .collect();
        stored.sort_unstable();
        assert_eq!(reached, stored);
    }

    #[tokio::test]
    async fn every_reason_the_classifier_gives_is_one_the_store_keeps() {
        let database = postio_storage::test_support::memory().await;
        let connection = database.connect().await.expect("checkout");
        let (account, inbox) = postio_storage::test_support::account_with_inbox(&connection).await;
        let decisions = FilterDecisionRepository::new(&connection);
        for kind in ReasonKind::ALL {
            let mut message = postio_model::Message::new(account.id, inbox, jiff::Timestamp::now());
            let id = postio_storage::repository::MessageRepository::new(&connection)
                .create(&mut message)
                .await
                .expect("a message");
            decisions
                .record(&FilterDecision {
                    message: id,
                    reason: stored_reason(kind),
                    source: None,
                    layer: stored_layer(Layer::Header),
                    decided_at: jiff::Timestamp::now(),
                })
                .await
                .unwrap_or_else(|error| panic!("{kind:?} was refused: {error}"));
            let kept = decisions.get(id).await.expect("a read").expect("kept");
            assert_eq!(kept.reason.as_str(), kind.as_str());
        }
    }
}
