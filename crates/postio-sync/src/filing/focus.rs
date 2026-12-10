//! Focus's filing pass holds filtered arrivals under digest or archives them.
//! A user-written rule wins over a guessed reason; without Archive, filtered mail stays in the
//! inbox. Four statements per arrival plus one per batch for the body-check gate.

use postio_classify::{
    Digests, Facts, Layer, ModelLayer, Orders, Outcome, ReasonKind, Rules, Senders,
};
use postio_config::{FocusConfig, FocusFilter};
use postio_model::{
    AccountId, EmailAddress, MailboxId, MailboxRole, MessageId, OrderEvent, ThreadId,
};
use postio_storage::Connection;
use postio_storage::actions::{self, Relocation};
use postio_storage::repository::{
    CorrespondentRepository, DigestRepository, FilingModelQueueRepository, FilingWaitRepository,
    FilterDecision, FilterDecisionRepository, FilterLayer, FilterReason, IdentityRepository,
    MailboxRepository, MessageRepository, OrderRepository, ReminderRepository, ThreadRepository,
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

struct WithModel {
    rules: BuiltIn,
    model: Arc<dyn ModelLayer + Send + Sync>,
}

impl std::fmt::Debug for WithModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WithModel").finish_non_exhaustive()
    }
}

impl Classifier for WithModel {
    fn at_filing(&self, message: &FiledMessage<'_>, facts: &dyn Facts) -> Outcome {
        postio_classify::at_filing_with(message, facts, &self.rules, Some(&*self.model))
    }
}

#[derive(Debug, Clone)]
pub struct FocusFiling {
    classifier: Arc<dyn Classifier>,
    filtering: bool,
    asks_model: bool,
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
            asks_model: false,
            filter: FocusFilter::default(),
            blocked: BTreeSet::new(),
            filtered_out: BTreeMap::new(),
        }
    }

    pub fn configured(mut self, config: &FocusConfig) -> Self {
        self.filtering = config.filtering;
        self.asks_model = config
            .model_for(postio_config::ModelFeature::Filing)
            .is_some();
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
            MessageRepository::explain_validation_filing_states(1),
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

#[derive(Default)]
struct Plan<'m> {
    blocks: Vec<&'m postio_model::Message>,
    holds: Vec<(MessageId, postio_classify::RuleName)>,
    filings: Vec<(&'m postio_model::Message, Decided, MailboxId)>,
    deferred: Vec<&'m postio_model::Message>,
    waits: Vec<(MessageId, jiff::Timestamp)>,
    for_model: Vec<MessageId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Arrival,
    Sweep,
}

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

    /// A sweep's guards and rules, then `model` for what they leave open: the pass the model's
    /// queue is drained through.
    pub fn asking(config: &FocusConfig, model: Arc<dyn ModelLayer + Send + Sync>) -> Self {
        let mut config = config.clone();
        config.digests.clear();
        let mut pass = FocusFiling::sweeping(&config);
        pass.classifier = Arc::new(WithModel {
            rules: BuiltIn::from_config(&config),
            model,
        });
        pass
    }

    /// Which of `filed` this pass would file away, writing nothing; decides exactly as `file_away`,
    /// so the preview count is what the sweep moves.
    pub async fn would_file_away(
        &self,
        connection: &Connection,
        filed: &[FiledMessage<'_>],
    ) -> Result<Vec<MessageId>, SyncError> {
        let plan = self
            .plan(connection, filed, Mode::Sweep, jiff::Timestamp::now())
            .await?;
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
        self.file_due(transaction, filed, jiff::Timestamp::now())
            .await
    }

    /// `file_away` as of `now`: time-sensitive mail whose wait is over is filed like any other.
    pub async fn file_due(
        &self,
        transaction: &Connection,
        filed: &[FiledMessage<'_>],
        now: jiff::Timestamp,
    ) -> Result<FilingEffects, SyncError> {
        let plan = self.plan(transaction, filed, Mode::Sweep, now).await?;
        self.carry_out(transaction, plan, false, now).await
    }

    async fn plan<'m>(
        &self,
        transaction: &Connection,
        filed: &[FiledMessage<'m>],
        mode: Mode,
        now: jiff::Timestamp,
    ) -> Result<Plan<'m>, SyncError> {
        let mut own: Option<Arc<BTreeSet<String>>> = None;
        let mut archives: BTreeMap<AccountId, Option<MailboxId>> = BTreeMap::new();
        let mut plan = Plan::default();
        let mut automatic: Vec<(&'m postio_model::Message, Decided, MailboxId)> = Vec::new();
        for message in filed {
            if self.blocks(message.message) {
                plan.blocks.push(message.message);
                continue;
            }
            let outcome = self.decide(transaction, message, &mut own).await?;
            // A user-written rule wins over a guessed reason (FR-121).
            if let Some(rule) = outcome.hold {
                plan.holds.push((message.message.id, rule));
                continue;
            }
            let (decided, automatic_decision) = match self.filtered_out_by(message.message) {
                Some(name) => (
                    Decided {
                        reason: FilterReason::Chosen,
                        source: Some(name.to_owned()),
                        layer: FilterLayer::Contact,
                    },
                    false,
                ),
                None => {
                    let Some(reason) = outcome.filter.filter(|_| self.filtering) else {
                        if self.asks_model && self.filtering && message.role == MailboxRole::Inbox {
                            plan.for_model.push(message.message.id);
                        }
                        continue;
                    };
                    if let Some(until) = reason.waits_until.filter(|until| *until > now) {
                        plan.waits.push((message.message.id, until));
                        continue;
                    }
                    (
                        Decided {
                            reason: stored_reason(reason.kind),
                            source: reason.source.as_ref().map(|name| name.as_str().to_owned()),
                            layer: stored_layer(reason.layer),
                        },
                        true,
                    )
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
            if automatic_decision {
                automatic.push((message.message, decided, archive));
            } else {
                plan.filings.push((message.message, decided, archive));
            }
        }
        self.gate_automatic(transaction, &mut plan, automatic, mode)
            .await?;
        Ok(plan)
    }

    /// Automatic guesses wait for the body check; a stored code never files.
    async fn gate_automatic<'m>(
        &self,
        transaction: &Connection,
        plan: &mut Plan<'m>,
        automatic: Vec<(&'m postio_model::Message, Decided, MailboxId)>,
        mode: Mode,
    ) -> Result<(), SyncError> {
        if automatic.is_empty() {
            return Ok(());
        }
        let ids: Vec<MessageId> = automatic.iter().map(|(message, _, _)| message.id).collect();
        let states = MessageRepository::new(transaction)
            .validation_filing_states(&ids)
            .await?;
        for (message, decided, archive) in automatic {
            let state = states.get(&message.id);
            if state.is_some_and(|state| state.validation_code.is_some()) {
                continue;
            }
            if !state.is_some_and(|state| state.checked_at.is_some()) {
                if mode == Mode::Arrival {
                    plan.deferred.push(message);
                }
                continue;
            }
            plan.filings.push((message, decided, archive));
        }
        Ok(())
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
            let waits = FilingWaitRepository::new(transaction);
            for (message, until) in plan.waits {
                waits.wait(message, until).await?;
            }
            FilingModelQueueRepository::new(transaction)
                .queue(&plan.for_model, now)
                .await?;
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
        for message in &plan.deferred {
            effects.deferred.push(message.id);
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
        if holding {
            let messages = MessageRepository::new(transaction);
            for message in plan.deferred {
                messages.set_auto_filing_pending(message.id, true).await?;
            }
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
        let plan = self.plan(transaction, filed, Mode::Arrival, now).await?;
        let effects = self.carry_out(transaction, plan, true, now).await?;
        answer_reminders(transaction, filed, now).await?;
        let blocked = effects.blocked.clone();
        let recorded = postio_storage::transaction(transaction, |scope| async move {
            record_orders(&scope, filed, &blocked).await
        })
        .await;
        if let Err(error) = recorded {
            tracing::warn!(arrivals = filed.len(), %error, "recording orders failed; the filing stands");
        }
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

    /// Re-read after the body check, reconsider only automatic decisions, settle each flag once.
    async fn resume_deferred(
        &self,
        transaction: &Connection,
        filed: &[FiledMessage<'_>],
    ) -> Result<FilingEffects, SyncError> {
        let now = jiff::Timestamp::now();
        let messages = MessageRepository::new(transaction);
        let ids: Vec<MessageId> = filed.iter().map(|message| message.message.id).collect();
        let states = messages.validation_filing_states(&ids).await?;
        let mut own: Option<Arc<BTreeSet<String>>> = None;
        let mut archives: BTreeMap<AccountId, Option<MailboxId>> = BTreeMap::new();
        let mut plan = Plan::default();
        let mut settle: Vec<MessageId> = Vec::new();
        for message in filed {
            let Some(state) = states.get(&message.message.id) else {
                continue;
            };
            if !state.auto_filing_pending || state.checked_at.is_none() {
                continue;
            }
            settle.push(message.message.id);
            if state.validation_code.is_some() || !state.in_inbox {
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
            let Some(archive) = archive.filter(|archive| *archive != state.mailbox_id) else {
                continue;
            };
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
        let mut effects = self.carry_out(transaction, plan, false, now).await?;
        for message in filed {
            let Some(state) = states.get(&message.message.id) else {
                continue;
            };
            if state.auto_filing_pending
                && state.checked_at.is_some()
                && state.in_inbox
                && !effects.filtered.contains(&message.message.id)
            {
                effects.stayed_in_inbox.push((
                    message.message.account_id,
                    state.mailbox_id,
                    message.message.id,
                ));
            }
        }
        for id in settle {
            messages.set_auto_filing_pending(id, false).await?;
        }
        if !effects.filtered.is_empty() {
            tracing::debug!(
                filtered = effects.filtered.len(),
                "Focus filed deferred arrivals"
            );
        }
        Ok(effects)
    }
}

async fn record_orders(
    transaction: &Connection,
    filed: &[FiledMessage<'_>],
    blocked: &[MessageId],
) -> Result<(), SyncError> {
    let orders = OrderRepository::new(transaction);
    for message in filed {
        let mail = message.message;
        let from_the_person = matches!(
            message.role,
            MailboxRole::Sent | MailboxRole::Drafts | MailboxRole::Outbox | MailboxRole::Junk
        );
        let Some(domain) = mail.from.first().and_then(EmailAddress::domain) else {
            continue;
        };
        if from_the_person || blocked.contains(&mail.id) {
            continue;
        }
        let Some(mention) = Orders::shipped().read(mail.subject.as_deref().unwrap_or_default(), "")
        else {
            continue;
        };
        orders
            .record(&OrderEvent {
                account: mail.account_id,
                message: mail.id,
                thread: message.thread,
                domain: domain.to_ascii_lowercase(),
                sent_at: mail.date.unwrap_or(mail.received_at),
                status: mention.status,
                status_at: mention.status_at,
                number: mention.number,
                arrival: mention.arrival,
            })
            .await?;
    }
    Ok(())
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
