//! The review bundle: everything an independent reviewer reads, in one directory
//! (`contracts/review.md`). Which runs need a verdict is a function the caller supplies; the
//! default, with no base, calls every run new.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::apply::App;
use crate::format::{self, Storyboard};
use crate::page::{self, Filmstrip};
use crate::run::variant_key;

pub const MAX_FRAMES_PER_BATCH: usize = 60;

/// Untracked, and its images carry a real first name.
pub const FORBIDDEN_DESIGN_DIR: &str = "postio-focus-design";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Unchanged,
    Changed,
    New,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Classification {
    pub class: Class,
    pub changed_steps: Option<BTreeSet<usize>>,
}

pub fn all_new(_: &Filmstrip) -> Classification {
    Classification {
        class: Class::New,
        changed_steps: None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub tree_key: String,
    pub base: Option<String>,
    pub batches: Vec<Batch>,
    pub unchanged: usize,
    pub design: Vec<String>,
    pub design_missing: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Batch {
    pub app: App,
    pub surface: String,
    pub storyboards: Vec<String>,
    pub design: Vec<String>,
    pub runs: Vec<BatchRun>,
    pub steps: Vec<NeedStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchRun {
    pub storyboard: String,
    pub variant: String,
    pub class: Class,
    pub dir: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeedStep {
    pub storyboard: String,
    pub step: String,
    pub app: App,
    pub variant: String,
    pub frame: String,
}

#[derive(Debug, thiserror::Error)]
pub enum BundleError {
    #[error("{0}: {1}")]
    Io(PathBuf, io::Error),
    #[error("{0}: design screens never come from `{FORBIDDEN_DESIGN_DIR}`")]
    ForbiddenDesign(PathBuf),
    #[error("{0}: no runs found")]
    NoRuns(PathBuf),
}

pub struct Inputs<'a> {
    pub runs: &'a Path,
    pub base: Option<&'a Path>,
    pub base_sha: Option<String>,
    pub acceptance: &'a Path,
    pub catalogue: &'a Path,
    pub design_dirs: &'a [PathBuf],
    pub out: &'a Path,
}

pub fn step_label(step: &crate::run::StepRun) -> String {
    step.id.clone().unwrap_or_else(|| step.step.to_string())
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> BundleError + '_ {
    move |error| BundleError::Io(path.to_owned(), error)
}

fn refuse_forbidden(dir: &Path) -> Result<(), BundleError> {
    let named = |path: &Path| path.to_string_lossy().contains(FORBIDDEN_DESIGN_DIR);
    let resolved = std::fs::canonicalize(dir).ok();
    if named(dir) || resolved.as_deref().is_some_and(named) {
        return Err(BundleError::ForbiddenDesign(dir.to_owned()));
    }
    Ok(())
}

fn catalogue(root: &Path) -> BTreeMap<String, (Storyboard, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "toml") {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(root, &mut files);
    files.sort();
    let mut boards = BTreeMap::new();
    for file in files {
        let Ok(board) = format::load(&file) else {
            continue;
        };
        let surface = file
            .parent()
            .and_then(|parent| parent.strip_prefix(root).ok())
            .map(|relative| relative.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        boards.entry(board.name.clone()).or_insert((board, surface));
    }
    boards
}

fn screens(board: &Storyboard) -> BTreeSet<String> {
    board
        .design
        .iter()
        .chain(board.steps.iter().filter_map(|step| step.design.as_ref()))
        .cloned()
        .collect()
}

fn hard_link_tree(target: &Path, at: &Path) -> Result<(), BundleError> {
    match at.symlink_metadata() {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(at).map_err(io_error(at))?,
        Ok(_) => std::fs::remove_file(at).map_err(io_error(at))?,
        Err(_) => {}
    }
    mirror(target, at)
}

fn mirror(from: &Path, to: &Path) -> Result<(), BundleError> {
    std::fs::create_dir_all(to).map_err(io_error(to))?;
    for entry in std::fs::read_dir(from).map_err(io_error(from))? {
        let entry = entry.map_err(io_error(from))?;
        let (source, copy) = (entry.path(), to.join(entry.file_name()));
        if std::fs::metadata(&source)
            .map_err(io_error(&source))?
            .is_dir()
        {
            mirror(&source, &copy)?;
        } else if std::fs::hard_link(&source, &copy).is_err() {
            std::fs::copy(&source, &copy).map_err(io_error(&source))?;
        }
    }
    Ok(())
}

type Needed<'a> = (&'a Filmstrip, Class, NeedStep);

pub fn build(
    inputs: &Inputs<'_>,
    classify: &dyn Fn(&Filmstrip) -> Classification,
) -> Result<Manifest, BundleError> {
    for dir in inputs.design_dirs {
        refuse_forbidden(dir)?;
    }
    let strips = page::collect(inputs.runs, "runs").map_err(io_error(inputs.runs))?;
    if strips.is_empty() {
        return Err(BundleError::NoRuns(inputs.runs.to_owned()));
    }
    let boards = catalogue(inputs.catalogue);

    let mut unchanged = 0;
    let mut groups: BTreeMap<(App, String), Vec<Needed<'_>>> = BTreeMap::new();
    for strip in &strips {
        let classification = classify(strip);
        if classification.class == Class::Unchanged {
            unchanged += 1;
            continue;
        }
        let name = &strip.run.storyboard.name;
        let surface = boards
            .get(name)
            .map(|(_, surface)| surface.clone())
            .unwrap_or_default();
        for step in &strip.run.steps {
            let wanted = classification
                .changed_steps
                .as_ref()
                .is_none_or(|steps| steps.contains(&step.step));
            let Some(outlined) = step.outlined.as_ref().filter(|_| wanted) else {
                continue;
            };
            groups
                .entry((strip.run.app, surface.clone()))
                .or_default()
                .push((
                    strip,
                    classification.class,
                    NeedStep {
                        storyboard: name.clone(),
                        step: step_label(step),
                        app: strip.run.app,
                        variant: variant_key(&strip.run.variant),
                        frame: format!("{}/{outlined}", strip.dir),
                    },
                ));
        }
    }

    let mut batches = Vec::new();
    for ((app, surface), steps) in groups {
        for chunk in steps.chunks(MAX_FRAMES_PER_BATCH) {
            let mut runs: Vec<BatchRun> = Vec::new();
            for (strip, class, _) in chunk {
                if !runs.iter().any(|run| run.dir == strip.dir) {
                    runs.push(BatchRun {
                        storyboard: strip.run.storyboard.name.clone(),
                        variant: variant_key(&strip.run.variant),
                        class: *class,
                        dir: strip.dir.clone(),
                    });
                }
            }
            let names: BTreeSet<String> = runs.iter().map(|run| run.storyboard.clone()).collect();
            let design: BTreeSet<String> = names
                .iter()
                .filter_map(|name| boards.get(name))
                .flat_map(|(board, _)| screens(board))
                .collect();
            batches.push(Batch {
                app,
                surface: surface.clone(),
                storyboards: names.into_iter().collect(),
                design: design.into_iter().collect(),
                runs,
                steps: chunk.iter().map(|(_, _, step)| step.clone()).collect(),
            });
        }
    }

    let wanted: BTreeSet<&String> = batches.iter().flat_map(|b| &b.design).collect();
    let design_out = inputs.out.join("design");
    std::fs::create_dir_all(inputs.out).map_err(io_error(inputs.out))?;
    if design_out.exists() {
        std::fs::remove_dir_all(&design_out).map_err(io_error(&design_out))?;
    }
    std::fs::create_dir_all(&design_out).map_err(io_error(&design_out))?;
    let (mut design, mut design_missing) = (Vec::new(), Vec::new());
    for name in wanted {
        let file = format!("{name}.png");
        match inputs
            .design_dirs
            .iter()
            .find(|dir| dir.join(&file).is_file())
        {
            Some(dir) => {
                std::fs::copy(dir.join(&file), design_out.join(&file))
                    .map_err(io_error(&dir.join(&file)))?;
                design.push(name.clone());
            }
            None => design_missing.push(name.clone()),
        }
    }

    std::fs::copy(inputs.acceptance, inputs.out.join("acceptance.md"))
        .map_err(io_error(inputs.acceptance))?;
    hard_link_tree(inputs.runs, &inputs.out.join("runs"))?;
    if let Some(base) = inputs.base {
        hard_link_tree(base, &inputs.out.join("base"))?;
    }

    let manifest = Manifest {
        tree_key: strips[0].run.tree_key.clone(),
        base: inputs.base.and(inputs.base_sha.clone()),
        batches,
        unchanged,
        design,
        design_missing,
    };
    let path = inputs.out.join("manifest.json");
    let json = serde_json::to_string_pretty(&manifest).map_err(|e| io_error(&path)(e.into()))?;
    std::fs::write(&path, json + "\n").map_err(io_error(&path))?;
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{run, storyboard, write};

    struct Tree {
        dir: tempfile::TempDir,
    }

    impl Tree {
        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }
    }

    fn tree() -> Tree {
        let tree = Tree {
            dir: tempfile::tempdir().expect("temp"),
        };
        let runs = tree.path("runs");
        write(&runs, &run("archive-walks-down", App::Focus, &[], 3));
        write(
            &runs,
            &run("archive-walks-down", App::Focus, &[("scheme", "dark")], 3),
        );
        write(&runs, &run("archive-walks-down", App::Terminal, &[], 3));
        write(&runs, &run("open-settings", App::Focus, &[], 2));
        let catalogue = tree.path("storyboards");
        for (dir, name, design) in [
            ("list", "archive-walks-down", Some("01-inbox-reading")),
            ("screens", "open-settings", None),
        ] {
            std::fs::create_dir_all(catalogue.join(dir)).expect("dir");
            std::fs::write(
                catalogue.join(dir).join(format!("{name}.toml")),
                storyboard(design),
            )
            .expect("board");
        }
        let design = tree.path("screens");
        std::fs::create_dir_all(&design).expect("design");
        for name in ["01-inbox-reading", "step-screen", "unnamed-extra"] {
            std::fs::write(design.join(format!("{name}.png")), b"png").expect("png");
        }
        std::fs::write(tree.path("acceptance.md"), "the issue's acceptance").expect("acc");
        tree
    }

    fn make(
        tree: &Tree,
        base: Option<&Path>,
        design: &[PathBuf],
        classify: &dyn Fn(&Filmstrip) -> Classification,
    ) -> Result<Manifest, BundleError> {
        let runs = tree.path("runs");
        let acceptance = tree.path("acceptance.md");
        let catalogue = tree.path("storyboards");
        let out = tree.path("bundle");
        build(
            &Inputs {
                runs: &runs,
                base,
                base_sha: base.map(|_| "abc123".to_owned()),
                acceptance: &acceptance,
                catalogue: &catalogue,
                design_dirs: design,
                out: &out,
            },
            classify,
        )
    }

    #[test]
    fn with_no_base_every_run_is_new_and_every_step_needs_a_verdict() {
        let tree = tree();
        let manifest = make(&tree, None, &[tree.path("screens")], &all_new).expect("built");
        assert_eq!(manifest.tree_key, "treekey");
        assert_eq!(manifest.base, None);
        let steps: usize = manifest.batches.iter().map(|b| b.steps.len()).sum();
        assert_eq!(steps, 3 + 3 + 3 + 2, "every step of every run");
        assert!(
            manifest
                .batches
                .iter()
                .flat_map(|b| &b.runs)
                .all(|r| r.class == Class::New)
        );
        assert_eq!(manifest.unchanged, 0);
        let on_disk: Manifest = serde_json::from_str(
            &std::fs::read_to_string(tree.path("bundle/manifest.json")).expect("manifest.json"),
        )
        .expect("parses");
        assert_eq!(on_disk, manifest);
    }

    #[test]
    fn batches_hold_one_app_and_one_surface() {
        let tree = tree();
        let manifest = make(&tree, None, &[tree.path("screens")], &all_new).expect("built");
        let keys: Vec<(App, &str)> = manifest
            .batches
            .iter()
            .map(|b| (b.app, b.surface.as_str()))
            .collect();
        assert_eq!(
            keys,
            [
                (App::Focus, "list"),
                (App::Focus, "screens"),
                (App::Terminal, "list")
            ]
        );
        for batch in &manifest.batches {
            assert!(batch.steps.iter().all(|s| s.app == batch.app));
            assert!(
                batch
                    .runs
                    .iter()
                    .all(|r| batch.storyboards.contains(&r.storyboard)),
                "{batch:?}"
            );
        }
    }

    #[test]
    fn a_step_is_cited_by_storyboard_step_app_variant_and_frame() {
        let tree = tree();
        let manifest = make(&tree, None, &[tree.path("screens")], &all_new).expect("built");
        let dark = manifest
            .batches
            .iter()
            .flat_map(|b| &b.steps)
            .find(|s| s.variant == "scheme=dark" && s.step == "2")
            .expect("the dark variant's step 2");
        assert_eq!(dark.storyboard, "archive-walks-down");
        assert_eq!(dark.app, App::Focus);
        assert_eq!(
            dark.frame,
            "runs/focus/archive-walks-down/scheme=dark/02.outlined.png"
        );
        assert!(
            tree.path("bundle").join(&dark.frame).exists(),
            "the frame path resolves through the runs symlink"
        );
    }

    #[test]
    fn a_batch_holds_at_most_sixty_frames_and_a_big_run_is_split() {
        let tree = tree();
        write(
            &tree.path("runs"),
            &run("archive-walks-down", App::Focus, &[("width", "wide")], 130),
        );
        let manifest = make(&tree, None, &[tree.path("screens")], &all_new).expect("built");
        let list: Vec<&Batch> = manifest
            .batches
            .iter()
            .filter(|b| b.app == App::Focus && b.surface == "list")
            .collect();
        assert!(list.len() >= 3, "{} batches", list.len());
        assert!(list.iter().all(|b| b.steps.len() <= MAX_FRAMES_PER_BATCH));
        let total: usize = list.iter().map(|b| b.steps.len()).sum();
        assert_eq!(total, 3 + 3 + 130, "no step lost in the split");
    }

    #[test]
    fn only_the_classified_steps_are_listed_and_unchanged_runs_are_counted() {
        let tree = tree();
        let classify = |strip: &Filmstrip| match strip.run.storyboard.name.as_str() {
            "open-settings" => Classification {
                class: Class::Unchanged,
                changed_steps: None,
            },
            _ if strip.run.app == App::Terminal => Classification {
                class: Class::Changed,
                changed_steps: Some(BTreeSet::from([2])),
            },
            _ => all_new(strip),
        };
        let manifest = make(&tree, None, &[tree.path("screens")], &classify).expect("built");
        assert_eq!(manifest.unchanged, 1);
        assert!(
            manifest
                .batches
                .iter()
                .flat_map(|b| &b.runs)
                .all(|r| r.storyboard != "open-settings"),
            "unchanged runs are not listed"
        );
        let terminal: Vec<&str> = manifest
            .batches
            .iter()
            .filter(|b| b.app == App::Terminal)
            .flat_map(|b| &b.steps)
            .map(|s| s.step.as_str())
            .collect();
        assert_eq!(terminal, ["2"]);
    }

    #[test]
    fn design_screens_are_copied_only_when_a_storyboard_names_them() {
        let tree = tree();
        let manifest = make(&tree, None, &[tree.path("screens")], &all_new).expect("built");
        let copied = |name: &str| {
            tree.path("bundle/design")
                .join(format!("{name}.png"))
                .exists()
        };
        assert!(copied("01-inbox-reading"), "the storyboard's design");
        assert!(copied("step-screen"), "a step's design");
        assert!(!copied("unnamed-extra"), "nothing else is copied");
        assert_eq!(manifest.design, ["01-inbox-reading", "step-screen"]);
        assert!(manifest.design_missing.is_empty());
    }

    #[test]
    fn a_design_directory_under_postio_focus_design_is_refused() {
        let tree = tree();
        let forbidden = tree.path("Design/postio-focus-design/screens");
        std::fs::create_dir_all(&forbidden).expect("dir");
        std::fs::write(forbidden.join("01-inbox-reading.png"), b"png").expect("png");
        let error =
            make(&tree, None, std::slice::from_ref(&forbidden), &all_new).expect_err("refused");
        assert!(matches!(error, BundleError::ForbiddenDesign(_)), "{error}");
        assert!(
            !tree.path("bundle/design/01-inbox-reading.png").exists(),
            "nothing was copied"
        );
    }

    #[test]
    fn a_symlink_into_the_forbidden_directory_is_refused_too() {
        let tree = tree();
        let forbidden = tree.path("Design/postio-focus-design");
        std::fs::create_dir_all(&forbidden).expect("dir");
        let link = tree.path("innocent");
        std::os::unix::fs::symlink(&forbidden, &link).expect("link");
        let error = make(&tree, None, &[link], &all_new).expect_err("refused");
        assert!(matches!(error, BundleError::ForbiddenDesign(_)), "{error}");
    }

    #[test]
    fn a_screen_no_directory_holds_is_reported_missing_not_invented() {
        let tree = tree();
        let manifest = make(&tree, None, &[], &all_new).expect("built");
        assert!(manifest.design.is_empty());
        assert_eq!(manifest.design_missing, ["01-inbox-reading", "step-screen"]);
    }

    #[test]
    fn the_acceptance_is_copied_and_runs_and_base_are_linked() {
        let tree = tree();
        let base = tree.path("base");
        write(&base, &run("archive-walks-down", App::Focus, &[], 3));
        let manifest = make(&tree, Some(&base), &[tree.path("screens")], &all_new).expect("built");
        assert_eq!(manifest.base.as_deref(), Some("abc123"));
        assert_eq!(
            std::fs::read_to_string(tree.path("bundle/acceptance.md")).expect("acceptance"),
            "the issue's acceptance"
        );
        assert!(
            tree.path("bundle/runs/focus/archive-walks-down/default/run.json")
                .exists()
        );
        assert!(
            tree.path("bundle/base/focus/archive-walks-down/default/run.json")
                .exists()
        );
    }
}
