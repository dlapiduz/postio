use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use postio_extract::{Limits, Outcome, Skip};
use postio_session::{Extractor, Via};

fn seed_file(name: &str) -> postio_demo::SearchFile {
    postio_demo::search_files()
        .into_iter()
        .find(|file| file.name == name)
        .expect("the seed has it")
}

#[cfg(unix)]
fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\nPATH=/usr/bin:/bin\n{body}\n")).expect("written");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("executable");
    path
}

#[cfg(unix)]
#[test]
fn a_helper_that_dies_or_answers_garbage_is_a_failure() {
    let dir = tempfile::tempdir().expect("scratch");
    let file = seed_file("atlas-budget-notes.txt");
    for (name, body) in [
        ("abort", "cat >/dev/null\nkill -ABRT $$"),
        ("exit", "cat >/dev/null\nexit 1"),
        ("garbage", "cat >/dev/null\necho 'not a reply'"),
        ("silent", "cat >/dev/null"),
    ] {
        let extractor = Extractor::with_helper(script(dir.path(), name, body));
        let isolated = extractor.extract(file.bytes.clone(), file.mime, Some(file.name));
        assert_eq!(isolated.extracted.outcome, Outcome::Failed, "{name}");
        assert!(isolated.extracted.units.is_empty(), "{name}");
        assert!(
            matches!(isolated.via, Via::Crashed | Via::Garbled),
            "{name}: {:?}",
            isolated.via
        );
    }
}

#[cfg(unix)]
#[test]
fn a_helper_that_never_answers_is_killed_at_its_deadline() {
    let dir = tempfile::tempdir().expect("scratch");
    let limits = Limits {
        max_time: Duration::from_millis(200),
        ..Limits::default()
    };
    for (name, body) in [
        ("deaf", "while :; do :; done"),
        ("spin", "cat >/dev/null\nwhile :; do :; done"),
    ] {
        let extractor = Extractor::new(script(dir.path(), name, body), limits.clone());
        let file = seed_file("Atlas-Sep-actuals.pdf");
        let started = Instant::now();
        let isolated = extractor.extract(file.bytes.clone(), file.mime, Some(file.name));
        let elapsed = started.elapsed();
        assert_eq!(isolated.via, Via::Killed, "{name}");
        assert_eq!(
            isolated.extracted.outcome,
            Outcome::Truncated(postio_extract::Limit::Time),
            "{name}"
        );
        assert!(
            elapsed >= limits.max_time,
            "{name} was given up on early: {elapsed:?}"
        );
        assert!(
            elapsed < limits.max_time + postio_session::HELPER_GRACE + Duration::from_secs(2),
            "{name} outlived its deadline: {elapsed:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn with_no_usable_helper_a_pdf_is_never_read_here_and_text_still_is() {
    let dir = tempfile::tempdir().expect("scratch");
    let stale = script(
        dir.path(),
        "stale",
        r"cat >/dev/null
printf 'PXRS\001\000\377\377\377\377\000\000\000\000\000\000'",
    );
    let pdf = seed_file("Atlas-Sep-actuals.pdf");
    let text = seed_file("atlas-budget-notes.txt");
    for extractor in [
        Extractor::with_helper(dir.path().join("postio-extract-helper")),
        Extractor::with_helper(stale),
    ] {
        let refused = extractor.extract(pdf.bytes.clone(), pdf.mime, Some(pdf.name));
        assert_eq!(refused.via, Via::Refused);
        assert_eq!(
            refused.extracted.outcome,
            Outcome::Skipped(Skip::Unavailable)
        );
        assert!(refused.extracted.units.is_empty());

        let read = extractor.extract(text.bytes.clone(), text.mime, Some(text.name));
        assert_eq!(read.via, Via::InProcess);
        assert_eq!(
            read.extracted,
            postio_extract::extract(&text.bytes, text.mime, Some(text.name), &Limits::default())
        );
    }
}
