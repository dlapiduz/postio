//! What the terminal writes to `config.toml` and reads back. Writes go through `postio_config`'s
//! `patch_*`, which touch one table and leave the rest of the file as it was, so the desktop's
//! watcher picks the change up like any edit (#885).

use std::path::{Path, PathBuf};

use crate::places::{Features, Saved};

pub fn path() -> Option<PathBuf> {
    postio_config::paths::config_path().ok()
}

pub fn text(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Read {
    pub saved: Vec<Saved>,
    pub features: Features,
}

impl Read {
    pub fn of(config: &postio_config::Config) -> Read {
        Read {
            saved: pinned(config),
            features: Features {
                filtering: config.focus.filtering,
                digest_rules: config.focus.digests.len(),
                digests: crate::places::Rules(config.focus.digests.clone()),
                rule_owners: Vec::new(),
                reading: config.focus.reading,
                after_unsubscribe: config.focus.after_unsubscribe,
                capture: config.focus.vault.is_some(),
                like_this: config
                    .focus
                    .model_for(postio_config::model::ModelFeature::LikeThis)
                    .is_some(),
                describe_images: config.focus.describes_images(),
                attachment_summary: config
                    .focus
                    .model_for(postio_config::model::ModelFeature::AttachmentSummary)
                    .is_some(),
                section: crate::places::Section::new(config.focus.clone()),
            },
        }
    }
}

impl Read {
    /// Adds the digest rules the engine reads: the file's and the ones people have (ADR 0048).
    /// `None` (Focus mode off) leaves the file's alone.
    #[must_use]
    pub fn with_contacts(mut self, focus: Option<postio_config::FocusConfig>) -> Read {
        let Some(focus) = focus else {
            return self;
        };
        self.features.digest_rules = focus.digests.len();
        self.features.rule_owners = focus
            .digests
            .iter()
            .filter_map(|rule| {
                focus
                    .contact_digest(&rule.name)
                    .map(|person| (rule.name.clone(), person.name.clone()))
            })
            .collect();
        self.features.digests = crate::places::Rules(focus.digests.clone());
        self.features.section = crate::places::Section::new(focus);
        self
    }
}

pub fn set_reading(path: &Path, reading: postio_config::Reading) -> Result<(), String> {
    let original = text(path);
    let written = postio_config::focus_edit::set_reading(&original, reading)
        .map_err(|error| error.to_string())?;
    match written {
        Some(edited) => postio_config::Config::write_text_to_path(&edited, path)
            .map_err(|error| error.to_string()),
        None => Ok(()),
    }
}

pub fn set_model_switch(
    path: &Path,
    feature: postio_config::ModelFeature,
    on: bool,
) -> Result<(), String> {
    let edited = postio_config::patch_model_switch(&text(path), feature, on)
        .map_err(|error| error.to_string())?;
    postio_config::Config::write_text_to_path(&edited, path).map_err(|error| error.to_string())
}

pub fn pinned(config: &postio_config::Config) -> Vec<Saved> {
    config
        .ordered_filter_keys()
        .into_iter()
        .filter_map(|key| {
            let filter = config.filters.get(&key)?;
            Some(Saved {
                name: filter.name.clone().unwrap_or_else(|| key.clone()),
                query: filter.query.clone(),
                key,
            })
        })
        .collect()
}

pub fn read_at(path: &Path) -> Option<Read> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(Read::of(&postio_config::Config::from_toml_str(&text).ok()?))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_senders_digest_is_listed_with_the_rules_and_named_by_the_person() {
        use postio_model::{ContactArrival, ContactSettings, DigestSetting};
        let config = postio_config::Config::from_toml_str(
            "[[focus.digests]]\nname = \"Lists\"\nmatch = [\"list:dev.lists.example\"]\ncadence = \"daily\"\nat = \"08:00\"\n",
        )
        .unwrap();
        let focus = config.focus.with_contacts(&[postio_config::ContactRule {
            contact: 4,
            name: "Ledger Weekly".into(),
            addresses: vec!["news@ledger.example".into()],
            settings: ContactSettings {
                arrival: Some(ContactArrival::Digest),
                digest: Some(DigestSetting {
                    name: "Ledger".into(),
                    cadence: "weekly".into(),
                    day: Some("saturday".into()),
                    at: "16:00".into(),
                }),
                ..ContactSettings::default()
            },
        }]);

        let read = Read::of(&config).with_contacts(Some(focus));

        assert_eq!(read.features.digest_rules, 2);
        let names: Vec<&str> = read
            .features
            .digests
            .0
            .iter()
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(names, ["Lists", "Ledger"]);
        assert_eq!(read.features.rule_owner("Ledger"), Some("Ledger Weekly"));
        assert_eq!(read.features.rule_owner("Lists"), None);
        assert_eq!(
            Read::of(&config).with_contacts(None).features.digest_rules,
            1
        );
    }

    #[test]
    fn the_filing_switch_is_written_into_the_model_and_the_rest_of_the_file_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "# my own notes\n[focus.model]\nendpoint = \"http://127.0.0.1:11434/v1\"\nmodel = \"llama\"\n",
        )
        .unwrap();
        set_model_switch(&path, postio_config::ModelFeature::Filing, true).expect("written");
        let after = text(&path);
        assert!(after.starts_with("# my own notes\n"), "{after}");
        let model = postio_config::Config::from_toml_str(&after)
            .unwrap()
            .focus
            .model
            .unwrap();
        assert!(model.switched_on(postio_config::ModelFeature::Filing));
        std::fs::write(&path, "").unwrap();
        assert!(set_model_switch(&path, postio_config::ModelFeature::Filing, true).is_err());
    }

    #[test]
    fn where_messages_open_is_written_in_focus_and_the_rest_of_the_file_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "# my own notes\n[ui]\ntheme = \"dark\"\n").unwrap();
        set_reading(&path, postio_config::Reading::Pane).expect("written");
        let after = text(&path);
        assert!(
            after.contains("# my own notes") && after.contains("theme = \"dark\""),
            "{after}"
        );
        let config = postio_config::Config::from_toml_str(&after).unwrap();
        assert_eq!(config.focus.reading, postio_config::Reading::Pane);
        set_reading(&path, postio_config::Reading::Dialog).expect("written");
        let config = postio_config::Config::from_toml_str(&text(&path)).unwrap();
        assert_eq!(config.focus.reading, postio_config::Reading::Dialog);
    }

    #[test]
    fn what_the_terminal_writes_the_desktops_watcher_sees() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "# my own notes\n[ui]\ntheme = \"dark\"\n").unwrap();
        let (seen, heard) = mpsc::channel();
        let _watching = postio_config::watch::ConfigWatcher::new(&path, move |checked| {
            let _ = seen.send(checked);
        })
        .expect("watching");

        let save = postio_focus::SaveSearch {
            query: "from:ada is:unread".to_owned(),
            name: None,
            pin: true,
            notify: false,
            dates: postio_ui::saved_search::Dates::AsTyped,
        };
        let pinned = postio_focus::save_search(Some(&path), &save).expect("saved");
        assert_eq!(pinned.searches.len(), 1);
        assert_eq!(pinned.searches[0].query, "from:ada is:unread");

        let checked = heard
            .recv_timeout(Duration::from_secs(10))
            .expect("the watcher heard the write");
        let config = checked.config.expect("the file is still valid");
        assert!(
            config
                .filters
                .values()
                .any(|filter| filter.query == "from:ada is:unread")
        );
        assert!(
            text(&path).contains("# my own notes"),
            "the rest of the file is left as it was"
        );
    }
}
