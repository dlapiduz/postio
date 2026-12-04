//! What the one box can be asked and the character that asks each, as a table so the hint,
//! cheat sheet and docs read one source (ADR 0019). The blended bar mode (`blend`) is in no row.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FinderMode {
    /// `None` for search: it is what the box already is.
    pub prefix: Option<char>,
    pub marker: &'static str,
    pub purpose: &'static str,
}

/// Search first: it is what the box does with no prefix.
pub const MODES: &[FinderMode] = &[
    FinderMode {
        prefix: None,
        marker: "/",
        purpose: "Search all mail",
    },
    FinderMode {
        prefix: Some('>'),
        marker: ">",
        purpose: "Run a command",
    },
    FinderMode {
        prefix: Some('#'),
        marker: "#",
        purpose: "Go to a folder",
    },
    FinderMode {
        prefix: Some('@'),
        marker: "@",
        purpose: "Find a correspondent",
    },
    FinderMode {
        prefix: Some('+'),
        marker: "+",
        purpose: "Add a label",
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelHit {
    pub id: postio_model::ids::LabelId,
    pub name: String,
    pub positions: Vec<usize>,
    pub score: i32,
}

pub fn labels(labels: &[postio_model::Label], query: &str) -> Vec<LabelHit> {
    let query = query.trim();
    let mut found: Vec<LabelHit> = labels
        .iter()
        .filter_map(|label| {
            let matched = crate::palette::score(query, &label.name)?;
            Some(LabelHit {
                id: label.id,
                name: label.name.clone(),
                positions: matched.positions,
                score: matched.score,
            })
        })
        .collect();
    // Stable, so an empty query keeps the repository's order (by name).
    found.sort_by_key(|hit| std::cmp::Reverse(hit.score));
    found.truncate(crate::palette::MAX_ROWS);
    found
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactHit {
    pub name: String,
    pub address: String,
    pub addresses: Vec<String>,
    pub times_seen: u32,
    pub positions: Vec<usize>,
    pub score: i32,
}

/// Scored over the name, then the address when the name did not match. Ties break on how
/// often the correspondent was seen, so an empty query offers people you write to; not
/// `ContactRepository::search`'s recency order (#424).
pub fn contacts(contacts: &[postio_model::Contact], query: &str) -> Vec<ContactHit> {
    let query = query.trim();
    let mut found: Vec<ContactHit> = contacts
        .iter()
        .filter_map(|contact| {
            let name = contact_name(contact);
            let addresses: Vec<String> = contact
                .addresses
                .iter()
                .map(|owned| owned.address.address.clone())
                .collect();
            // Name first so the highlight lands on what the row shows; the best-scoring address
            // stands for the person.
            let matched = match crate::palette::score(query, &name) {
                Some(matched) => matched,
                None => addresses
                    .iter()
                    .filter_map(|address| crate::palette::score(query, address))
                    .max_by_key(|matched| matched.score)
                    .map(|matched| crate::palette::Match {
                        score: matched.score,
                        positions: Vec::new(),
                    })?,
            };
            Some(ContactHit {
                name,
                address: addresses.first().cloned().unwrap_or_default(),
                addresses,
                times_seen: contact.times_seen,
                positions: matched.positions,
                score: matched.score,
            })
        })
        .collect();
    found.sort_by_key(|hit| {
        (
            std::cmp::Reverse(hit.score),
            std::cmp::Reverse(hit.times_seen),
        )
    });
    found.truncate(crate::palette::MAX_ROWS);
    found
}

fn contact_name(contact: &postio_model::Contact) -> String {
    contact.display_name().to_owned()
}

/// A `with:` clause over every address the person owns, spelled by
/// `crate::contacts::show_mail_query`.
/// The query, not a run search, so the user can keep building on it.
pub fn contact_query(hit: &ContactHit) -> String {
    crate::contacts::show_mail_query(&hit.addresses)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlaceKind {
    Mailbox,
    Folder,
    Label,
    SavedSearch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destination {
    Mailbox(postio_model::ids::MailboxId),
    Label(postio_model::ids::LabelId),
    Search(String),
    /// A view over the Drafts folder, not a folder of its own.
    Outbox(postio_model::ids::AccountId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub kind: PlaceKind,
    pub name: String,
    pub count: Option<u32>,
    pub go: Option<postio_core::ActionId>,
    pub destination: Destination,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceHit<'a> {
    pub place: &'a Place,
    pub binding: Option<String>,
    pub positions: Vec<usize>,
    pub score: i32,
}

pub const COMMANDS_ONLY: char = '>';

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Blend<'a> {
    pub commands: Vec<crate::palette::Entry>,
    pub places: Vec<PlaceHit<'a>>,
    /// The "Search mail for …" row; `None` when nothing was typed or `>` asked for commands only.
    pub search: Option<String>,
}

impl Blend<'_> {
    /// Whether the search row leads: a scattered-letter match on a command's title must not
    /// put it under the cursor, where Return would run it ("tide" must search).
    pub fn search_first(&self) -> bool {
        let Some(query) = &self.search else {
            return false;
        };
        !self
            .commands
            .iter()
            .any(|entry| is_named_by(query, entry.title))
            && !self
                .places
                .iter()
                .any(|hit| is_named_by(query, &hit.place.name))
    }
}

/// Every word of the query begins a word of the title. The palette's matcher also ranks
/// scattered letters, which is wrong for choosing what Return runs.
pub fn is_named_by(query: &str, title: &str) -> bool {
    let query = query.to_lowercase();
    let title = title.to_lowercase();
    let words: Vec<&str> = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let mut asked = query.split_whitespace().peekable();
    asked.peek().is_some() && asked.all(|ask| words.iter().any(|word| word.starts_with(ask)))
}

/// Whatever it runs acts on what the bar opened over, not what the list shows by then: see `Held`.
pub fn blend<'a>(
    text: &str,
    places: &'a [Place],
    keymap: &postio_core::Keymap,
    context: postio_core::Context,
    state: postio_core::Availability,
) -> Blend<'a> {
    if let Some(commands) = text.strip_prefix(COMMANDS_ONLY) {
        return Blend {
            commands: crate::palette::entries(keymap, context, state, commands),
            ..Blend::default()
        };
    }
    let query = text.trim();
    if query.is_empty() {
        return Blend::default();
    }
    Blend {
        commands: crate::palette::entries(keymap, context, state, query),
        places: place_hits(places, query, keymap),
        search: Some(query.to_owned()),
    }
}

fn place_hits<'a>(
    places: &'a [Place],
    query: &str,
    keymap: &postio_core::Keymap,
) -> Vec<PlaceHit<'a>> {
    let mut found: Vec<PlaceHit<'a>> = places
        .iter()
        .filter_map(|place| {
            let matched = crate::palette::score(query, &place.name)?;
            Some(PlaceHit {
                place,
                binding: place
                    .go
                    .and_then(|go| keymap.binding(go))
                    .map(str::to_owned),
                positions: matched.positions,
                score: matched.score,
            })
        })
        .collect();
    found.sort_by_key(|hit| (std::cmp::Reverse(hit.score), hit.place.kind));
    found.truncate(crate::palette::MAX_ROWS);
    found
}

/// What the bar opened over, kept while it is open: typing in the bar must not change what
/// "Archive" archives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Held {
    pub scope: Option<postio_core::state::ViewScope>,
    pub selection: postio_core::Selection,
    pub cursor: Option<postio_model::ids::MessageId>,
}

impl Held {
    pub fn aim<'a>(
        &'a self,
        rows: &'a dyn postio_core::aim::RowFacts,
    ) -> postio_core::aim::Aim<'a> {
        postio_core::aim::Aim {
            scope: self.scope.clone(),
            selection: &self.selection,
            cursor: self.cursor,
            rows,
        }
    }

    pub fn aimed(
        &self,
        command: postio_core::Command,
        rows: &dyn postio_core::aim::RowFacts,
    ) -> postio_core::Command {
        postio_core::aim::refine(command, &self.aim(rows))
    }
}
