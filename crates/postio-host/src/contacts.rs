//! vCard in and out of the address book: bytes, not files; the frontend owns the file panel.
//! The log gets counts, never a name or an address.

use postio_model::card::ImportSummary;
use postio_model::{ContactId, ContactView};
use postio_storage::Store;
use postio_storage::repository::{ContactRepository, ExportRow, GroupExport};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportScope {
    People(Vec<ContactId>),
    View(ContactView),
}

pub async fn import_vcards(database: &Store, bytes: &[u8]) -> Result<ImportSummary, String> {
    let import = crate::vcard::parse(bytes);
    let connection = database.connect().await.map_err(|error| {
        tracing::warn!(%error, "could not open the store to import");
        "Could not import those contacts".to_owned()
    })?;
    let mut summary = ContactRepository::new(&connection)
        .apply_import(&import.cards)
        .await
        .map_err(|error| {
            tracing::warn!(%error, "could not apply an import");
            "Could not import those contacts".to_owned()
        })?;
    summary.skipped = import.skipped;
    tracing::info!(
        created = summary.people_created,
        updated = summary.people_updated,
        offered_merges = summary.offered_merges,
        look_alikes = summary.look_alikes,
        groups = summary.groups_created,
        name_conflicts = summary.name_conflicts,
        skipped = summary.skipped.len(),
        "imported contacts"
    );
    Ok(summary)
}

pub async fn export_vcards(
    database: &Store,
    scope: ExportScope,
) -> Result<(String, usize), String> {
    let failed = |error: postio_storage::Error| {
        tracing::warn!(%error, "could not read contacts to export");
        "Could not export those contacts".to_owned()
    };
    let connection = database.read().await.map_err(failed)?;
    let contacts = ContactRepository::new(&connection);
    let ids = match scope {
        ExportScope::People(ids) => ids,
        ExportScope::View(view) => contacts.view_ids(view).await.map_err(failed)?,
    };
    let rows = contacts.export_people(&ids).await.map_err(failed)?;
    let groups = contacts.export_groups(&rows).await.map_err(failed)?;
    tracing::info!(count = rows.len(), "exported contacts");
    Ok((file_of(&rows, &groups), rows.len()))
}

fn file_of(rows: &[ExportRow], groups: &[GroupExport]) -> String {
    let people = rows
        .iter()
        .map(|row| {
            let person = &row.person;
            let emails: Vec<(String, bool)> = person
                .addresses
                .iter()
                .map(|owned| (owned.address.address.clone(), owned.id == person.preferred))
                .collect();
            let name = person.display_name();
            crate::vcard::export(
                &crate::vcard::ExportPerson {
                    uid: &row.uid,
                    name: (!name.is_empty()).then_some(name),
                    emails: &emails,
                    organization: person.organization.as_deref(),
                    note: person.note.as_deref(),
                },
                row.vcard.as_deref(),
            )
        })
        .collect::<String>();
    let groups = groups
        .iter()
        .map(|group| {
            crate::vcard::export_group(
                &group.uid,
                &group.name,
                &group.members,
                group.vcard.as_deref(),
            )
        })
        .collect::<String>();
    people + &groups
}

/// Made now from stored mail if the catch-up has not reached them; `None` for an unseen address or
/// the user's own.
pub async fn contact_for_address(database: &Store, address: &str) -> Option<postio_model::Contact> {
    let connection = database.connect().await.ok()?;
    let contacts = ContactRepository::new(&connection);
    if let Ok(Some(person)) = contacts.by_address(address).await {
        return Some(person);
    }
    let id = postio_storage::sql::first(
        &connection,
        "SELECT id FROM addresses WHERE address_normalized = ?1",
        postio_storage::sql::bind![address.trim().to_lowercase()],
        |row| postio_storage::sql::RowExt::col::<i64>(row, 0),
    )
    .await
    .ok()??;
    let person = contacts
        .ensure_for_address(postio_model::AddressId::new(id))
        .await
        .ok()?;
    contacts.get(person).await.ok()?
}

/// `None` for an address the store never saw. One read over maintained tables: costs the person's
/// addresses, never their mail.
pub async fn contact_glance(
    database: &Store,
    address: &str,
    now: jiff::Timestamp,
) -> Option<postio_model::ContactGlance> {
    use postio_storage::repository::ContactSettingsRepository;
    let person = contact_for_address(database, address).await?;
    let reader = database.read().await.ok()?;
    let contacts = ContactRepository::new(&reader);
    let stats = contacts
        .stats(person.id, postio_model::month_key(now))
        .await
        .ok()?;
    let open = contacts
        .open_items(person.id, postio_model::contact::GLANCE_OPEN)
        .await
        .ok()?;
    let settings = ContactSettingsRepository::new(&reader)
        .get(person.id)
        .await
        .ok()?;
    let default_arrival = contacts.default_arrival(person.id).await.ok()?;
    let introduction = if !person.is_saved()
        && person.source == postio_model::ContactSource::Mail
        && person.kind == postio_model::ContactKind::Person
        && !settings.ignored
    {
        introduction(database, &reader, &person).await
    } else {
        None
    };
    Some(postio_model::ContactGlance {
        person,
        stats,
        open,
        arrival: settings.arrival,
        default_arrival,
        introduction,
    })
}

/// A store that cannot be read gives each switch's default, so a failed read never turns work on.
pub async fn contact_suggestions(database: &Store) -> postio_model::ContactSuggestions {
    let Ok(reader) = database.read().await else {
        return postio_model::ContactSuggestions::default();
    };
    postio_storage::repository::ContactSuggestionRepository::new(&reader)
        .get()
        .await
        .unwrap_or_default()
}

/// Turning one on does what it had skipped; turning one off stops the work and keeps what it made.
pub async fn set_contact_suggestion(
    database: &Store,
    which: postio_model::Suggestion,
    on: bool,
) -> Result<postio_model::ContactSuggestions, String> {
    let failed = |error: postio_storage::Error| {
        tracing::warn!(%error, "could not save a Suggestions switch");
        "Could not change that setting".to_owned()
    };
    {
        let connection = database.connect().await.map_err(failed)?;
        postio_storage::repository::ContactSuggestionRepository::new(&connection)
            .set(which, on)
            .await
            .map_err(failed)?;
    }
    if on {
        match which {
            postio_model::Suggestion::RecogniseKinds => {
                detect_kinds(database, 200).await?;
            }
            postio_model::Suggestion::SaveAutomatically => {
                save_people_written_to(database).await?;
            }
            _ => {}
        }
    }
    Ok(contact_suggestions(database).await)
}

/// Only people: a list or a company is not saved by being written to. Returns how many were saved.
pub async fn save_people_written_to(database: &Store) -> Result<usize, String> {
    let failed = |error: postio_storage::Error| {
        tracing::warn!(%error, "could not save the people written to");
        "Could not save contacts".to_owned()
    };
    if !contact_suggestions(database)
        .await
        .is_on(postio_model::Suggestion::SaveAutomatically)
    {
        return Ok(0);
    }
    let connection = database.connect().await.map_err(failed)?;
    let saved = ContactRepository::new(&connection)
        .save_written_to()
        .await
        .map_err(failed)?;
    if saved > 0 {
        tracing::info!(saved, "saved the people written to");
    }
    Ok(saved)
}

/// Empty when there is nothing or the read failed.
pub async fn contact_seen(
    database: &Store,
    person: postio_model::ContactId,
) -> Vec<postio_model::SeenItem> {
    use postio_model::{DetailKind, SeenItem};
    let Ok(reader) = database.read().await else {
        return Vec::new();
    };
    let contacts = ContactRepository::new(&reader);
    let Ok(Some(held)) = contacts.get(person).await else {
        return Vec::new();
    };
    let known = contacts.details(person).await.unwrap_or_default();
    let mut items = Vec::new();
    // Off: nothing is parsed; details already kept still show.
    let reads = contact_suggestions(database)
        .await
        .is_on(postio_model::Suggestion::ReadSignatures);
    if reads && let Ok(Some((message, _, _))) = contacts.introduction_facts(&held).await {
        let body = crate::search::stored_body(database, message).await;
        let parsed = postio_classify::signature::parse(body.text.as_deref().unwrap_or(""));
        for (kind, value) in parsed
            .phones
            .into_iter()
            .map(|v| (DetailKind::Phone, v))
            .chain(parsed.websites.into_iter().map(|v| (DetailKind::Url, v)))
        {
            if !known.iter().any(|d| d.kind == kind && d.value == value) {
                items.push(SeenItem {
                    kind,
                    value,
                    kept: false,
                });
            }
        }
    }
    items.extend(known.into_iter().filter(|d| d.added).map(|d| SeenItem {
        kind: d.kind,
        value: d.value,
        kept: true,
    }));
    items
}

async fn sync_inputs(
    database: &Store,
) -> Result<
    (
        Vec<postio_contact_sync::LocalRecord>,
        Vec<postio_contact_sync::Link>,
    ),
    String,
> {
    use postio_contact_sync::{Fields, Link, LocalRecord};
    let failed = |error: postio_storage::Error| {
        tracing::warn!(%error, "could not read contacts to plan a sync");
        "Could not read your contacts".to_owned()
    };
    let reader = database.read().await.map_err(|error| {
        tracing::warn!(%error, "could not open the store to plan a sync");
        "Could not read your contacts".to_owned()
    })?;
    let repository = ContactRepository::new(&reader);
    let saved = repository.saved_for_sync().await.map_err(failed)?;
    let stored = repository.sync_links().await.map_err(failed)?;
    let locals: Vec<LocalRecord> = saved
        .into_iter()
        .map(|(person, phones)| {
            let (given, family) = match (&person.given_name, &person.family_name) {
                (None, None) => postio_model::split_name(person.display_name()),
                (given, family) => (
                    given.clone().unwrap_or_default(),
                    family.clone().unwrap_or_default(),
                ),
            };
            LocalRecord {
                id: person.id.get(),
                label: person.shown_as().into_owned(),
                fields: Fields {
                    given,
                    family,
                    emails: person
                        .addresses
                        .iter()
                        .map(|owned| owned.address.address.to_lowercase())
                        .collect(),
                    phones,
                    organization: person.organization.clone().unwrap_or_default(),
                    title: person.title.clone().unwrap_or_default(),
                },
                saved: true,
                kind: person.kind,
            }
        })
        .collect();
    let links = stored
        .into_iter()
        .map(|link| Link {
            local: link.contact,
            external: link.external,
            base: Fields {
                given: link.base.given,
                family: link.base.family,
                emails: link.base.emails.into_iter().collect(),
                phones: link.base.phones,
                organization: link.base.organization,
                title: link.base.title,
            },
        })
        .collect();
    Ok((locals, links))
}

/// Fixed order, so a plan's fingerprint means the same at the preview and at the button.
fn in_order(
    externals: &[postio_contact_sync::ExternalRecord],
) -> Vec<postio_contact_sync::ExternalRecord> {
    let mut ordered = externals.to_vec();
    ordered.sort_by(|a, b| a.id.cmp(&b.id));
    ordered
}

/// A dry run: reads saved people, writes nothing, logs counts only.
pub async fn contacts_sync_plan(
    database: &Store,
    externals: &[postio_contact_sync::ExternalRecord],
    scope: postio_contact_sync::Scope,
    mode: postio_contact_sync::Mode,
) -> Result<postio_contact_sync::Plan, String> {
    let (locals, links) = sync_inputs(database).await?;
    let plan = postio_contact_sync::plan(&locals, &in_order(externals), &links, scope, mode);
    let (add, update, ask, delete) = plan.counts();
    let (bring_in, fields) = plan.bring_in_counts();
    tracing::info!(
        bring_in,
        fields,
        add,
        update,
        ask,
        delete,
        "planned a contacts sync, dry run"
    );
    Ok(plan)
}

/// Writes Postio's database only; never reaches an address book (`postio_contact_sync::write` is
/// not called).
/// `shown` is the fingerprint of the plan the person saw; a changed snapshot plans differently and
/// is refused.
pub async fn contacts_sync_bring_in(
    database: &Store,
    externals: &[postio_contact_sync::ExternalRecord],
    scope: postio_contact_sync::Scope,
    mode: postio_contact_sync::Mode,
    shown: u64,
) -> Result<postio_contact_sync::BroughtIn, String> {
    use postio_contact_sync::{BroughtIn, Fields, Side};
    use postio_storage::repository::{BookChanges, BookPerson, SyncLinkRow};
    let externals = in_order(externals);
    let (locals, links) = sync_inputs(database).await?;
    let plan = postio_contact_sync::plan(&locals, &externals, &links, scope, mode);
    if plan.fingerprint() != shown {
        return Err("Contacts changed since the preview. Preview again.".to_owned());
    }
    let connection = database.connect().await.map_err(|error| {
        tracing::warn!(%error, "could not open the store to bring contacts in");
        "Could not bring those contacts in".to_owned()
    })?;
    let repository = ContactRepository::new(&connection);
    let book_person = |kind, fields: &Fields| BookPerson {
        kind,
        given: fields.given.trim().to_owned(),
        family: fields.family.trim().to_owned(),
        organization: fields.organization.trim().to_owned(),
        title: fields.title.trim().to_owned(),
        emails: fields.emails.iter().cloned().collect(),
        phones: fields.phones.clone(),
    };
    let link_of = |local: i64, external: &postio_contact_sync::ExternalRecord| SyncLinkRow {
        contact: local,
        external: external.id.clone(),
        base: book_person(postio_model::ContactKind::Person, &external.fields),
    };
    let find = |id: &str| externals.iter().find(|e| e.id == id);
    let mut done = BroughtIn::default();

    for import in &plan.imports {
        let person = book_person(import.kind, &import.fields);
        match repository.bring_in(&person).await {
            Ok(Some(id)) => {
                done.people += 1;
                done.made.push(id.get());
                if let Some(external) = find(&import.external)
                    && let Err(error) = repository.put_sync_link(&link_of(id.get(), external)).await
                {
                    tracing::warn!(%error, "could not record a sync link");
                }
            }
            Ok(None) => done.skipped += 1,
            Err(error) => {
                tracing::warn!(%error, "could not bring a contact in");
                done.skipped += 1;
            }
        }
    }

    let mut by_person: std::collections::BTreeMap<i64, BookChanges> =
        std::collections::BTreeMap::new();
    let mut fields_changed: std::collections::BTreeMap<i64, usize> =
        std::collections::BTreeMap::new();
    for change in plan.updates.iter().filter(|c| c.side == Side::Local) {
        let changes = by_person.entry(change.local).or_default();
        let first = change.values.first().cloned();
        match change.field.as_str() {
            "given name" => changes.given = first,
            "family name" => changes.family = first,
            "organization" => changes.organization = first,
            "title" => changes.title = first,
            "addresses" => changes.emails.clone_from(&change.values),
            "phones" => changes.phones.clone_from(&change.values),
            _ => continue,
        }
        *fields_changed.entry(change.local).or_default() += 1;
    }
    let mut failed: std::collections::BTreeSet<i64> = std::collections::BTreeSet::new();
    for (local, changes) in &by_person {
        match repository
            .take_from_book(postio_model::ContactId::new(*local), changes)
            .await
        {
            Ok(()) => {
                done.fields += fields_changed.get(local).copied().unwrap_or(0);
                done.touched.push(*local);
            }
            Err(error) => {
                tracing::warn!(%error, "could not take a change from contacts");
                failed.insert(*local);
                done.skipped += 1;
            }
        }
    }

    let asked: std::collections::BTreeSet<i64> = plan.conflicts.iter().map(|c| c.local).collect();
    let pairs = plan
        .matches
        .iter()
        .map(|m| (m.local, m.external.as_str()))
        .chain(links.iter().map(|l| (l.local, l.external.as_str())));
    for (local, external) in pairs {
        if asked.contains(&local) || failed.contains(&local) {
            continue;
        }
        let Some(external) = find(external) else {
            continue;
        };
        let row = link_of(local, external);
        let kept = links
            .iter()
            .find(|l| l.local == local && l.external == external.id);
        if kept.is_some_and(|l| l.base == external.fields) {
            continue;
        }
        if let Err(error) = repository.put_sync_link(&row).await {
            tracing::warn!(%error, "could not record a sync link");
        }
    }
    tracing::info!(
        people = done.people,
        fields = done.fields,
        skipped = done.skipped,
        "brought contacts into postio"
    );
    Ok(done)
}

pub async fn contact_position(
    database: &Store,
    person: postio_model::ContactId,
    tab: postio_model::ContactTab,
) -> Option<u32> {
    let reader = database.read().await.ok()?;
    ContactRepository::new(&reader)
        .position_in(tab.kinds(), person)
        .await
        .ok()
        .flatten()
}

/// A pair with no evidence is no candidate; the strongest group comes first.
pub async fn contact_review(
    database: &Store,
    first: &[postio_model::ContactId],
) -> Vec<postio_model::MergeGroup> {
    use std::collections::{HashMap, HashSet};

    let switches = contact_suggestions(database).await;
    // Off: no queue. Merging by hand (`contact_merge_of`) is not a suggestion.
    if !switches.is_on(postio_model::Suggestion::SuggestMerges) {
        return Vec::new();
    }
    let reads = switches.is_on(postio_model::Suggestion::ReadSignatures);
    let Ok(reader) = database.read().await else {
        return Vec::new();
    };
    let contacts = ContactRepository::new(&reader);
    let Ok(mut pairs) = contacts.suggestion_pairs(40).await else {
        return Vec::new();
    };
    let mut known: HashMap<ContactId, postio_model::Contact> = HashMap::new();
    let mut seen_pairs: HashSet<(ContactId, ContactId)> = HashSet::with_capacity(pairs.len());
    for (a, b, _) in &pairs {
        known.entry(a.id).or_insert_with(|| a.clone());
        known.entry(b.id).or_insert_with(|| b.clone());
        seen_pairs.insert(canonical_pair(a.id, b.id));
    }
    for (a_id, b_id) in contacts.discovered_pairs(40).await.unwrap_or_default() {
        if !seen_pairs.insert(canonical_pair(a_id, b_id)) {
            continue;
        }
        let a = match known.get(&a_id).cloned() {
            Some(person) => Some(person),
            None => match contacts.get(a_id).await {
                Ok(Some(person)) => {
                    known.insert(a_id, person.clone());
                    Some(person)
                }
                _ => None,
            },
        };
        let b = match known.get(&b_id).cloned() {
            Some(person) => Some(person),
            None => match contacts.get(b_id).await {
                Ok(Some(person)) => {
                    known.insert(b_id, person.clone());
                    Some(person)
                }
                _ => None,
            },
        };
        if let (Some(a), Some(b)) = (a, b) {
            pairs.push((a, b, 0));
        }
    }
    let unique: Vec<&postio_model::Contact> = known.values().collect();
    let cache = EvidenceCache::load(&reader, &contacts, &unique, reads).await;
    let mut scored = Vec::new();
    for (a, b, replies) in pairs {
        if let Some((evidence, score)) = cache.score_pair(&a, &b, replies, reads) {
            scored.push((a, b, evidence, score));
        }
    }
    let mut groups = groups_of(scored);
    groups.sort_by_key(|group| !group.people.iter().any(|p| first.contains(&p.id)));
    groups
}

pub async fn contact_merge_of(
    database: &Store,
    ids: &[postio_model::ContactId],
) -> Option<postio_model::MergeGroup> {
    use std::collections::HashMap;

    let reads = contact_suggestions(database)
        .await
        .is_on(postio_model::Suggestion::ReadSignatures);
    let reader = database.read().await.ok()?;
    let contacts = ContactRepository::new(&reader);
    let mut loaded: HashMap<ContactId, postio_model::Contact> = HashMap::with_capacity(ids.len());
    let mut people = Vec::with_capacity(ids.len());
    for id in ids {
        let person = match loaded.get(id) {
            Some(person) => person.clone(),
            None => {
                let person = contacts.get(*id).await.ok()??;
                loaded.insert(*id, person.clone());
                person
            }
        };
        people.push(person);
    }
    if people.len() < 2 {
        return None;
    }
    let unique: Vec<&postio_model::Contact> = loaded.values().collect();
    let cache = EvidenceCache::load(&reader, &contacts, &unique, reads).await;
    let mut lists = Vec::new();
    for (i, j) in cache.candidate_pairs(&people, reads) {
        if let Some((evidence, _)) = cache.score_pair(&people[i], &people[j], 0, reads) {
            lists.push(evidence);
        }
    }
    people.sort_by_key(|p| {
        (
            std::cmp::Reverse(p.is_saved()),
            std::cmp::Reverse(p.times_seen),
        )
    });
    let mut lines =
        postio_classify::duplicates::describe(people.len(), &lists, people[0].shown_as().as_ref());
    if lines.is_empty() {
        lines.push("You chose these records.".to_owned());
    }
    Some(postio_model::MergeGroup {
        people,
        evidence: lines,
    })
}

fn canonical_pair(a: ContactId, b: ContactId) -> (ContactId, ContactId) {
    if a.get() <= b.get() { (a, b) } else { (b, a) }
}

fn folded_text(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[derive(Default)]
struct ContactEvidenceSet {
    signatures: Vec<String>,
    cards: Vec<String>,
    phones: Vec<String>,
    resents: Vec<String>,
}

struct EvidenceCache {
    signatures: std::collections::HashMap<ContactId, postio_model::SignatureDetails>,
    evidence: std::collections::HashMap<ContactId, ContactEvidenceSet>,
    thread_spans: std::collections::HashMap<ContactId, std::collections::HashMap<i64, (i64, i64)>>,
}

impl EvidenceCache {
    const CHUNK: usize = 500;

    async fn load(
        reader: &postio_storage::Checkout,
        contacts: &ContactRepository<'_>,
        people: &[&postio_model::Contact],
        read_signatures: bool,
    ) -> Self {
        use postio_storage::sql::{self, RowExt as _};
        use std::collections::HashMap;

        let mut signatures: HashMap<ContactId, postio_model::SignatureDetails> = HashMap::new();
        if read_signatures {
            let mut intro_messages: Vec<(ContactId, postio_model::MessageId)> = Vec::new();
            for person in people {
                if let Ok(Some((message, _, _))) = contacts.introduction_facts(person).await {
                    intro_messages.push((person.id, message));
                }
            }
            if !intro_messages.is_empty() {
                let msg_ids: Vec<postio_model::MessageId> =
                    intro_messages.iter().map(|(_, id)| *id).collect();
                let bodies = postio_storage::repository::MessageRepository::new(reader)
                    .bodies(&msg_ids)
                    .await
                    .unwrap_or_default();
                for (contact_id, msg_id) in intro_messages {
                    let text = bodies
                        .get(&msg_id)
                        .and_then(|body| body.text.as_deref())
                        .unwrap_or("");
                    signatures.insert(contact_id, postio_classify::signature::parse(text));
                }
            }
        }

        let mut evidence: HashMap<ContactId, ContactEvidenceSet> = HashMap::new();
        let contact_ids: Vec<i64> = people.iter().map(|p| p.id.get()).collect();
        for chunk in contact_ids.chunks(Self::CHUNK) {
            let placeholders = std::iter::repeat_n("?", chunk.len())
                .collect::<Vec<_>>()
                .join(", ");
            let query = format!(
                "SELECT contact_id, kind, value FROM contact_evidence
                  WHERE contact_id IN ({placeholders})"
            );
            if let Ok(mut statement) = sql::statement(reader, &query).await
                && let Ok(rows) = sql::mapped(&mut statement, chunk.to_vec(), |row| {
                    Ok((
                        ContactId::new(row.col::<i64>(0)?),
                        row.col::<String>(1)?,
                        row.col::<String>(2)?,
                    ))
                })
                .await
            {
                for (contact_id, kind, value) in rows {
                    let entry = evidence.entry(contact_id).or_default();
                    let target = match kind.as_str() {
                        "signature" if read_signatures => &mut entry.signatures,
                        "card" => &mut entry.cards,
                        "phone" if read_signatures => &mut entry.phones,
                        "resent" => &mut entry.resents,
                        _ => continue,
                    };
                    if !target.contains(&value) {
                        target.push(value);
                    }
                }
            }
        }

        let mut address_owners: HashMap<i64, Vec<ContactId>> = HashMap::new();
        for person in people {
            for owned in &person.addresses {
                address_owners
                    .entry(owned.id.get())
                    .or_default()
                    .push(person.id);
            }
        }
        let mut thread_spans: HashMap<ContactId, HashMap<i64, (i64, i64)>> = HashMap::new();
        let address_ids: Vec<i64> = address_owners.keys().copied().collect();
        for chunk in address_ids.chunks(Self::CHUNK) {
            let placeholders = std::iter::repeat_n("?", chunk.len())
                .collect::<Vec<_>>()
                .join(", ");
            let query = format!(
                "SELECT r.address_id, m.thread_id, min(m.received_at), max(m.received_at)
                   FROM recipients r JOIN messages m ON m.id = r.message_id
                  WHERE r.kind = 'from' AND m.thread_id IS NOT NULL
                    AND r.address_id IN ({placeholders})
                  GROUP BY r.address_id, m.thread_id"
            );
            if let Ok(mut statement) = sql::statement(reader, &query).await
                && let Ok(rows) = sql::mapped(&mut statement, chunk.to_vec(), |row| {
                    Ok((
                        row.col::<i64>(0)?,
                        row.col::<i64>(1)?,
                        row.col::<i64>(2)?,
                        row.col::<i64>(3)?,
                    ))
                })
                .await
            {
                for (address_id, thread_id, first_at, last_at) in rows {
                    if let Some(owners) = address_owners.get(&address_id) {
                        for &contact_id in owners {
                            thread_spans
                                .entry(contact_id)
                                .or_default()
                                .entry(thread_id)
                                .and_modify(|(min_at, max_at)| {
                                    *min_at = (*min_at).min(first_at);
                                    *max_at = (*max_at).max(last_at);
                                })
                                .or_insert((first_at, last_at));
                        }
                    }
                }
            }
        }

        Self {
            signatures,
            evidence,
            thread_spans,
        }
    }

    fn candidate_pairs(
        &self,
        people: &[postio_model::Contact],
        read_signatures: bool,
    ) -> std::collections::BTreeSet<(usize, usize)> {
        use std::collections::{BTreeSet, HashMap};

        let mut pairs: BTreeSet<(usize, usize)> = BTreeSet::new();
        let mut link = |bucket: &[usize]| {
            for (pos, &i) in bucket.iter().enumerate() {
                for &j in &bucket[pos + 1..] {
                    pairs.insert(if i < j { (i, j) } else { (j, i) });
                }
            }
        };

        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        let mut by_title_company: HashMap<(String, String), Vec<usize>> = HashMap::new();
        let mut by_ev_sig: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut by_ev_card: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut by_ev_phone: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut by_thread: HashMap<i64, Vec<usize>> = HashMap::new();
        let mut by_address: HashMap<String, Vec<usize>> = HashMap::new();

        for (index, person) in people.iter().enumerate() {
            let shown = person.shown_as();
            let folded_name = folded_text(shown.as_ref());
            if !folded_name.is_empty() && !shown.contains('@') {
                by_name.entry(folded_name).or_default().push(index);
            }
            let sig = self.signatures.get(&person.id);
            let title = person
                .title
                .as_deref()
                .or_else(|| sig.and_then(|s| s.title.as_deref()));
            let company = person
                .organization
                .as_deref()
                .or_else(|| sig.and_then(|s| s.company.as_deref()));
            if let (Some(title), Some(company)) = (title, company) {
                by_title_company
                    .entry((folded_text(title), folded_text(company)))
                    .or_default()
                    .push(index);
            }
            if let Some(ev) = self.evidence.get(&person.id) {
                if read_signatures {
                    for value in &ev.signatures {
                        by_ev_sig.entry(value.as_str()).or_default().push(index);
                    }
                    for value in &ev.phones {
                        by_ev_phone.entry(value.as_str()).or_default().push(index);
                    }
                }
                for value in &ev.cards {
                    by_ev_card.entry(value.as_str()).or_default().push(index);
                }
            }
            if let Some(threads) = self.thread_spans.get(&person.id) {
                for &thread_id in threads.keys() {
                    by_thread.entry(thread_id).or_default().push(index);
                }
            }
            for owned in &person.addresses {
                by_address
                    .entry(owned.address.address.to_ascii_lowercase())
                    .or_default()
                    .push(index);
            }
        }

        for bucket in by_name.values() {
            link(bucket);
        }
        for bucket in by_title_company.values() {
            link(bucket);
        }
        for bucket in by_ev_sig.values() {
            link(bucket);
        }
        for bucket in by_ev_card.values() {
            link(bucket);
        }
        for bucket in by_ev_phone.values() {
            link(bucket);
        }
        for bucket in by_thread.values() {
            link(bucket);
        }
        for (index, person) in people.iter().enumerate() {
            if let Some(ev) = self.evidence.get(&person.id) {
                for resent in &ev.resents {
                    if let Some(others) = by_address.get(&resent.to_ascii_lowercase()) {
                        for &other in others {
                            if other != index {
                                pairs.insert(if index < other {
                                    (index, other)
                                } else {
                                    (other, index)
                                });
                            }
                        }
                    }
                }
            }
        }

        pairs
    }

    fn took_over(
        &self,
        a: &postio_model::Contact,
        b: &postio_model::Contact,
    ) -> Option<(String, String, u32)> {
        let first = |p: &postio_model::Contact| {
            p.addresses
                .first()
                .map(|x| x.address.address.clone())
                .unwrap_or_default()
        };
        for (old, new) in [(a, b), (b, a)] {
            let (Some(old_threads), Some(new_threads)) = (
                self.thread_spans.get(&old.id),
                self.thread_spans.get(&new.id),
            ) else {
                continue;
            };
            let (small, large, flipped) = if old_threads.len() <= new_threads.len() {
                (old_threads, new_threads, false)
            } else {
                (new_threads, old_threads, true)
            };
            let mut count: u32 = 0;
            for (thread_id, &(s_min, s_max)) in small {
                if let Some(&(l_min, l_max)) = large.get(thread_id) {
                    let (old_last, new_first) = if flipped {
                        (l_max, s_min)
                    } else {
                        (s_max, l_min)
                    };
                    if old_last < new_first {
                        count = count.saturating_add(1);
                    }
                }
            }
            if count > 0 {
                return Some((first(old), first(new), count));
            }
        }
        None
    }

    fn pair_evidence(
        &self,
        a: &postio_model::Contact,
        b: &postio_model::Contact,
        read_signatures: bool,
    ) -> postio_model::PairEvidence {
        let ev_a = self.evidence.get(&a.id);
        let ev_b = self.evidence.get(&b.id);
        let shared = |pick: fn(&ContactEvidenceSet) -> &[String]| -> Option<String> {
            let (Some(ea), Some(eb)) = (ev_a, ev_b) else {
                return None;
            };
            let (sa, sb) = (pick(ea), pick(eb));
            sa.iter().find(|v| sb.contains(v)).cloned()
        };
        let signature = if read_signatures {
            shared(|e| &e.signatures)
        } else {
            None
        };
        let card = shared(|e| &e.cards);
        let phone = if read_signatures {
            shared(|e| &e.phones)
        } else {
            None
        };
        let mut resent = None;
        for (sender, other) in [(a, b), (b, a)] {
            let Some(ev) = self.evidence.get(&sender.id) else {
                continue;
            };
            if let Some(from) = ev.resents.iter().find(|value| {
                other
                    .addresses
                    .iter()
                    .any(|owned| owned.address.address.eq_ignore_ascii_case(value))
            }) {
                let to = sender
                    .addresses
                    .first()
                    .map(|owned| owned.address.address.clone())
                    .unwrap_or_default();
                resent = Some((from.clone(), to));
                break;
            }
        }
        postio_model::PairEvidence {
            signature,
            phone,
            resent,
            card,
        }
    }

    fn score_pair(
        &self,
        a: &postio_model::Contact,
        b: &postio_model::Contact,
        replies: u32,
        read_signatures: bool,
    ) -> Option<(Vec<postio_classify::duplicates::Evidence>, u32)> {
        use postio_classify::duplicates::{Pair, Side, score};

        let side = |person: &postio_model::Contact,
                    signature: Option<&postio_model::SignatureDetails>| Side {
            name: person.shown_as().into_owned(),
            addresses: person
                .addresses
                .iter()
                .map(|owned| owned.address.address.clone())
                .collect(),
            title: person
                .title
                .clone()
                .or_else(|| signature.and_then(|s| s.title.clone())),
            company: person
                .organization
                .clone()
                .or_else(|| signature.and_then(|s| s.company.clone())),
        };
        let sig_a = read_signatures
            .then(|| self.signatures.get(&a.id))
            .flatten();
        let sig_b = read_signatures
            .then(|| self.signatures.get(&b.id))
            .flatten();
        let took = self.took_over(a, b);
        let noted = self.pair_evidence(a, b, read_signatures);
        let pair = Pair {
            took_over_in_threads: took.as_ref().map_or(0, |(_, _, n)| *n),
            took_over: took.map(|(old, new, _)| (old, new)),
            replies,
            shared_phone: noted.phone,
            same_card: noted.card,
            signature: noted.signature.and_then(|key| {
                let mut parts = key.split('|').skip(1);
                let spelled = |folded: &str, real: [&Option<String>; 2]| {
                    real.into_iter()
                        .flatten()
                        .find(|text| text.to_lowercase() == folded)
                        .cloned()
                        .unwrap_or_else(|| words_cased(folded))
                };
                Some((
                    spelled(parts.next()?, [&a.title, &b.title]),
                    spelled(parts.next()?, [&a.organization, &b.organization]),
                ))
            }),
            forwards_from: noted.resent.as_ref().map(|(from, _)| from.clone()),
            forwards_to: noted.resent.map(|(_, to)| to),
        };
        let scored = score(&side(a, sig_a), &side(b, sig_b), &pair)?;
        Some((scored.evidence, scored.score))
    }
}

fn words_cased(folded: &str) -> String {
    folded
        .split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn groups_of(
    scored: Vec<(
        postio_model::Contact,
        postio_model::Contact,
        Vec<postio_classify::duplicates::Evidence>,
        u32,
    )>,
) -> Vec<postio_model::MergeGroup> {
    let mut groups: Vec<(
        Vec<postio_model::Contact>,
        Vec<Vec<postio_classify::duplicates::Evidence>>,
        u32,
    )> = Vec::new();
    for (a, b, evidence, score) in scored {
        let at = groups
            .iter()
            .position(|(people, _, _)| people.iter().any(|p| p.id == a.id || p.id == b.id));
        match at {
            Some(at) => {
                let (people, lists, total) = &mut groups[at];
                for person in [a, b] {
                    if !people.iter().any(|p| p.id == person.id) {
                        people.push(person);
                    }
                }
                lists.push(evidence);
                *total = (*total).max(score);
            }
            None => groups.push((vec![a, b], vec![evidence], score)),
        }
    }
    groups.sort_by_key(|(people, _, score)| std::cmp::Reverse((*score, people.len())));
    groups
        .into_iter()
        .map(|(mut people, lists, _)| {
            people.sort_by_key(|p| {
                (
                    std::cmp::Reverse(p.is_saved()),
                    std::cmp::Reverse(p.times_seen),
                )
            });
            let evidence = postio_classify::duplicates::describe(
                people.len(),
                &lists,
                people[0].shown_as().as_ref(),
            );
            postio_model::MergeGroup { people, evidence }
        })
        .collect()
}

/// The body is read from the store, never fetched, and parsed locally; what it said is kept nowhere
/// until the user adds the contact.
async fn introduction(
    database: &Store,
    reader: &postio_storage::Checkout,
    person: &postio_model::Contact,
) -> Option<postio_model::Introduction> {
    let (message, received, with) = ContactRepository::new(reader)
        .introduction_facts(person)
        .await
        .ok()
        .flatten()?;
    // Off: who and when are still said; the signature is not parsed.
    let details = if contact_suggestions(database)
        .await
        .is_on(postio_model::Suggestion::ReadSignatures)
    {
        let body = crate::search::stored_body(database, message).await;
        postio_classify::signature::parse(body.text.as_deref().unwrap_or(""))
    } else {
        postio_model::SignatureDetails::default()
    };
    Some(postio_model::Introduction {
        details,
        last_at: Some(received),
        with,
    })
}

pub const FILTER_CAP: u32 = 200;

fn store_error(error: postio_storage::Error) -> postio_model::listing::StoreError {
    tracing::warn!(%error, "could not read contacts");
    postio_model::listing::StoreError::new("Could not read contacts")
}

/// Carries the previous row's sort key so the list can tell whether its first row starts a new
/// letter without another read.
pub async fn contacts_page(
    database: &Store,
    tab: postio_model::ContactTab,
    after: Option<(String, postio_model::ContactId)>,
    skip: u32,
    limit: u32,
) -> Result<postio_model::ContactsPageRead, postio_model::listing::StoreError> {
    let reader = database.read().await?;
    let contacts = ContactRepository::new(&reader);
    let cursor = after
        .as_ref()
        .map(|(key, id)| postio_storage::repository::ContactCursor::from_parts(key.clone(), *id));
    if skip == 0 {
        let rows = contacts
            .page_kinds(tab.kinds(), cursor.as_ref(), 0, limit)
            .await
            .map_err(store_error)?;
        return Ok(postio_model::ContactsPageRead {
            rows,
            before: after.map(|(key, _)| key),
        });
    }
    // One row early, to know what the first row follows.
    let mut rows = contacts
        .page_kinds(tab.kinds(), cursor.as_ref(), skip - 1, limit + 1)
        .await
        .map_err(store_error)?;
    let before = (!rows.is_empty()).then(|| rows.remove(0).sort_key);
    Ok(postio_model::ContactsPageRead { rows, before })
}

pub async fn contacts_filtered(
    database: &Store,
    tab: postio_model::ContactTab,
    text: &str,
    cap: u32,
) -> Result<Vec<postio_model::ContactListRow>, postio_model::listing::StoreError> {
    let reader = database.read().await?;
    ContactRepository::new(&reader)
        .filtered_kinds(tab.kinds(), text, cap.min(FILTER_CAP))
        .await
        .map_err(store_error)
}

pub async fn contacts_overview(
    database: &Store,
) -> Result<postio_model::ContactsOverview, postio_model::listing::StoreError> {
    let duplicates = contact_suggestions(database)
        .await
        .is_on(postio_model::Suggestion::SuggestMerges);
    let mut overview = {
        let reader = database.read().await?;
        ContactRepository::new(&reader)
            .overview(false)
            .await
            .map_err(store_error)?
    };
    if duplicates {
        let groups = contact_review(database, &[]).await.len();
        overview.review.duplicates = u32::try_from(groups).map_or(postio_model::REVIEW_CAP, |n| {
            n.min(postio_model::REVIEW_CAP)
        });
    }
    Ok(overview)
}

pub async fn contact_card(
    database: &Store,
    person: postio_model::ContactId,
    now: jiff::Timestamp,
) -> Result<Option<postio_model::ContactCardRead>, postio_model::listing::StoreError> {
    let reader = database.read().await?;
    ContactRepository::new(&reader)
        .card(person, postio_model::month_key(now) - 11)
        .await
        .map_err(store_error)
}

pub async fn contact_group_names(
    database: &Store,
) -> Result<Vec<String>, postio_model::listing::StoreError> {
    let reader = database.read().await?;
    postio_storage::repository::ContactGroupRepository::new(&reader)
        .list()
        .await
        .map(|groups| groups.into_iter().map(|group| group.name).collect())
        .map_err(store_error)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatchUpProgress {
    pub made: usize,
    pub total: usize,
}

/// One transaction per batch so live sync is never held up. Logs counts only.
pub async fn catch_up(
    database: &Store,
    batch: u32,
    mut progress: impl FnMut(CatchUpProgress),
) -> Result<usize, String> {
    let failed = |error: postio_storage::Error| {
        tracing::warn!(%error, "could not build contacts");
        "Could not build contacts".to_owned()
    };
    let connection = database.connect().await.map_err(failed)?;
    let contacts = ContactRepository::new(&connection);
    let total = contacts.unowned_count().await.map_err(failed)? as usize;
    let (mut made, mut before) = (0, None);
    loop {
        let step = contacts
            .catch_up_batch(before, batch)
            .await
            .map_err(failed)?;
        made += step.made;
        before = step.last;
        if step.made > 0 {
            progress(CatchUpProgress { made, total });
        }
        if step.done {
            break;
        }
    }
    if made > 0 {
        tracing::info!(made, total, "built contacts");
    }
    Ok(made)
}

/// A user-chosen kind is never touched; a higher `KIND_VERSION` re-decides everyone. Reads counts,
/// never mail.
pub async fn detect_kinds(database: &Store, batch: u32) -> Result<usize, String> {
    let failed = |error: postio_storage::Error| {
        tracing::warn!(%error, "could not decide what sort of correspondents people are");
        "Could not sort contacts".to_owned()
    };
    // Off: nobody is sorted and no counts are read.
    if !contact_suggestions(database)
        .await
        .is_on(postio_model::Suggestion::RecogniseKinds)
    {
        return Ok(0);
    }
    let connection = database.connect().await.map_err(failed)?;
    let contacts = ContactRepository::new(&connection);
    let rules = postio_classify::kind::KindRules::shipped();
    let version = postio_classify::kind::KIND_VERSION;
    let mut decided = 0;
    loop {
        let people = contacts
            .pending_kinds(version, batch)
            .await
            .map_err(failed)?;
        for person in &people {
            // No mail to count: a person until there is some; deciding them anyway takes them out
            // of the walk.
            let kind = match contacts.kind_signals(*person).await.map_err(failed)? {
                Some(signals) => postio_classify::kind::detect(&signals, rules).kind,
                None => postio_model::ContactKind::Person,
            };
            contacts
                .set_detected_kind(*person, kind, version)
                .await
                .map_err(failed)?;
            decided += 1;
        }
        if people.len() < batch as usize {
            break;
        }
    }
    if decided > 0 {
        tracing::info!(decided, version, "sorted contacts by kind");
    }
    Ok(decided)
}

/// `(address, "app" | "paper")`, one entry per address of each person who chose one.
pub async fn treatments(
    database: &Store,
) -> Result<Vec<(String, String)>, postio_model::listing::StoreError> {
    let reader = database.read().await?;
    Ok(
        postio_storage::repository::ContactSettingsRepository::new(&reader)
            .treatments()
            .await?,
    )
}

/// Covers every address the person owns; an unseen address is made a person to hold it.
pub async fn set_treatment(
    database: &Store,
    address: &str,
    treatment: Option<&str>,
) -> Result<(), postio_model::listing::StoreError> {
    use postio_storage::repository::ContactSettingsRepository;
    if treatment.is_some_and(|t| !matches!(t, "app" | "paper")) {
        return Err(postio_model::listing::StoreError::new(
            "A treatment is app or paper",
        ));
    }
    let connection = database.connect().await?;
    let people = ContactRepository::new(&connection);
    let email = postio_model::EmailAddress::new(None::<String>, address.trim());
    let person = match (people.by_address(address.trim()).await?, treatment) {
        (Some(person), _) => person.id,
        (None, None) => return Ok(()),
        (None, Some(_)) => people
            .person_for_email(&email)
            .await
            .map_err(|_| postio_model::listing::StoreError::new("That is not a sender"))?,
    };
    let settings = ContactSettingsRepository::new(&connection);
    let mut held = settings.get(person).await?;
    held.html_treatment = treatment.map(str::to_owned);
    settings.put(person, &held).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    use postio_storage::test_support;

    use super::*;

    const FILE: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Yara Quux\r\n\
EMAIL;TYPE=INTERNET,PREF:yara@home.example\r\nEMAIL:yara@work.example\r\n\
X-VENDOR:kept\r\nEND:VCARD\r\n\
BEGIN:VCARD\r\nVERSION:4.0\r\nUID:urn:uuid:z\r\nFN:Zebulon Quux\r\nEMAIL:zq@example.net\r\nEND:VCARD\r\n\
BEGIN:VCARD\r\nVERSION:4.0\r\nKIND:group\r\nFN:Quuxes\r\nMEMBER:urn:uuid:z\r\n\
MEMBER:mailto:yara@work.example\r\nEND:VCARD\r\n";

    #[derive(Clone, Default)]
    struct Captured(Arc<Mutex<Vec<u8>>>);

    impl Write for Captured {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("log buffer").extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    async fn egress_rows(database: &Store) -> i64 {
        let connection = database.connect().await.expect("a connection");
        postio_storage::sql::scalar(&connection, "SELECT count(*) FROM egress_log", ())
            .await
            .expect("count the egress log")
    }

    #[tokio::test]
    async fn an_import_then_an_export_round_trips_and_leaks_nothing() {
        let log = Captured::default();
        let _logging = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .with_max_level(tracing::Level::DEBUG)
                .with_ansi(false)
                .with_writer({
                    let log = log.clone();
                    move || log.clone()
                })
                .finish(),
        );
        let database = test_support::memory().await;
        postio_storage::seed::seed_small(&database, 11).await;
        let egress_before = egress_rows(&database).await;

        let summary = import_vcards(&database, FILE.as_bytes())
            .await
            .expect("the import");
        assert_eq!(summary.people_created, 2);
        assert_eq!(summary.groups_created, 1);
        let line = postio_ui::contacts::import_summary_line(&summary);
        assert!(
            line.contains("2 new people") && line.contains("1 group"),
            "{line}"
        );

        let (written, count) = export_vcards(&database, ExportScope::View(ContactView::Written))
            .await
            .expect("the export");
        assert!(written.contains("FN:Yara Quux") && written.contains("FN:Zebulon Quux"));
        assert!(
            written.contains("X-VENDOR:kept"),
            "the card's own lines survive"
        );
        assert!(written.contains("FN:Quuxes"), "and the group they are in");
        let people = written.matches("BEGIN:VCARD").count() - written.matches("KIND:group").count();
        assert_eq!(
            people, count,
            "exactly the people the view lists -- none of the mail-only senders"
        );

        assert_eq!(egress_rows(&database).await, egress_before);
        let logged = String::from_utf8_lossy(&log.0.lock().expect("log")).into_owned();
        assert!(logged.contains("imported contacts"), "{logged}");
        for private in ["Yara", "Zebulon", "yara@", "zq@", "Quuxes"] {
            assert!(
                !logged.contains(private),
                "the log named {private}: {logged}"
            );
        }
    }

    async fn old_mail(database: &Store, from: &str, days: i64) {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let mut message = postio_model::Message::new(
            account.id,
            inbox,
            jiff::civil::datetime(2026, 3, 1, 12, 0, 0, 0)
                .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .unwrap()
                .timestamp()
                + jiff::SignedDuration::from_hours(24 * days),
        );
        message.from = vec![postio_model::EmailAddress::new(Some("Old Friend"), from)];
        message.to = vec![account.address.clone()];
        postio_storage::repository::MessageRepository::new(&connection)
            .create(&mut message)
            .await
            .expect("store old mail");
        test_support::mark_contacts_history(&connection).await;
    }

    #[tokio::test]
    async fn a_card_on_a_sender_with_no_person_makes_one_and_a_stranger_gets_none() {
        let database = test_support::memory().await;
        old_mail(&database, "friend@example.org", 1).await;

        let none = contact_for_address(&database, "nobody@example.org").await;
        assert!(
            none.is_none(),
            "an address the store never saw is not a person"
        );

        let made = contact_for_address(&database, "Friend@Example.org")
            .await
            .expect("a person is made on demand");
        assert_eq!(made.display_name(), "Old Friend");
        let again = contact_for_address(&database, "friend@example.org")
            .await
            .expect("and found again");
        assert_eq!(again.id, made.id, "one person, however often it is asked");
    }

    #[tokio::test]
    async fn a_glance_at_a_sender_is_the_person_their_counts_and_where_mail_arrives() {
        let database = test_support::memory().await;
        old_mail(&database, "friend@example.org", 1).await;
        let now = jiff::civil::datetime(2026, 3, 9, 12, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp();

        assert!(
            contact_glance(&database, "nobody@example.org", now)
                .await
                .is_none()
        );
        let glance = contact_glance(&database, "Friend@Example.org", now)
            .await
            .expect("a glance at someone the mail knows");
        assert_eq!(glance.person.display_name(), "Old Friend");
        assert_eq!(glance.stats.messages, 1);
        assert_eq!(glance.arrival, None);
        assert_eq!(glance.default_arrival, postio_model::ContactArrival::Inbox);
        assert!(glance.open.is_empty());

        let connection = database.connect().await.unwrap();
        postio_storage::repository::ContactSettingsRepository::new(&connection)
            .put(
                glance.person.id,
                &postio_model::ContactSettings {
                    arrival: Some(postio_model::ContactArrival::Digest),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let again = contact_glance(&database, "friend@example.org", now)
            .await
            .unwrap();
        assert_eq!(again.arrival, Some(postio_model::ContactArrival::Digest));
    }

    async fn first_mail(database: &Store, from: &str, body: &str) {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let ben = postio_model::EmailAddress::new(Some("Ben Adeyemi"), "ben@example.net");
        ContactRepository::new(&connection)
            .create(Some("Ben Adeyemi"), std::slice::from_ref(&ben))
            .await
            .expect("a saved contact");
        let mut message = postio_model::Message::new(
            account.id,
            inbox,
            jiff::civil::datetime(2026, 3, 9, 9, 0, 0, 0)
                .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .unwrap()
                .timestamp(),
        );
        message.from = vec![postio_model::EmailAddress::new(Some("Jonas Weber"), from)];
        message.to = vec![account.address.clone()];
        message.cc = vec![ben];
        let repository = postio_storage::repository::MessageRepository::new(&connection);
        repository.create(&mut message).await.expect("store mail");
        repository
            .set_body(
                message.id,
                &postio_storage::repository::StoredBody {
                    text: Some(body.to_owned()),
                    html: None,
                    headers: None,
                    headers_truncated: false,
                    encoding_problems: false,
                },
                postio_model::BodyState::Full,
            )
            .await
            .expect("a body");
        test_support::mark_contacts_history(&connection).await;
    }

    #[tokio::test]
    async fn a_sender_not_yet_saved_is_introduced_by_their_signature_and_who_was_on_copy() {
        let database = test_support::memory().await;
        first_mail(
            &database,
            "jonas@harbordata.example",
            "Hi, I help teams move analytics off the warehouse.\n\nBest,\nJonas Weber\nPartnerships \u{b7} Harbor Data Co.\n+1 555 0142\nharbordata.example\n",
        )
        .await;
        let now = jiff::civil::datetime(2026, 3, 9, 12, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp();
        let glance = contact_glance(&database, "jonas@harbordata.example", now)
            .await
            .expect("a glance");
        let intro = glance.introduction.expect("not saved, so introduced");
        assert_eq!(intro.details.title.as_deref(), Some("Partnerships"));
        assert_eq!(intro.details.company.as_deref(), Some("Harbor Data Co."));
        assert_eq!(intro.details.phones, ["+1 555 0142"]);
        assert_eq!(intro.with, ["Ben Adeyemi"]);
        assert!(intro.last_at.is_some());

        let ben = contact_glance(&database, "ben@example.net", now)
            .await
            .expect("ben");
        assert!(
            ben.introduction.is_none(),
            "saved people are not introduced"
        );

        let connection = database.connect().await.unwrap();
        postio_storage::repository::ContactSettingsRepository::new(&connection)
            .put(
                glance.person.id,
                &postio_model::ContactSettings {
                    ignored: true,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let again = contact_glance(&database, "jonas@harbordata.example", now)
            .await
            .unwrap();
        assert!(again.introduction.is_none(), "ignored, so never offered");
    }

    #[tokio::test]
    async fn the_demos_new_sender_is_introduced_the_way_screen_05_draws_it() {
        let (database, _) = postio_demo::demo().await;
        let now = jiff::civil::datetime(2026, 3, 9, 12, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp();
        let glance = contact_glance(&database, postio_demo::NEW_SENDER, now)
            .await
            .expect("the demo's new sender");
        let intro = glance.introduction.expect("not saved, so introduced");
        assert_eq!(intro.details.title.as_deref(), Some("Partnerships"));
        assert_eq!(intro.details.company.as_deref(), Some("Harbor Data Co."));
        assert_eq!(intro.with, ["Ben Adeyemi"]);
    }

    #[tokio::test]
    async fn the_review_offers_look_alikes_with_their_evidence_and_nothing_without_any() {
        let database = test_support::memory().await;
        let (ada, a_moreno, ben) = {
            let connection = database.connect().await.unwrap();
            let contacts = ContactRepository::new(&connection);
            let make = |name: &'static str, address: &'static str| {
                let contacts = &contacts;
                async move {
                    contacts
                        .create(
                            Some(name),
                            &[postio_model::EmailAddress::new(None::<String>, address)],
                        )
                        .await
                        .unwrap()
                }
            };
            (
                make("Ada Moreno", "ada@example.org").await,
                make("ada  moreno", "a.moreno@example.net").await,
                make("Ben Adeyemi", "ben@example.net").await,
            )
        };
        let groups = contact_review(&database, &[]).await;
        assert_eq!(groups.len(), 1, "Ben matches nobody: {groups:?}");
        let ids: Vec<_> = groups[0].people.iter().map(|p| p.id).collect();
        assert!(ids.contains(&ada) && ids.contains(&a_moreno) && !ids.contains(&ben));
        assert_eq!(groups[0].evidence.len(), 1);
        assert!(
            groups[0].evidence[0].contains("Ada Moreno"),
            "{:?}",
            groups[0].evidence
        );

        let chosen = contact_merge_of(&database, &[ada, ben])
            .await
            .expect("a group");
        assert_eq!(chosen.evidence, ["You chose these records."]);
        assert!(
            contact_merge_of(&database, &[ada]).await.is_none(),
            "one is not a merge"
        );
    }

    async fn turn_off(database: &Store, which: postio_model::Suggestion) {
        let connection = database.connect().await.expect("a connection");
        postio_storage::repository::ContactSuggestionRepository::new(&connection)
            .set(which, false)
            .await
            .expect("a switch");
    }

    #[tokio::test]
    async fn with_read_signatures_off_nothing_reads_a_signature_and_the_rest_of_the_introduction_stays()
     {
        let database = test_support::memory().await;
        first_mail(
            &database,
            "jonas@harbordata.example",
            "Best,\nJonas Weber\nPartnerships \u{b7} Harbor Data Co.\n+1 555 0142\nharbordata.example\n",
        )
        .await;
        let now = jiff::civil::datetime(2026, 3, 9, 12, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp();
        let on = contact_glance(&database, "jonas@harbordata.example", now)
            .await
            .expect("a glance");
        assert!(!contact_seen(&database, on.person.id).await.is_empty());

        turn_off(&database, postio_model::Suggestion::ReadSignatures).await;
        let off = contact_glance(&database, "jonas@harbordata.example", now)
            .await
            .expect("a glance");
        let intro = off.introduction.expect("still introduced: who and when");
        assert_eq!(intro.details, postio_model::SignatureDetails::default());
        assert_eq!(intro.with, ["Ben Adeyemi"], "the copy is not a signature");
        assert!(intro.last_at.is_some());
        assert!(
            contact_seen(&database, off.person.id).await.is_empty(),
            "the Edit form's Seen in mail has nothing to offer"
        );
    }

    #[tokio::test]
    async fn with_suggest_merging_off_the_review_and_its_count_do_no_discovery() {
        let database = test_support::memory().await;
        {
            let connection = database.connect().await.unwrap();
            let contacts = ContactRepository::new(&connection);
            for (name, address) in [
                ("Ada Moreno", "ada@example.org"),
                ("ada  moreno", "a.moreno@example.net"),
            ] {
                contacts
                    .create(
                        Some(name),
                        &[postio_model::EmailAddress::new(None::<String>, address)],
                    )
                    .await
                    .unwrap();
            }
        }
        assert_eq!(contact_review(&database, &[]).await.len(), 1);
        let counted = contacts_overview(&database).await.unwrap();
        assert_eq!(counted.review.duplicates, 1);

        turn_off(&database, postio_model::Suggestion::SuggestMerges).await;
        assert!(
            contact_review(&database, &[]).await.is_empty(),
            "nothing is looked for, so nothing is offered"
        );
        assert_eq!(
            contacts_overview(&database)
                .await
                .unwrap()
                .review
                .duplicates,
            0
        );
        let (ada, other) = {
            let connection = database.connect().await.unwrap();
            let contacts = ContactRepository::new(&connection);
            (
                contacts
                    .by_address("ada@example.org")
                    .await
                    .unwrap()
                    .unwrap()
                    .id,
                contacts
                    .by_address("a.moreno@example.net")
                    .await
                    .unwrap()
                    .unwrap()
                    .id,
            )
        };
        assert!(contact_merge_of(&database, &[ada, other]).await.is_some());
    }

    #[tokio::test]
    async fn the_review_count_is_the_groups_the_sheet_shows_and_falls_when_one_is_dismissed() {
        let database = test_support::memory().await;
        {
            let connection = database.connect().await.unwrap();
            let contacts = ContactRepository::new(&connection);
            for (name, address) in [
                ("Ada Moreno", "ada@example.org"),
                ("ada  moreno", "a.moreno@example.net"),
                ("Ada  Moreno", "ada.m@example.com"),
                ("Ben Adeyemi", "ben@example.org"),
                ("ben adeyemi", "ben@example.net"),
            ] {
                contacts
                    .create(
                        Some(name),
                        &[postio_model::EmailAddress::new(None::<String>, address)],
                    )
                    .await
                    .unwrap();
            }
        }
        let groups = contact_review(&database, &[]).await;
        assert_eq!(groups.len(), 2, "{groups:?}");
        assert_eq!(
            contacts_overview(&database)
                .await
                .unwrap()
                .review
                .duplicates,
            2,
            "the strip counts what the sheet pages through, not suggested pairs"
        );
        {
            let connection = database.connect().await.unwrap();
            let contacts = ContactRepository::new(&connection);
            let people = &groups[0].people;
            for (i, a) in people.iter().enumerate() {
                for b in &people[i + 1..] {
                    contacts.dismiss(&[(a.id, b.id)]).await.unwrap();
                }
            }
        }
        assert_eq!(
            contacts_overview(&database)
                .await
                .unwrap()
                .review
                .duplicates,
            1
        );
    }

    #[tokio::test]
    async fn with_recognise_kinds_off_the_kind_pass_reads_nothing_and_decides_nobody_until_it_is_on()
     {
        let database = test_support::memory().await;
        {
            let connection = database.connect().await.expect("a connection");
            let (account, inbox) = test_support::account_with_inbox(&connection).await;
            for day in 0..6 {
                let mut message = postio_model::Message::new(
                    account.id,
                    inbox,
                    jiff::civil::datetime(2026, 3, 1, 12, 0, 0, 0)
                        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                        .unwrap()
                        .timestamp()
                        + jiff::SignedDuration::from_hours(24 * day),
                );
                message.from = vec![postio_model::EmailAddress::new(
                    Some("Ledger Weekly"),
                    "news@ledger.example",
                )];
                message.to = vec![account.address.clone()];
                message.promoted = Some(postio_model::promoted::PromotedHeaders {
                    unsubscribe_offered: true,
                    automation: postio_model::promoted::PRECEDENCE_BULK,
                });
                postio_storage::repository::MessageRepository::new(&connection)
                    .create(&mut message)
                    .await
                    .expect("store");
            }
        }
        catch_up(&database, 10, |_| {}).await.expect("people");
        turn_off(&database, postio_model::Suggestion::RecogniseKinds).await;
        assert_eq!(detect_kinds(&database, 10).await.unwrap(), 0);
        let kind = || async {
            let connection = database.connect().await.unwrap();
            ContactRepository::new(&connection)
                .by_address("news@ledger.example")
                .await
                .unwrap()
                .unwrap()
                .kind
        };
        assert_eq!(
            kind().await,
            postio_model::ContactKind::Person,
            "never told apart"
        );
        {
            let connection = database.connect().await.unwrap();
            postio_storage::repository::ContactSuggestionRepository::new(&connection)
                .set(postio_model::Suggestion::RecogniseKinds, true)
                .await
                .unwrap();
        }
        assert_eq!(detect_kinds(&database, 10).await.unwrap(), 1);
        assert_eq!(kind().await, postio_model::ContactKind::Newsletter);
    }

    #[tokio::test]
    async fn people_written_to_are_saved_only_while_the_switch_is_on() {
        let database = test_support::memory().await;
        let (written, only_read) = {
            let connection = database.connect().await.unwrap();
            let contacts = ContactRepository::new(&connection);
            let make = |name: &'static str, address: &'static str| {
                let contacts = &contacts;
                async move {
                    contacts
                        .create(
                            Some(name),
                            &[postio_model::EmailAddress::new(None::<String>, address)],
                        )
                        .await
                        .unwrap()
                }
            };
            let written = make("Grace Oyelaran", "grace@example.org").await;
            let read = make("Marco Ruiz", "marco@example.net").await;
            postio_storage::sql::execute(
                &connection,
                "UPDATE contacts SET written = 2, saved_at = NULL WHERE id = ?1",
                postio_storage::sql::bind![written.get()],
            )
            .await
            .unwrap();
            (written, read)
        };
        let saved = |who: postio_model::ContactId| {
            let database = database.clone();
            async move {
                let connection = database.connect().await.unwrap();
                ContactRepository::new(&connection)
                    .get(who)
                    .await
                    .unwrap()
                    .unwrap()
                    .is_saved()
            }
        };
        assert_eq!(save_people_written_to(&database).await.unwrap(), 0);
        assert!(!saved(written).await);

        {
            let connection = database.connect().await.unwrap();
            postio_storage::repository::ContactSuggestionRepository::new(&connection)
                .set(postio_model::Suggestion::SaveAutomatically, true)
                .await
                .unwrap();
        }
        assert_eq!(save_people_written_to(&database).await.unwrap(), 1);
        assert!(saved(written).await);
        assert!(
            !saved(only_read).await,
            "mail they sent is not mail you wrote"
        );
        assert_eq!(save_people_written_to(&database).await.unwrap(), 0, "once");
    }

    async fn two_addresses_one_person(
        database: &Store,
    ) -> (postio_model::MessageId, postio_model::MessageId) {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let repository = postio_storage::repository::MessageRepository::new(&connection);
        let mut ids = Vec::new();
        for (from, day) in [("a.moreno@example.net", 1), ("ada@example.org", 40)] {
            let mut message = postio_model::Message::new(
                account.id,
                inbox,
                jiff::civil::datetime(2026, 1, 1, 12, 0, 0, 0)
                    .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                    .unwrap()
                    .timestamp()
                    + jiff::SignedDuration::from_hours(24 * day),
            );
            message.from = vec![postio_model::EmailAddress::new(None::<String>, from)];
            message.to = vec![account.address.clone()];
            repository.create(&mut message).await.expect("a message");
            ids.push(message.id);
        }
        test_support::mark_contacts_history(&connection).await;
        ContactRepository::new(&connection)
            .catch_up_batch(None, 100)
            .await
            .expect("people");
        (ids[0], ids[1])
    }

    #[tokio::test]
    async fn a_pair_with_only_a_signature_a_phone_or_a_resent_from_is_found_with_that_line() {
        use postio_model::EvidenceKind;
        for (kind, values, expect) in [
            (
                EvidenceKind::Signature,
                ["ada moreno|finance lead|northwind partners"; 2],
                "The same signature on both",
            ),
            (
                EvidenceKind::Phone,
                ["+1 555 0119"; 2],
                "give the phone number +1 555 0119",
            ),
        ] {
            let database = test_support::memory().await;
            let (old, new) = two_addresses_one_person(&database).await;
            {
                let connection = database.connect().await.unwrap();
                let contacts = ContactRepository::new(&connection);
                for (message, value) in [old, new].into_iter().zip(values) {
                    contacts
                        .record_evidence(message, &[(kind, value.to_owned())])
                        .await
                        .unwrap();
                }
            }
            let groups = contact_review(&database, &[]).await;
            assert_eq!(groups.len(), 1, "{kind:?}: {groups:?}");
            assert!(
                groups[0].evidence.iter().any(|line| line.contains(expect)),
                "{kind:?}: {:?}",
                groups[0].evidence
            );
        }

        let database = test_support::memory().await;
        let (_old, new) = two_addresses_one_person(&database).await;
        {
            let connection = database.connect().await.unwrap();
            ContactRepository::new(&connection)
                .record_evidence(
                    new,
                    &[(EvidenceKind::Resent, "a.moreno@example.net".to_owned())],
                )
                .await
                .unwrap();
        }
        let groups = contact_review(&database, &[]).await;
        assert_eq!(groups.len(), 1);
        assert_eq!(
            groups[0].evidence,
            ["ada@example.org forwards from a.moreno@example.net (Resent-From header)"]
        );
    }

    #[tokio::test]
    async fn an_imported_card_that_looks_like_someone_you_have_is_offered_in_the_review() {
        let database = test_support::memory().await;
        let card = |uid: &str, address: &str| {
            format!(
                "BEGIN:VCARD\r\nVERSION:4.0\r\nUID:{uid}\r\nFN:Ada Moreno\r\nEMAIL:{address}\r\nTEL:+1 555 0119\r\nEND:VCARD\r\n"
            )
        };
        let first = import_vcards(&database, card("urn:uuid:a", "ada@example.org").as_bytes())
            .await
            .expect("a first import");
        assert_eq!((first.people_created, first.look_alikes), (1, 0));
        assert!(
            contact_review(&database, &[]).await.is_empty(),
            "one Ada is no review"
        );

        let second = import_vcards(
            &database,
            card("urn:uuid:b", "a.moreno@example.net").as_bytes(),
        )
        .await
        .expect("a second import, another address");
        assert_eq!((second.people_created, second.look_alikes), (1, 1));
        let groups = contact_review(&database, &[]).await;
        assert_eq!(groups.len(), 1, "never a silent duplicate: {groups:?}");
        assert!(
            groups[0]
                .evidence
                .iter()
                .any(|line| line.contains("phone number")),
            "{:?}",
            groups[0].evidence
        );
    }

    #[tokio::test]
    async fn the_review_after_an_import_looks_at_what_the_import_found_first() {
        let (database, _) = postio_demo::demo().await;
        let summary = import_vcards(&database, postio_demo::IMPORT_VCF.as_bytes())
            .await
            .expect("the demo's file imports");
        let plain = contact_review(&database, &[]).await;
        assert!(
            plain[0]
                .people
                .iter()
                .any(|p| p.display_name() == "Ada Moreno"),
            "left to its own order the three Adas lead"
        );
        let first = contact_review(&database, &summary.touched).await;
        assert!(
            first[0].people.iter().any(|p| p
                .addresses
                .iter()
                .any(|a| a.address.address == "ben@adeyemi.example")),
            "the import's own look-alike leads: {:?}",
            first[0]
                .people
                .iter()
                .map(|p| p.display_name().to_owned())
                .collect::<Vec<_>>()
        );
        assert_eq!(first.len(), plain.len(), "the rest still follow");
    }

    #[tokio::test]
    async fn a_sync_dry_run_over_the_demo_says_what_would_happen_and_writes_nothing() {
        use postio_contact_sync::{ExternalRecord, Fields, Scope};
        let (database, _) = postio_demo::demo().await;
        let theirs =
            |id: &str, given: &str, family: &str, address: &str, title: &str| ExternalRecord {
                id: id.to_owned(),
                label: format!("{given} {family}"),
                fields: Fields {
                    given: given.to_owned(),
                    family: family.to_owned(),
                    emails: [address.to_owned()].into_iter().collect(),
                    phones: Vec::new(),
                    organization: String::new(),
                    title: title.to_owned(),
                },
            };
        let externals = vec![
            theirs(
                "x1",
                "Marisol",
                "Quint",
                "marisol@example.com",
                "Head of finance",
            ),
            theirs("x9", "Zed", "Zimmer", "zed@example.org", ""),
        ];
        let before = fingerprint(&database).await;
        let plan = contacts_sync_plan(
            &database,
            &externals,
            Scope::PeopleAndCompanies,
            postio_contact_sync::Mode::TwoWay,
        )
        .await
        .expect("a plan");
        assert_eq!(
            fingerprint(&database).await,
            before,
            "a dry run writes nothing in Postio"
        );
        assert!(plan.deletes.is_empty());
        assert_eq!(
            plan.matches.len(),
            1,
            "Marisol is matched by her address: {plan:?}"
        );
        assert_eq!(
            plan.imports
                .iter()
                .map(|i| i.label.as_str())
                .collect::<Vec<_>>(),
            ["Zed Zimmer"],
            "Zed is in Contacts and not in Postio, so he would come in"
        );
        assert_eq!(plan.left_alone, 0);
        let (add, _, _, delete) = plan.counts();
        assert!(
            add >= 1,
            "the saved people the other side lacks would be added: {}",
            plan.summary()
        );
        assert_eq!(delete, 0);
        assert!(
            plan.creates.iter().all(|c| c.label != "Caspian Holt"),
            "someone not saved never syncs"
        );
        assert!(
            plan.conflicts.iter().any(|c| c.field == "title"),
            "both sides name a different title and neither is overwritten: {plan:?}"
        );
        assert!(
            plan.updates.iter().any(|c| c.field == "organization"),
            "the organisation only Postio has would go across: {plan:?}"
        );
    }

    #[tokio::test]
    async fn a_read_only_plan_asks_nothing_of_their_side() {
        use postio_contact_sync::{ExternalRecord, Fields, Mode, Scope};
        let database = test_support::memory().await;
        let mut form = postio_model::ContactForm::blank();
        form.given = "Grace".into();
        form.addresses = vec![postio_model::FormAddress {
            address: "grace@example.org".into(),
            ..postio_model::FormAddress::blank()
        }];
        {
            let connection = database.connect().await.unwrap();
            ContactRepository::new(&connection)
                .save_form(None, &form)
                .await
                .unwrap();
        }
        let externals: Vec<ExternalRecord> = vec![ExternalRecord {
            id: "x1".into(),
            label: "Zed".into(),
            fields: Fields {
                given: "Zed".into(),
                family: String::new(),
                emails: ["zed@example.org".to_owned()].into_iter().collect(),
                phones: Vec::new(),
                organization: String::new(),
                title: String::new(),
            },
        }];
        let two_way = contacts_sync_plan(&database, &externals, Scope::People, Mode::TwoWay)
            .await
            .unwrap();
        assert_eq!(
            two_way.counts().0,
            1,
            "Grace would be added: {}",
            two_way.summary()
        );
        let read_only = contacts_sync_plan(&database, &externals, Scope::People, Mode::ReadOnly)
            .await
            .unwrap();
        assert_eq!(
            read_only.counts().0,
            0,
            "read only adds nothing to their side: {}",
            read_only.summary()
        );
    }

    fn book_record(
        id: &str,
        given: &str,
        family: &str,
        address: &str,
        phone: &str,
        organization: &str,
    ) -> postio_contact_sync::ExternalRecord {
        postio_contact_sync::ExternalRecord {
            id: id.to_owned(),
            label: format!("{given} {family}").trim().to_owned(),
            fields: postio_contact_sync::Fields {
                given: given.to_owned(),
                family: family.to_owned(),
                emails: [address.to_owned()].into_iter().collect(),
                phones: if phone.is_empty() {
                    Vec::new()
                } else {
                    vec![phone.to_owned()]
                },
                organization: organization.to_owned(),
                title: String::new(),
            },
        }
    }

    async fn save_person(database: &Store, given: &str, address: &str) {
        let mut form = postio_model::ContactForm::blank();
        form.given = given.into();
        form.addresses = vec![postio_model::FormAddress {
            address: address.into(),
            ..postio_model::FormAddress::blank()
        }];
        let connection = database.connect().await.unwrap();
        ContactRepository::new(&connection)
            .save_form(None, &form)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn bringing_in_makes_saved_contacts_of_the_records_only_contacts_has() {
        use postio_contact_sync::{Mode, Scope};
        let database = test_support::memory().await;
        save_person(&database, "Grace", "grace@example.org").await;
        let externals = vec![
            book_record("x1", "Grace", "", "grace@example.org", "", "Northwind"),
            book_record(
                "x2",
                "Ada",
                "Moreno",
                "ada@example.org",
                "+1 555 010 0199",
                "Atlas",
            ),
        ];
        let plan = contacts_sync_plan(&database, &externals, Scope::People, Mode::ReadOnly)
            .await
            .unwrap();
        assert_eq!(plan.bring_in_counts(), (1, 1));
        let done = contacts_sync_bring_in(
            &database,
            &externals,
            Scope::People,
            Mode::ReadOnly,
            plan.fingerprint(),
        )
        .await
        .expect("brought in");
        assert_eq!((done.people, done.fields, done.skipped), (1, 1, 0));

        let reader = database.read().await.unwrap();
        let saved = ContactRepository::new(&reader)
            .saved_for_sync()
            .await
            .unwrap();
        let ada = saved
            .iter()
            .find(|(p, _)| p.shown_as() == "Ada Moreno")
            .expect("Ada is a saved contact now");
        assert_eq!(ada.0.organization.as_deref(), Some("Atlas"));
        assert_eq!(ada.1, ["+1 555 010 0199"]);
        assert!(
            ada.0
                .addresses
                .iter()
                .any(|a| a.address.address == "ada@example.org"),
            "{:?}",
            ada.0.addresses
        );
        let grace = saved.iter().find(|(p, _)| p.shown_as() == "Grace").unwrap();
        assert_eq!(grace.0.organization.as_deref(), Some("Northwind"));

        let links = ContactRepository::new(&reader).sync_links().await.unwrap();
        assert_eq!(links.len(), 2, "{links:?}");
        let again = contacts_sync_plan(&database, &externals, Scope::People, Mode::ReadOnly)
            .await
            .unwrap();
        assert_eq!(again.bring_in_counts(), (0, 0), "{again:?}");
        assert!(
            again.conflicts.is_empty() && again.ambiguous.is_empty(),
            "{again:?}"
        );
    }

    #[tokio::test]
    async fn a_plan_that_changed_since_the_preview_is_refused_and_writes_nothing() {
        use postio_contact_sync::{Mode, Scope};
        let database = test_support::memory().await;
        let before = vec![book_record(
            "x2",
            "Ada",
            "Moreno",
            "ada@example.org",
            "",
            "",
        )];
        let plan = contacts_sync_plan(&database, &before, Scope::People, Mode::ReadOnly)
            .await
            .unwrap();
        let after = vec![
            book_record("x2", "Ada", "Moreno", "ada@example.org", "", ""),
            book_record("x3", "Ben", "Adeyemi", "ben@example.org", "", ""),
        ];
        let state = fingerprint(&database).await;
        let refused = contacts_sync_bring_in(
            &database,
            &after,
            Scope::People,
            Mode::ReadOnly,
            plan.fingerprint(),
        )
        .await;
        assert_eq!(
            refused.unwrap_err(),
            "Contacts changed since the preview. Preview again."
        );
        assert_eq!(fingerprint(&database).await, state);
    }

    #[tokio::test]
    async fn the_order_their_book_lists_records_in_does_not_change_the_plan() {
        use postio_contact_sync::{Mode, Scope};
        let database = test_support::memory().await;
        let a = book_record("x1", "Ada", "Moreno", "ada@example.org", "", "");
        let b = book_record("x2", "Ben", "Adeyemi", "ben@example.org", "", "");
        let one = contacts_sync_plan(
            &database,
            &[a.clone(), b.clone()],
            Scope::People,
            Mode::ReadOnly,
        )
        .await
        .unwrap();
        let other = contacts_sync_plan(&database, &[b, a], Scope::People, Mode::ReadOnly)
            .await
            .unwrap();
        assert_eq!(one.fingerprint(), other.fingerprint());
    }

    #[tokio::test]
    async fn someone_postio_only_knows_from_mail_is_saved_by_the_record_that_names_them() {
        use postio_contact_sync::{Mode, Scope};
        let database = test_support::memory().await;
        {
            let connection = database.connect().await.unwrap();
            let repository = ContactRepository::new(&connection);
            let address = postio_model::EmailAddress::new(Some("ada m"), "ada@example.org");
            repository.create(Some("ada m"), &[address]).await.unwrap();
        }
        let externals = vec![book_record(
            "x2",
            "Ada",
            "Moreno",
            "ada@example.org",
            "",
            "",
        )];
        let plan = contacts_sync_plan(&database, &externals, Scope::People, Mode::ReadOnly)
            .await
            .unwrap();
        assert_eq!(plan.bring_in_counts().0, 1, "{plan:?}");
        let done = contacts_sync_bring_in(
            &database,
            &externals,
            Scope::People,
            Mode::ReadOnly,
            plan.fingerprint(),
        )
        .await
        .unwrap();
        assert_eq!((done.people, done.skipped), (1, 0));
        let reader = database.read().await.unwrap();
        let saved = ContactRepository::new(&reader)
            .saved_for_sync()
            .await
            .unwrap();
        assert_eq!(saved.len(), 1, "the one person, not a second: {saved:?}");
        assert_eq!(saved[0].0.shown_as(), "Ada Moreno");
    }

    async fn fingerprint(database: &Store) -> (i64, i64, i64) {
        let reader = database.read().await.expect("a reader");
        let one = |sql: &'static str| {
            let reader = &reader;
            async move {
                postio_storage::sql::scalar(reader, sql, ())
                    .await
                    .expect("a number")
            }
        };
        (
            one("SELECT count(*) * 1000003 + coalesce(sum(updated_at), 0) FROM contacts").await,
            one("SELECT count(*) FROM addresses WHERE contact_id IS NOT NULL").await,
            one("SELECT count(*) FROM contact_details").await,
        )
    }

    #[tokio::test]
    async fn the_demos_import_file_updates_one_offers_one_and_adds_one() {
        let (database, _) = postio_demo::demo().await;
        let summary = import_vcards(&database, postio_demo::IMPORT_VCF.as_bytes())
            .await
            .expect("the demo's file imports");
        assert_eq!(
            (
                summary.people_created,
                summary.people_updated,
                summary.look_alikes
            ),
            (2, 1, 1),
            "{summary:?}"
        );
    }

    async fn assert_rows_and_cards_agree(database: &Store) {
        let page = contacts_page(database, postio_model::ContactTab::All, None, 0, 500)
            .await
            .expect("a page");
        assert!(!page.rows.is_empty());
        for row in &page.rows {
            let card = contact_card(database, row.id, jiff::Timestamp::now())
                .await
                .expect("a card")
                .expect("a person");
            assert_eq!(
                card.stats.messages, row.messages,
                "{}: the card says {} messages and the list {}",
                row.name, card.stats.messages, row.messages
            );
            let this_month = postio_model::month_key(jiff::Timestamp::now());
            if let Some(last) = card.stats.last
                && postio_model::month_key(last) > this_month - 12
                && postio_model::month_key(last) <= this_month
                && card.stats.messages > 0
            {
                assert!(
                    card.stats.months.iter().map(|(_, n)| *n).sum::<u32>() > 0,
                    "{}: {} messages, the last on {last}, and a flat strip",
                    row.name,
                    card.stats.messages
                );
            }
        }
    }

    #[tokio::test]
    async fn every_card_in_the_demo_reads_the_numbers_its_row_does() {
        let (database, _) = postio_demo::demo().await;
        assert_rows_and_cards_agree(&database).await;
    }

    #[tokio::test]
    async fn a_merge_and_an_import_leave_the_card_and_the_row_agreeing() {
        let database = test_support::memory().await;
        old_mail(&database, "ada@example.org", 1).await;
        {
            let connection = database.connect().await.unwrap();
            let contacts = ContactRepository::new(&connection);
            let account = test_support::account_with_inbox(&connection).await;
            let _ = account;
            contacts.catch_up_batch(None, 100).await.unwrap();
        }
        let card = |uid: &str, address: &str| {
            format!(
                "BEGIN:VCARD\r\nVERSION:4.0\r\nUID:{uid}\r\nFN:Ada Old\r\nEMAIL:{address}\r\nEND:VCARD\r\n"
            )
        };
        import_vcards(&database, card("urn:uuid:a", "ada@example.org").as_bytes())
            .await
            .unwrap();
        import_vcards(
            &database,
            card("urn:uuid:b", "other@example.net").as_bytes(),
        )
        .await
        .unwrap();
        assert_rows_and_cards_agree(&database).await;
        let groups = contact_review(&database, &[]).await;
        if let Some(group) = groups.first() {
            let connection = database.connect().await.unwrap();
            let ids: Vec<_> = group.people.iter().map(|p| p.id).collect();
            ContactRepository::new(&connection)
                .join(ids[0], &ids[1..], "Ada Old", None)
                .await
                .unwrap();
        }
        assert_rows_and_cards_agree(&database).await;
    }

    #[tokio::test]
    async fn the_demo_has_three_records_of_one_person_for_screen_07() {
        let (database, _) = postio_demo::demo().await;
        let groups = contact_review(&database, &[]).await;
        let ada = groups.first().expect("the demo has a review queue");
        assert!(
            ada.people.iter().any(|p| p.display_name() == "Ada Moreno"),
            "three records outrank two: {ada:?}"
        );
        assert_eq!(ada.people.len(), 3);
        assert!(
            ada.people[0].is_saved(),
            "the saved record comes first, to be kept"
        );
        assert_eq!(
            ada.evidence,
            [
                "The same signature on all three: \u{201c}Ada Moreno \u{b7} Finance lead, Northwind Partners\u{201d}",
                "a.moreno@example.net stopped when ada.moreno@northwind.example began, in the same 2 threads",
                "ada.m@example.org forwards from ada.moreno@northwind.example (Resent-From header)"
            ]
        );
    }

    #[tokio::test]
    async fn the_list_pages_by_tab_and_says_what_each_page_follows() {
        let database = test_support::memory().await;
        {
            let connection = database.connect().await.unwrap();
            let contacts = ContactRepository::new(&connection);
            for n in 0..5 {
                let address =
                    postio_model::EmailAddress::new(None::<String>, format!("p{n}@example.org"));
                contacts
                    .create(Some(&format!("Person {n}")), &[address])
                    .await
                    .unwrap();
            }
        }
        let tab = postio_model::ContactTab::All;
        let first = contacts_page(&database, tab, None, 0, 2).await.unwrap();
        assert_eq!(first.rows.len(), 2);
        assert_eq!(first.before, None, "the first row starts the list");
        let last = first.rows.last().unwrap();
        let next = contacts_page(&database, tab, Some((last.sort_key.clone(), last.id)), 0, 2)
            .await
            .unwrap();
        assert_eq!(next.before.as_deref(), Some(last.sort_key.as_str()));
        let jumped = contacts_page(&database, tab, None, 3, 2).await.unwrap();
        assert_eq!(jumped.rows.len(), 2);
        assert_eq!(
            jumped.before.as_deref(),
            Some(next.rows.first().unwrap().sort_key.as_str()),
            "a jump finds the row before it"
        );
        let found = contacts_filtered(&database, tab, "p3", 10).await.unwrap();
        assert_eq!(found.len(), 1);
        let overview = contacts_overview(&database).await.unwrap();
        assert_eq!(overview.total, 5);
    }

    #[tokio::test]
    async fn a_card_reads_as_of_the_twelve_months_ending_now() {
        let database = test_support::memory().await;
        old_mail(&database, "friend@example.org", 1).await;
        let person = contact_for_address(&database, "friend@example.org")
            .await
            .unwrap();
        let now = jiff::civil::datetime(2026, 3, 9, 12, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp();
        let card = contact_card(&database, person.id, now)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(card.stats.messages, 1);
        assert_eq!(card.stats.months.len(), 1);
        assert!(
            contact_card(&database, postio_model::ContactId::new(99), now)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn the_catch_up_reports_progress_in_batches_and_logs_counts_only() {
        let log = Captured::default();
        let _logging = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .with_max_level(tracing::Level::DEBUG)
                .with_ansi(false)
                .with_writer({
                    let log = log.clone();
                    move || log.clone()
                })
                .finish(),
        );
        let database = test_support::memory().await;
        for (n, from) in ["a@example.org", "b@example.org", "c@example.org"]
            .iter()
            .enumerate()
        {
            old_mail(&database, from, n as i64).await;
        }
        let mut seen = Vec::new();
        let made = catch_up(&database, 2, |progress| seen.push(progress))
            .await
            .expect("the catch-up runs");
        assert_eq!(made, 3);
        assert_eq!(
            seen,
            [
                CatchUpProgress { made: 2, total: 3 },
                CatchUpProgress { made: 3, total: 3 },
            ]
        );
        assert_eq!(
            catch_up(&database, 2, |_| {}).await.expect("again"),
            0,
            "a second start finds nothing to do"
        );
        let logged = String::from_utf8_lossy(&log.0.lock().expect("log")).into_owned();
        assert!(logged.contains("built contacts"), "{logged}");
        assert!(
            !logged.contains("example.org") && !logged.contains("Old Friend"),
            "{logged}"
        );
    }

    #[tokio::test]
    async fn the_kind_pass_sorts_senders_leaves_a_users_choice_and_runs_once_per_detector() {
        let database = test_support::memory().await;
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        for day in 0..6 {
            let mut message = postio_model::Message::new(
                account.id,
                inbox,
                jiff::civil::datetime(2026, 3, 1, 12, 0, 0, 0)
                    .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                    .unwrap()
                    .timestamp()
                    + jiff::SignedDuration::from_hours(24 * day),
            );
            message.from = vec![postio_model::EmailAddress::new(
                Some("Ledger Weekly"),
                "news@ledger.example",
            )];
            message.to = vec![account.address.clone()];
            message.promoted = Some(postio_model::promoted::PromotedHeaders {
                unsubscribe_offered: true,
                automation: postio_model::promoted::PRECEDENCE_BULK,
            });
            postio_storage::repository::MessageRepository::new(&connection)
                .create(&mut message)
                .await
                .expect("store");
        }
        old_mail(&database, "ada@example.org", 9).await;
        catch_up(&database, 10, |_| {})
            .await
            .expect("people are made");
        let contacts = ContactRepository::new(&connection);
        let kind = |address: &'static str| {
            let contacts = ContactRepository::new(&connection);
            async move {
                contacts
                    .by_address(address)
                    .await
                    .expect("read")
                    .expect("a person")
                    .kind
            }
        };
        let choosing = contacts
            .by_address("ada@example.org")
            .await
            .unwrap()
            .unwrap()
            .id;
        postio_storage::sql::execute(
            &connection,
            "UPDATE contacts SET kind = 'company', kind_source = 'user' WHERE id = ?1",
            postio_storage::sql::bind![choosing.get()],
        )
        .await
        .expect("the user chose");

        assert_eq!(detect_kinds(&database, 1).await.expect("the pass"), 1);
        assert_eq!(
            kind("news@ledger.example").await,
            postio_model::ContactKind::Newsletter
        );
        assert_eq!(
            kind("ada@example.org").await,
            postio_model::ContactKind::Company
        );
        assert_eq!(
            detect_kinds(&database, 1).await.expect("again"),
            0,
            "decided once per detector"
        );
    }

    #[tokio::test]
    async fn a_treatment_is_the_persons_and_forgetting_one_nobody_chose_makes_nobody() {
        let database = test_support::memory().await;
        old_mail(&database, "friend@example.org", 1).await;
        assert_eq!(treatments(&database).await.unwrap(), []);

        set_treatment(&database, "Friend@Example.org", Some("paper"))
            .await
            .unwrap();
        set_treatment(&database, "stranger@example.org", Some("app"))
            .await
            .unwrap();
        assert_eq!(
            treatments(&database).await.unwrap(),
            [
                ("friend@example.org".to_owned(), "paper".to_owned()),
                ("stranger@example.org".to_owned(), "app".to_owned())
            ]
        );
        set_treatment(&database, "friend@example.org", None)
            .await
            .unwrap();
        set_treatment(&database, "nobody@example.org", None)
            .await
            .unwrap();
        assert_eq!(treatments(&database).await.unwrap().len(), 1);
        assert!(
            set_treatment(&database, "friend@example.org", Some("sepia"))
                .await
                .is_err()
        );
        let connection = database.connect().await.unwrap();
        assert!(
            ContactRepository::new(&connection)
                .by_address("nobody@example.org")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn contact_merge_of_scores_many_contacts_without_quadratic_queries() {
        let database = test_support::memory().await;
        let mut ids = Vec::new();
        {
            let connection = database.connect().await.expect("connection");
            let contacts = ContactRepository::new(&connection);
            for i in 0..12 {
                let id = contacts
                    .create(
                        Some(&format!("Person {i}")),
                        &[postio_model::EmailAddress::new(
                            None::<String>,
                            format!("p{i}@example.org"),
                        )],
                    )
                    .await
                    .expect("create");
                ids.push(id);
            }
            for suffix in ["a", "b"] {
                let id = contacts
                    .create(
                        Some("Ada Moreno"),
                        &[postio_model::EmailAddress::new(
                            None::<String>,
                            format!("ada-{suffix}@example.org"),
                        )],
                    )
                    .await
                    .expect("create");
                ids.push(id);
            }
        }

        let mut merged = None;
        let counts = postio_storage::test_support::counting::counted_async(async || {
            merged = contact_merge_of(&database, &ids).await;
        })
        .await;
        let merged = merged.expect("merge group");
        assert_eq!(merged.people.len(), ids.len());
        assert!(
            merged
                .evidence
                .iter()
                .any(|line| line.contains("Ada Moreno")),
            "expected shared name evidence, got {:?}",
            merged.evidence
        );
        // 14 contacts have 91 pairs; with batched evidence & inverted-index candidate lookup,
        // statement count stays linear in contacts (not O(N^2) per-pair queries).
        assert!(
            counts.statements < 90,
            "contact_merge_of ran {} statements for {} contacts",
            counts.statements,
            ids.len()
        );
    }
}
