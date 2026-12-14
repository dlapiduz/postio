use serde::{Deserialize, Deserializer, Serialize};

use crate::{Extras, Result};

/// A value off the list clamps to the nearest step, because the file is edited by hand.
pub const ZOOM_STEPS: [u16; 13] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300];

pub fn nearest_zoom(percent: u16) -> u16 {
    *ZOOM_STEPS
        .iter()
        .min_by_key(|step| step.abs_diff(percent))
        .expect("the steps are not empty")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReaderConfig {
    #[serde(default = "hundred", deserialize_with = "stepped")]
    pub zoom: u16,
    #[serde(flatten)]
    pub extra: Extras,
}

fn hundred() -> u16 {
    100
}

fn stepped<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<u16, D::Error> {
    let value = i64::deserialize(deserializer)?;
    Ok(nearest_zoom(value.clamp(0, i64::from(u16::MAX)) as u16))
}

impl Default for ReaderConfig {
    fn default() -> Self {
        ReaderConfig {
            zoom: hundred(),
            extra: Extras::new(),
        }
    }
}

pub fn save_zoom(path: &std::path::Path, percent: u16) -> Result<()> {
    let original = crate::Config::read_text_from_path(path)?;
    let mut config = crate::Config::from_toml_str(&original)?;
    if config.reader.zoom == percent {
        return Ok(());
    }
    config.reader.zoom = percent;
    let patched = patch_reader(&original, &config.reader)?;
    crate::Config::write_text_to_path(&patched, path)
}

pub fn patch_reader(text: &str, reader: &ReaderConfig) -> Result<String> {
    crate::splice::replace_section(text, "reader", &ReaderOnly { reader })
}

#[derive(Serialize)]
struct ReaderOnly<'a> {
    reader: &'a ReaderConfig,
}

#[cfg(test)]
mod tests {
    use crate::Config;

    use super::*;

    fn parse(text: &str) -> Config {
        toml::from_str(text).expect("a config")
    }

    #[test]
    fn zoom_never_replaces_a_config_it_cannot_read_or_parse() {
        let dir = tempfile::tempdir().expect("config folder");
        let path = dir.path().join("config.toml");
        for contents in [
            b"# notes\n\xff".as_slice(),
            b"[reader]\nzoom = \"unknown\"\n",
            b"[unfinished",
        ] {
            std::fs::write(&path, contents).expect("existing file");
            assert!(save_zoom(&path, 135).is_err());
            assert_eq!(std::fs::read(&path).expect("original file"), contents);
        }
    }

    #[test]
    fn a_saved_zoom_touches_only_the_reader_table() {
        let directory =
            std::env::temp_dir().join(format!("postio-save-zoom-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("a directory");
        let path = directory.join("config.toml");
        std::fs::write(&path, "# mine\n[ui]\ndensity = \"compact\"\n").expect("a config");
        save_zoom(&path, 125).expect("saved");
        let text = std::fs::read_to_string(&path).expect("read back");
        assert!(
            text.contains("# mine") && text.contains("density"),
            "{text}"
        );
        assert_eq!(parse(&text).reader.zoom, 125);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn zoom_defaults_to_one_hundred() {
        assert_eq!(parse("").reader.zoom, 100);
        assert_eq!(parse("[reader]\n").reader.zoom, 100);
    }

    #[test]
    fn a_zoom_off_the_steps_loads_as_the_nearest_step() {
        assert_eq!(parse("[reader]\nzoom = 112\n").reader.zoom, 110);
        assert_eq!(parse("[reader]\nzoom = 5\n").reader.zoom, 50);
        assert_eq!(parse("[reader]\nzoom = 900\n").reader.zoom, 300);
    }

    #[test]
    fn zoom_round_trips_and_patching_keeps_the_rest() {
        let text = "# mine\n[ui]\ndensity = \"compact\"\n";
        let patched = patch_reader(
            text,
            &ReaderConfig {
                zoom: 150,
                ..ReaderConfig::default()
            },
        )
        .expect("patched");
        assert!(patched.contains("# mine"), "{patched}");
        let read = parse(&patched);
        assert_eq!(read.reader.zoom, 150);
        assert_eq!(read.ui.density, crate::ui::Density::Compact);
    }
}
