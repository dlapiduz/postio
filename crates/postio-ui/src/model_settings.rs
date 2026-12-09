pub const TITLE: &str = "Model";

pub const DESCRIPTION: &str = "Which model on this computer Postio's AI features ask.";

pub const KEYWORDS: &str =
    "model ai assistant apple intelligence runtime ollama endpoint summary summarise local";

pub const STORED_IN: &str = "[focus.model] in config.toml · applied live";

pub const SYSTEM_ELSEWHERE: &str =
    "This file asks for the Mac's model, which only the Mac app provides. No feature uses it here.";

pub const ENDPOINT_LABEL: &str = "Endpoint";

pub const MODEL_LABEL: &str = "Model name";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    None,
    System,
    Runtime,
}

impl Choice {
    pub fn label(self) -> &'static str {
        match self {
            Choice::None => "None",
            Choice::System => "This Mac's model (Apple Intelligence)",
            Choice::Runtime => "Your own runtime",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Choice::None => "No AI features. Postio looks for no model and connects to nothing.",
            Choice::System => {
                "The model macOS provides. Nothing to install, and nothing leaves this Mac."
            }
            Choice::Runtime => "A model server on this computer, such as Ollama or llama.cpp.",
        }
    }
}

pub fn choices(offers_system: bool) -> Vec<Choice> {
    let mut all = vec![Choice::None];
    if offers_system {
        all.push(Choice::System);
    }
    all.push(Choice::Runtime);
    all
}

pub fn choice_of(model: &postio_config::ModelChoice) -> Choice {
    match model {
        postio_config::ModelChoice::None => Choice::None,
        postio_config::ModelChoice::System => Choice::System,
        postio_config::ModelChoice::Runtime { .. } => Choice::Runtime,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemModelState {
    Ready,
    Off,
    NotReady,
    Unsupported,
    NeedsNewerMacOs,
}

impl SystemModelState {
    pub fn notice(self) -> Option<&'static str> {
        match self {
            SystemModelState::Ready => None,
            SystemModelState::Off => Some("Apple Intelligence is off in System Settings"),
            SystemModelState::NotReady => Some("This Mac's model isn't ready yet"),
            SystemModelState::Unsupported => Some("This Mac can't run Apple Intelligence"),
            SystemModelState::NeedsNewerMacOs => Some("Needs macOS 26 or later"),
        }
    }
}

pub const FILING_LABEL: &str = "Filing";

pub const FILING_DETAIL: &str =
    "The model files what no rule decides into Filtered. What it is unsure of stays in the inbox.";

pub fn filing_line(on: bool, key: &str) -> String {
    let (state, turns) = if on { ("on", "off") } else { ("off", "on") };
    format!("{FILING_LABEL}: {state} \u{b7} {key} turns it {turns}")
}

/// `switch_on` is the `filing` switch in `[focus.model]`; `stopped` is the host's
/// `model_filing_stopped`.
pub fn filing_stopped_notice(switch_on: bool, stopped: bool) -> Option<&'static str> {
    (switch_on && stopped).then_some(
        "Filing by the model stopped because you corrected its filing. Turn Filing off and on to start it again.",
    )
}

/// Nothing while the switch is off or the host has nothing to count; otherwise
/// "12,400 of 81,700 messages".
pub fn embedding_progress_line(switch_on: bool, embedded: u64, total: u64) -> Option<String> {
    (switch_on && total > 0).then(|| {
        format!(
            "{} of {} messages",
            grouped(embedded.min(total)),
            grouped(total)
        )
    })
}

fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_meaning_index_says_how_far_it_has_read_only_while_it_is_on_and_has_mail() {
        assert_eq!(
            embedding_progress_line(true, 12_400, 81_700).as_deref(),
            Some("12,400 of 81,700 messages")
        );
        assert_eq!(
            embedding_progress_line(true, 0, 950).as_deref(),
            Some("0 of 950 messages")
        );
        assert_eq!(embedding_progress_line(false, 12_400, 81_700), None);
        assert_eq!(embedding_progress_line(true, 0, 0), None);
    }

    #[test]
    fn the_model_says_why_it_stopped_filing_only_while_it_is_stopped_and_on() {
        let said = filing_stopped_notice(true, true).expect("said");
        assert_eq!(
            said,
            "Filing by the model stopped because you corrected its filing. Turn Filing off and on to start it again."
        );
        assert_eq!(filing_stopped_notice(true, false), None);
        assert_eq!(filing_stopped_notice(false, true), None);
    }

    #[test]
    fn only_a_frame_that_can_reach_the_system_model_lists_it() {
        assert_eq!(choices(false), [Choice::None, Choice::Runtime]);
        assert_eq!(
            choices(true),
            [Choice::None, Choice::System, Choice::Runtime]
        );
    }

    #[test]
    fn the_mac_says_why_its_model_cannot_be_used() {
        assert_eq!(SystemModelState::Ready.notice(), None);
        assert_eq!(
            SystemModelState::Off.notice(),
            Some("Apple Intelligence is off in System Settings")
        );
        assert_eq!(
            SystemModelState::NotReady.notice(),
            Some("This Mac's model isn't ready yet")
        );
        assert_eq!(
            SystemModelState::Unsupported.notice(),
            Some("This Mac can't run Apple Intelligence")
        );
        assert_eq!(
            SystemModelState::NeedsNewerMacOs.notice(),
            Some("Needs macOS 26 or later")
        );
    }
}
