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

#[cfg(test)]
mod tests {
    use super::*;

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
