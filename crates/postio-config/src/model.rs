//! A model endpoint on this computer and nothing else: `ModelEndpoint::parse` is the one reading of
//! the address and refuses anything else with a sentence, so a client cannot be pointed at another
//! host. Nothing is looked up: `localhost` is read as the loopback addresses, since a resolver
//! could answer with another machine.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Extras;

/// Absent means off: with no section there is nothing to connect to and Postio looks for no
/// runtime. A section that cannot be used (no endpoint, no model, or an endpoint on another
/// computer) is reported by validation and used by no feature, and the file still loads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FocusModel {
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub model: String,
    #[serde(default = "crate::yes")]
    pub needs_action: bool,
    #[serde(default = "crate::yes")]
    pub digest_summary: bool,
    #[serde(default = "crate::yes")]
    pub like_this: bool,
    #[serde(default = "crate::yes")]
    pub today_why: bool,
    #[serde(default)]
    pub today_order: bool,
    #[serde(default)]
    pub orders: bool,
    #[serde(default = "crate::yes")]
    pub image_description: bool,
    #[serde(default)]
    pub vision: bool,
    #[serde(default = "crate::yes")]
    pub thread_summary: bool,
    #[serde(default = "crate::yes")]
    pub query_suggestion: bool,
    #[serde(default = "crate::yes")]
    pub ask_mail: bool,
    #[serde(default = "crate::yes")]
    pub catch_up: bool,
    #[serde(default = "crate::yes")]
    pub commands_from_words: bool,
    /// Keyed by the account's address, as `[mcp.accounts]` is.
    #[serde(default)]
    pub accounts: std::collections::BTreeMap<String, AccountSwitches>,
    #[serde(default = "crate::yes")]
    pub attachment_summary: bool,
    #[serde(default = "crate::yes")]
    pub reply_suggestion: bool,
    #[serde(default = "crate::yes")]
    pub rewrite: bool,
    #[serde(default = "crate::yes")]
    pub short_replies: bool,
    #[serde(default)]
    pub semantic_search: bool,
    #[serde(default)]
    pub embedding_model: String,
    #[serde(default)]
    pub text_recognition: bool,
    #[serde(default = "crate::yes")]
    pub rules_from_words: bool,
    #[serde(default = "crate::yes")]
    pub event_from_prose: bool,
    #[serde(default = "crate::yes")]
    pub contact_from_signature: bool,
    #[serde(default)]
    pub follow_ups: bool,
    #[serde(default)]
    pub scam_warnings: bool,
    #[serde(default)]
    pub gist: bool,
    #[serde(default)]
    pub transcription: bool,
    #[serde(default)]
    pub filing: bool,
    #[serde(default = "crate::yes")]
    pub compose_subject: bool,
    #[serde(default = "crate::yes")]
    pub compose_checks: bool,
    #[serde(flatten)]
    pub extras: Extras,
}

/// An account can only turn a feature off: its mail is never sent where the section is on and its
/// own switch is off.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AccountSwitches {
    pub needs_action: Option<bool>,
    pub digest_summary: Option<bool>,
    pub like_this: Option<bool>,
    pub thread_summary: Option<bool>,
    pub filing: Option<bool>,
    #[serde(flatten)]
    pub extras: Extras,
}

impl AccountSwitches {
    fn allows(&self, feature: ModelFeature) -> bool {
        match feature {
            ModelFeature::NeedsAction => self.needs_action,
            ModelFeature::DigestSummary => self.digest_summary,
            ModelFeature::LikeThis => self.like_this,
            ModelFeature::ThreadSummary => self.thread_summary,
            ModelFeature::Filing => self.filing,
            ModelFeature::QuerySuggestion
            | ModelFeature::AskMail
            | ModelFeature::CatchUp
            | ModelFeature::TodayWhy
            | ModelFeature::TodayOrder
            | ModelFeature::Orders
            | ModelFeature::ReplySuggestion
            | ModelFeature::Rewrite
            | ModelFeature::ShortReplies
            | ModelFeature::CommandsFromWords
            | ModelFeature::AttachmentSummary
            | ModelFeature::ImageDescription
            | ModelFeature::RulesFromWords
            | ModelFeature::EventFromProse
            | ModelFeature::ContactFromSignature
            | ModelFeature::FollowUps
            | ModelFeature::ScamWarnings
            | ModelFeature::Gist
            | ModelFeature::ComposeSubject
            | ModelFeature::ComposeChecks => None,
        }
        .unwrap_or(true)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModelFeature {
    NeedsAction,
    DigestSummary,
    LikeThis,
    TodayWhy,
    TodayOrder,
    Orders,
    ImageDescription,
    RulesFromWords,
    EventFromProse,
    ContactFromSignature,
    AttachmentSummary,
    Filing,
    ThreadSummary,
    QuerySuggestion,
    AskMail,
    CatchUp,
    CommandsFromWords,
    FollowUps,
    ScamWarnings,
    Gist,
    ReplySuggestion,
    Rewrite,
    ShortReplies,
    ComposeSubject,
    ComposeChecks,
}

impl ModelFeature {
    /// Its name in `[focus.model]`.
    pub fn key(self) -> &'static str {
        match self {
            ModelFeature::NeedsAction => "needs_action",
            ModelFeature::DigestSummary => "digest_summary",
            ModelFeature::LikeThis => "like_this",
            ModelFeature::RulesFromWords => "rules_from_words",
            ModelFeature::EventFromProse => "event_from_prose",
            ModelFeature::ContactFromSignature => "contact_from_signature",
            ModelFeature::AttachmentSummary => "attachment_summary",
            ModelFeature::Filing => "filing",
            ModelFeature::ThreadSummary => "thread_summary",
            ModelFeature::QuerySuggestion => "query_suggestion",
            ModelFeature::AskMail => "ask_mail",
            ModelFeature::CatchUp => "catch_up",
            ModelFeature::FollowUps => "follow_ups",
            ModelFeature::ScamWarnings => "scam_warnings",
            ModelFeature::Gist => "gist",
            ModelFeature::TodayWhy => "today_why",
            ModelFeature::TodayOrder => "today_order",
            ModelFeature::Orders => "orders",
            ModelFeature::ImageDescription => "image_description",
            ModelFeature::CommandsFromWords => "commands_from_words",
            ModelFeature::ReplySuggestion => "reply_suggestion",
            ModelFeature::Rewrite => "rewrite",
            ModelFeature::ShortReplies => "short_replies",
            ModelFeature::ComposeSubject => "compose_subject",
            ModelFeature::ComposeChecks => "compose_checks",
        }
    }

    pub const ALL: [ModelFeature; 20] = [
        ModelFeature::NeedsAction,
        ModelFeature::DigestSummary,
        ModelFeature::LikeThis,
        ModelFeature::ImageDescription,
        ModelFeature::RulesFromWords,
        ModelFeature::EventFromProse,
        ModelFeature::ContactFromSignature,
        ModelFeature::TodayWhy,
        ModelFeature::AttachmentSummary,
        ModelFeature::Filing,
        ModelFeature::ComposeSubject,
        ModelFeature::ComposeChecks,
        ModelFeature::ThreadSummary,
        ModelFeature::QuerySuggestion,
        ModelFeature::AskMail,
        ModelFeature::CatchUp,
        ModelFeature::ReplySuggestion,
        ModelFeature::Rewrite,
        ModelFeature::ShortReplies,
        ModelFeature::CommandsFromWords,
    ];

    /// Background features over mail nobody pointed at: off until the person switches them on.
    pub const WATCHING: [ModelFeature; 3] = [
        ModelFeature::FollowUps,
        ModelFeature::ScamWarnings,
        ModelFeature::Gist,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelProblem {
    NoEndpoint,
    NoModel,
    Refused(EndpointRefused),
}

impl FocusModel {
    pub fn switched_on(&self, feature: ModelFeature) -> bool {
        match feature {
            ModelFeature::NeedsAction => self.needs_action,
            ModelFeature::DigestSummary => self.digest_summary,
            ModelFeature::LikeThis => self.like_this,
            ModelFeature::TodayWhy => self.today_why,
            ModelFeature::TodayOrder => self.today_order,
            ModelFeature::Orders => self.orders,
            ModelFeature::ImageDescription => self.image_description,
            ModelFeature::RulesFromWords => self.rules_from_words,
            ModelFeature::EventFromProse => self.event_from_prose,
            ModelFeature::ContactFromSignature => self.contact_from_signature,
            ModelFeature::FollowUps => self.follow_ups,
            ModelFeature::ScamWarnings => self.scam_warnings,
            ModelFeature::Gist => self.gist,
            ModelFeature::AttachmentSummary => self.attachment_summary,
            ModelFeature::Filing => self.filing,
            ModelFeature::ComposeSubject => self.compose_subject,
            ModelFeature::ComposeChecks => self.compose_checks,
            ModelFeature::ThreadSummary => self.thread_summary,
            ModelFeature::QuerySuggestion => self.query_suggestion,
            ModelFeature::AskMail => self.ask_mail,
            ModelFeature::CatchUp => self.catch_up,
            ModelFeature::ReplySuggestion => self.reply_suggestion,
            ModelFeature::Rewrite => self.rewrite,
            ModelFeature::ShortReplies => self.short_replies,
            ModelFeature::CommandsFromWords => self.commands_from_words,
        }
    }

    pub fn switched_on_for(&self, feature: ModelFeature, account: &str) -> bool {
        self.switched_on(feature)
            && self
                .accounts
                .iter()
                .filter(|(address, _)| address.trim().eq_ignore_ascii_case(account))
                .all(|(_, switches)| switches.allows(feature))
    }

    /// A background feature, so it stays off until switched on (D1). The Mac's own embedder is the
    /// app's, so `system` names none here.
    pub fn embedding(&self) -> Option<(ModelEndpoint, &str)> {
        if !self.semantic_search {
            return None;
        }
        let model = self.embedding_model.trim();
        match self.usable().ok()? {
            ModelSource::Runtime { endpoint, .. } if !model.is_empty() => Some((endpoint, model)),
            _ => None,
        }
    }

    pub fn embedding_source(&self) -> Option<ModelSource<'_>> {
        if !self.semantic_search {
            return None;
        }
        match self.usable().ok()? {
            ModelSource::System => Some(ModelSource::System),
            runtime => self.embedding().map(|_| runtime),
        }
    }

    pub fn usable(&self) -> Result<ModelSource<'_>, ModelProblem> {
        let named = self.endpoint.trim();
        if named.is_empty() {
            return Err(ModelProblem::NoEndpoint);
        }
        if named == SYSTEM {
            return Ok(ModelSource::System);
        }
        let endpoint = ModelEndpoint::parse(named).map_err(ModelProblem::Refused)?;
        let model = self.model.trim();
        if model.is_empty() {
            return Err(ModelProblem::NoModel);
        }
        Ok(ModelSource::Runtime { endpoint, model })
    }
}

pub const SYSTEM: &str = "system";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelSource<'a> {
    Runtime {
        endpoint: ModelEndpoint,
        model: &'a str,
    },
    System,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelEndpoint {
    target: Target,
    /// The API path such as `/v1`, with no trailing slash.
    base: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    Loopback {
        addresses: Vec<SocketAddr>,
        authority: String,
    },
    Socket(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach<'a> {
    Loopback(&'a [SocketAddr]),
    Socket(&'a Path),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointRefused {
    why: String,
}

impl EndpointRefused {
    fn new(why: impl Into<String>) -> Self {
        Self { why: why.into() }
    }
}

impl fmt::Display for EndpointRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the model must run on this computer: {}", self.why)
    }
}

impl std::error::Error for EndpointRefused {}

const WRITE_IT_AS: &str = "write it as http://127.0.0.1:<port>/v1, http://[::1]:<port>/v1, \
                           http://localhost:<port>/v1 or unix:<absolute socket path>";

impl ModelEndpoint {
    /// `http://` to a loopback address (`127.0.0.0/8`, `::1`) or `localhost`, with a port and a
    /// base path such as `/v1`; or `unix:` and an absolute socket path. Anything else is refused,
    /// with the reason.
    pub fn parse(text: &str) -> Result<Self, EndpointRefused> {
        let text = text.trim();
        if let Some(path) = text.strip_prefix("unix:") {
            let path = Path::new(path);
            if !path.is_absolute() {
                return Err(EndpointRefused::new(format!(
                    "a local socket is named by its absolute path; {WRITE_IT_AS}"
                )));
            }
            return Ok(Self {
                target: Target::Socket(path.to_path_buf()),
                base: "/v1".to_owned(),
            });
        }
        let url = url::Url::parse(text).map_err(|_| {
            EndpointRefused::new(format!("`{text}` is not an address; {WRITE_IT_AS}"))
        })?;
        if url.scheme() != "http" {
            return Err(EndpointRefused::new(format!(
                "Postio speaks to a model on this computer over plain http:// or a local \
                 socket, and `{}:` is for reaching other machines",
                url.scheme()
            )));
        }
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(EndpointRefused::new(format!(
                "an endpoint is a base address with no user, query or fragment; {WRITE_IT_AS}"
            )));
        }
        let port = url.port().unwrap_or(80);
        let addresses: Vec<IpAddr> = match url.host() {
            Some(url::Host::Ipv4(address)) if address.is_loopback() => vec![address.into()],
            Some(url::Host::Ipv6(address)) if address.is_loopback() => vec![address.into()],
            // Read as the loopback addresses themselves: nothing is looked up.
            Some(url::Host::Domain(name)) if name.eq_ignore_ascii_case("localhost") => {
                vec![Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()]
            }
            Some(host) => {
                return Err(EndpointRefused::new(format!(
                    "`{host}` is not this computer; use a loopback address (127.0.0.1 or \
                     [::1]), localhost, or a local socket"
                )));
            }
            None => {
                return Err(EndpointRefused::new(format!(
                    "`{text}` names no host; {WRITE_IT_AS}"
                )));
            }
        };
        let authority = match url.host() {
            Some(host) => match url.port() {
                Some(port) => format!("{host}:{port}"),
                None => host.to_string(),
            },
            None => unreachable!("a host was required above"),
        };
        Ok(Self {
            target: Target::Loopback {
                addresses: addresses
                    .into_iter()
                    .map(|address| SocketAddr::new(address, port))
                    .collect(),
                authority,
            },
            base: url.path().trim_end_matches('/').to_owned(),
        })
    }

    pub fn reach(&self) -> Reach<'_> {
        match &self.target {
            Target::Loopback { addresses, .. } => Reach::Loopback(addresses),
            Target::Socket(path) => Reach::Socket(path),
        }
    }

    /// `/v1` and `/models` make `/v1/models`.
    pub fn path(&self, route: &str) -> String {
        format!("{}/{}", self.base, route.trim_start_matches('/'))
    }

    pub fn authority(&self) -> &str {
        match &self.target {
            Target::Loopback { authority, .. } => authority,
            Target::Socket(_) => "localhost",
        }
    }

    /// The socket's path and no port, over a socket.
    pub fn log_target(&self) -> (String, u16) {
        match &self.target {
            Target::Loopback { addresses, .. } => addresses
                .first()
                .map(|address| (address.ip().to_string(), address.port()))
                .unwrap_or_default(),
            Target::Socket(path) => (format!("unix:{}", path.display()), 0),
        }
    }
}

/// What Settings offers; `System` is the operating system's own model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelChoice {
    None,
    System,
    Runtime { endpoint: String, model: String },
}

impl FocusModel {
    pub fn choice(&self) -> ModelChoice {
        if self.endpoint.trim() == SYSTEM {
            return ModelChoice::System;
        }
        ModelChoice::Runtime {
            endpoint: self.endpoint.clone(),
            model: self.model.clone(),
        }
    }
}

/// Reads the choice from `text` as it stands, so a change never starts from a remembered copy.
pub fn model_choice(text: &str) -> crate::Result<ModelChoice> {
    #[derive(Deserialize)]
    struct Focus {
        model: Option<FocusModel>,
    }
    #[derive(Deserialize)]
    struct File {
        focus: Option<Focus>,
    }
    let file: File = toml::from_str(text).map_err(|err| crate::ConfigError::parse(None, &err))?;
    Ok(file
        .focus
        .and_then(|focus| focus.model)
        .map_or(ModelChoice::None, |model| model.choice()))
}

/// Rewrites only `[focus.model]` and keeps its feature switches. A runtime that
/// `FocusModel::usable` would refuse is an error and writes nothing.
pub fn patch_model(text: &str, choice: &ModelChoice) -> crate::Result<String> {
    use toml_edit::{DocumentMut, Item, Table};
    let fail = |what: String| crate::ConfigError::Refused(what);
    let mut doc = text
        .parse::<DocumentMut>()
        .map_err(|err| crate::ConfigError::parse(None, &err))?;
    let (endpoint, model) = match choice {
        ModelChoice::None => {
            if let Some(focus) = doc.get_mut("focus").and_then(Item::as_table_mut) {
                focus.remove("model");
            }
            return Ok(doc.to_string());
        }
        ModelChoice::System => (SYSTEM, None),
        ModelChoice::Runtime { endpoint, model } => {
            let named: FocusModel = toml::Value::Table(toml::Table::from_iter([
                ("endpoint".to_owned(), toml::Value::from(endpoint.as_str())),
                ("model".to_owned(), toml::Value::from(model.as_str())),
            ]))
            .try_into()
            .map_err(|err: toml::de::Error| fail(err.to_string()))?;
            match named.usable() {
                Ok(_) => {}
                Err(ModelProblem::NoEndpoint) => {
                    return Err(fail("name the address the runtime listens on".to_owned()));
                }
                Err(ModelProblem::NoModel) => {
                    return Err(fail("name the model the runtime serves".to_owned()));
                }
                Err(ModelProblem::Refused(refused)) => return Err(fail(refused.to_string())),
            }
            (endpoint.trim(), Some(model.trim()))
        }
    };
    let focus = doc
        .as_table_mut()
        .entry("focus")
        .or_insert_with(|| {
            let mut table = Table::new();
            table.set_implicit(true);
            Item::Table(table)
        })
        .as_table_mut()
        .ok_or_else(|| fail("[focus] is not a table, so Postio will not write to it".to_owned()))?;
    let table = focus
        .entry("model")
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| {
            fail("[focus.model] is not a table, so Postio will not write to it".to_owned())
        })?;
    table.insert("endpoint", toml_edit::value(endpoint));
    if let Some(model) = model {
        table.insert("model", toml_edit::value(model));
    }
    Ok(doc.to_string())
}

/// Rewrites one switch of `[focus.model]` and nothing else. With no model chosen there is no
/// section to switch, and it is an error that writes nothing.
pub fn patch_model_switch(text: &str, feature: ModelFeature, on: bool) -> crate::Result<String> {
    use toml_edit::{DocumentMut, Item};
    let mut doc = text
        .parse::<DocumentMut>()
        .map_err(|err| crate::ConfigError::parse(None, &err))?;
    let table = doc
        .get_mut("focus")
        .and_then(Item::as_table_mut)
        .and_then(|focus| focus.get_mut("model"))
        .and_then(Item::as_table_mut)
        .ok_or_else(|| crate::ConfigError::Refused("choose a model first".to_owned()))?;
    table.insert(feature.key(), toml_edit::value(on));
    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_is_written_into_the_model_section_and_leaves_the_rest() {
        let text = "# mine\n[focus.model]\nendpoint = \"http://127.0.0.1:11434/v1\" # local\nmodel = \"demo\"\n";
        let on = patch_model_switch(text, ModelFeature::Filing, true).expect("written");
        assert!(
            on.starts_with(
                "# mine\n[focus.model]\nendpoint = \"http://127.0.0.1:11434/v1\" # local\n"
            ),
            "{on}"
        );
        let model = crate::Config::from_toml_str(&on)
            .unwrap()
            .focus
            .model
            .unwrap();
        assert!(model.switched_on(ModelFeature::Filing));
        let off = patch_model_switch(&on, ModelFeature::Filing, false).expect("written");
        let model = crate::Config::from_toml_str(&off)
            .unwrap()
            .focus
            .model
            .unwrap();
        assert!(!model.switched_on(ModelFeature::Filing));
        assert_eq!(model.model, "demo");
    }

    #[test]
    fn every_switch_is_written_under_the_name_it_is_read_by() {
        let text = "[focus.model]\nendpoint = \"http://127.0.0.1:11434/v1\"\nmodel = \"demo\"\n";
        for feature in ModelFeature::ALL.into_iter().chain(ModelFeature::WATCHING) {
            for on in [true, false] {
                let patched = patch_model_switch(text, feature, on).expect("written");
                let model = crate::Config::from_toml_str(&patched)
                    .unwrap()
                    .focus
                    .model
                    .unwrap();
                assert_eq!(
                    model.switched_on(feature),
                    on,
                    "{feature:?} {on}: {patched}"
                );
            }
        }
    }

    #[test]
    fn without_a_model_there_is_no_switch_to_write() {
        assert!(patch_model_switch("", ModelFeature::Filing, true).is_err());
        assert!(patch_model_switch("[focus]\n", ModelFeature::Filing, true).is_err());
    }

    fn section(text: &str) -> FocusModel {
        toml::from_str(text).expect("a model section")
    }

    #[test]
    fn describing_an_image_is_offered_where_the_model_can_see() {
        let focus = |text: &str| -> crate::FocusConfig {
            toml::from_str(&format!("[model]\n{text}")).expect("a section")
        };
        let runtime = "endpoint = \"http://127.0.0.1:11434/v1\"\nmodel = \"m\"\n";
        assert!(
            !focus(runtime).describes_images(),
            "a runtime says so itself"
        );
        assert!(focus(&format!("{runtime}vision = true")).describes_images());
        assert!(
            !focus(&format!(
                "{runtime}vision = true\nimage_description = false"
            ))
            .describes_images()
        );
        assert!(focus("endpoint = \"system\"").describes_images());
        assert!(!crate::FocusConfig::default().describes_images());
    }

    #[test]
    fn describing_images_is_on_but_the_runtime_takes_none_until_it_says_so() {
        assert!(section("endpoint = \"system\"").image_description);
        assert!(!section("image_description = false").image_description);
        assert!(!section("endpoint = \"system\"").vision);
        assert!(section("vision = true").vision);
    }

    #[test]
    fn hearing_voice_messages_is_off_until_it_is_switched_on() {
        assert!(!section("endpoint = \"system\"").transcription);
        assert!(section("transcription = true").transcription);

        let none: crate::FocusConfig = toml::from_str("").expect("no section");
        assert!(!none.transcription());
        let on: crate::FocusConfig =
            toml::from_str("[model]\ntranscription = true").expect("a section");
        assert!(on.transcription());
    }

    #[test]
    fn reading_the_words_in_images_is_off_until_it_is_switched_on() {
        assert!(!section("endpoint = \"system\"").text_recognition);
        assert!(section("text_recognition = true").text_recognition);

        let none: crate::FocusConfig = toml::from_str("").expect("no section");
        assert!(!none.text_recognition());
        let on: crate::FocusConfig =
            toml::from_str("[model]\ntext_recognition = true").expect("a section");
        assert!(on.text_recognition());
    }

    #[test]
    fn follow_ups_are_off_until_switched_on() {
        use crate::model::ModelFeature::FollowUps;
        let config = |text: &str| -> crate::FocusConfig { toml::from_str(text).expect("a config") };
        assert!(!section("endpoint = \"system\"").follow_ups);
        assert!(section("follow_ups = true").follow_ups);
        assert!(
            config("[model]\nendpoint = \"system\"")
                .model_for(FollowUps)
                .is_none()
        );
        assert_eq!(
            config("[model]\nendpoint = \"system\"\nfollow_ups = true").model_for(FollowUps),
            Some(ModelSource::System)
        );
    }

    #[test]
    fn scam_warnings_are_off_until_switched_on() {
        use crate::model::ModelFeature::ScamWarnings;
        let config = |text: &str| -> crate::FocusConfig { toml::from_str(text).expect("a config") };
        assert!(!section("endpoint = \"system\"").scam_warnings);
        assert!(section("scam_warnings = true").scam_warnings);
        assert!(
            config("[model]\nendpoint = \"system\"")
                .model_for(ScamWarnings)
                .is_none()
        );
        assert_eq!(
            config("[model]\nendpoint = \"system\"\nscam_warnings = true").model_for(ScamWarnings),
            Some(ModelSource::System)
        );
    }

    #[test]
    fn the_gist_is_off_until_switched_on() {
        use crate::model::ModelFeature::Gist;
        let config = |text: &str| -> crate::FocusConfig { toml::from_str(text).expect("a config") };
        assert!(!section("endpoint = \"system\"").gist);
        assert!(section("gist = true").gist);
        assert!(
            config("[model]\nendpoint = \"system\"")
                .model_for(Gist)
                .is_none()
        );
        assert_eq!(
            config("[model]\nendpoint = \"system\"\ngist = true").model_for(Gist),
            Some(ModelSource::System)
        );
    }

    #[test]
    fn the_switch_is_kept_when_the_section_is_written_back() {
        let on = section(
            "text_recognition = true\nfollow_ups = true\nscam_warnings = true\ngist = true",
        );
        let written = toml::to_string(&on).expect("written");
        let back = section(&written);
        assert!(
            back.text_recognition && back.follow_ups && back.scam_warnings && back.gist,
            "{written}"
        );
    }

    fn loopback(endpoint: &ModelEndpoint) -> Vec<SocketAddr> {
        match endpoint.reach() {
            Reach::Loopback(addresses) => addresses.to_vec(),
            Reach::Socket(path) => panic!("a socket, {path:?}"),
        }
    }

    #[test]
    fn a_loopback_address_is_this_computer() {
        let v4 = ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback");
        assert_eq!(loopback(&v4), vec!["127.0.0.1:11434".parse().unwrap()]);
        assert_eq!(v4.path("models"), "/v1/models");
        assert_eq!(v4.authority(), "127.0.0.1:11434");

        let v6 = ModelEndpoint::parse("http://[::1]:8080/v1/").expect("loopback");
        assert_eq!(loopback(&v6), vec!["[::1]:8080".parse().unwrap()]);
        assert_eq!(v6.path("/models"), "/v1/models");

        assert!(ModelEndpoint::parse("http://127.1.2.3:9000/v1").is_ok());
    }

    #[test]
    fn localhost_is_read_as_the_loopback_addresses_and_never_looked_up() {
        let endpoint = ModelEndpoint::parse("http://LOCALHOST:11434/v1").expect("localhost");
        assert_eq!(
            loopback(&endpoint),
            vec![
                "127.0.0.1:11434".parse().unwrap(),
                "[::1]:11434".parse().unwrap()
            ]
        );
        assert_eq!(endpoint.authority(), "localhost:11434");
    }

    #[test]
    fn a_local_socket_is_named_by_its_absolute_path() {
        let endpoint = ModelEndpoint::parse("unix:/run/user/1000/model.sock").expect("a socket");
        assert_eq!(
            endpoint.reach(),
            Reach::Socket(Path::new("/run/user/1000/model.sock"))
        );
        assert_eq!(endpoint.path("models"), "/v1/models");
        assert!(ModelEndpoint::parse("unix:model.sock").is_err());
    }

    #[test]
    fn another_host_is_refused_with_a_sentence_saying_why() {
        for text in [
            "http://192.0.2.10:11434/v1",
            "http://model.example.com/v1",
            "http://0.0.0.0:11434/v1",
            "http://[2001:db8::1]:11434/v1",
            "http://localhost.example.com:11434/v1",
        ] {
            let refused = ModelEndpoint::parse(text).expect_err(text).to_string();
            assert!(
                refused.starts_with("the model must run on this computer: "),
                "{refused}"
            );
            assert!(refused.contains("is not this computer"), "{refused}");
        }
    }

    #[test]
    fn a_scheme_for_other_machines_and_what_is_not_an_address_are_refused() {
        let https = ModelEndpoint::parse("https://127.0.0.1:11434/v1").expect_err("https");
        assert!(https.to_string().contains("`https:`"), "{https}");
        for text in [
            "",
            "127.0.0.1:11434",
            "http://user:pw@127.0.0.1:11434/v1",
            "http://127.0.0.1:11434/v1?key=x",
            "ftp://127.0.0.1/v1",
        ] {
            let refused = ModelEndpoint::parse(text).expect_err(text).to_string();
            assert!(
                refused.starts_with("the model must run on this computer: "),
                "{text:?}: {refused}"
            );
        }
    }

    #[test]
    fn the_egress_log_is_told_where_the_connection_went() {
        let endpoint = ModelEndpoint::parse("http://localhost:11434/v1").expect("localhost");
        assert_eq!(endpoint.log_target(), ("127.0.0.1".to_owned(), 11434));
        let socket = ModelEndpoint::parse("unix:/tmp/model.sock").expect("a socket");
        assert_eq!(socket.log_target(), ("unix:/tmp/model.sock".to_owned(), 0));
    }

    const SWITCHED: &str = "\
[focus.model]
endpoint = \"http://127.0.0.1:11434/v1\"
model = \"llama\"
needs_action = false
digest_summary = true

# kept
[ui]
theme = \"dark\"
";

    fn runtime(endpoint: &str, model: &str) -> ModelChoice {
        ModelChoice::Runtime {
            endpoint: endpoint.to_owned(),
            model: model.to_owned(),
        }
    }

    #[test]
    fn the_choice_is_read_from_the_file_as_it_stands() {
        assert_eq!(model_choice("").expect("empty"), ModelChoice::None);
        assert_eq!(
            model_choice(SWITCHED).expect("runtime"),
            runtime("http://127.0.0.1:11434/v1", "llama")
        );
        assert_eq!(
            model_choice("[focus.model]\nendpoint = \"system\"\n").expect("system"),
            ModelChoice::System
        );
        assert!(model_choice("[focus.model\n").is_err());
    }

    #[test]
    fn choosing_the_system_model_writes_the_endpoint_and_keeps_the_switches() {
        let written = patch_model(SWITCHED, &ModelChoice::System).expect("patch");
        assert!(written.contains("endpoint = \"system\""), "{written}");
        assert!(written.contains("needs_action = false"), "{written}");
        assert!(written.contains("# kept"), "{written}");
        assert!(written.contains("theme = \"dark\""), "{written}");
        assert_eq!(model_choice(&written).expect("read"), ModelChoice::System);
    }

    #[test]
    fn text_recognition_survives_every_choice_but_none() {
        let on = "[focus.model]\nendpoint = \"system\"\ntext_recognition = true\n";
        assert_eq!(
            patch_model(on, &runtime("http://localhost:8080/v1", "qwen")).expect("patch"),
            "[focus.model]\nendpoint = \"http://localhost:8080/v1\"\ntext_recognition = true\nmodel = \"qwen\"\n"
        );
        assert_eq!(patch_model(on, &ModelChoice::System).expect("patch"), on);
        assert_eq!(patch_model(on, &ModelChoice::None).expect("patch"), "");
    }

    #[test]
    fn your_own_runtime_writes_both_fields_and_a_bad_one_writes_nothing() {
        let written = patch_model("", &runtime("http://localhost:8080/v1", "qwen")).expect("patch");
        assert_eq!(
            model_choice(&written).expect("read"),
            runtime("http://localhost:8080/v1", "qwen")
        );
        let refused = patch_model("", &runtime("http://model.example.com/v1", "qwen"))
            .expect_err("another computer")
            .to_string();
        assert_eq!(
            refused,
            "the model must run on this computer: `model.example.com` is not this computer; use a \
             loopback address (127.0.0.1 or [::1]), localhost, or a local socket"
        );
        let nameless = patch_model("", &runtime("http://localhost:8080/v1", " "))
            .expect_err("no model")
            .to_string();
        assert_eq!(nameless, "name the model the runtime serves");
        let nowhere = patch_model("", &runtime(" ", "qwen"))
            .expect_err("no endpoint")
            .to_string();
        assert_eq!(nowhere, "name the address the runtime listens on");
    }

    #[test]
    fn none_removes_only_the_model_table() {
        let written = patch_model(SWITCHED, &ModelChoice::None).expect("patch");
        assert!(!written.contains("focus.model"), "{written}");
        assert!(!written.contains("needs_action"), "{written}");
        assert!(written.contains("# kept") && written.contains("theme = \"dark\""));
        assert_eq!(model_choice(&written).expect("read"), ModelChoice::None);
        let other = "[focus]\nreading = \"pane\"\n\n[focus.model]\nendpoint = \"system\"\n";
        let written = patch_model(other, &ModelChoice::None).expect("patch");
        assert!(written.contains("reading = \"pane\""), "{written}");
        assert!(!written.contains("system"), "{written}");
    }
}
