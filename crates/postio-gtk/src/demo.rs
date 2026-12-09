//! The demo store and window `shot` and the storyboard runner share: a real `FocusWindow` over a
//! migrated, seeded store, started and adopted as the app starts it.
//! Behind the `demo` feature, which turns on `postio-storage/test-support`: that code must not
//! reach a normal build.

pub mod storyboard;

pub use postio_demo::*;

use gtk::prelude::*;
use postio_model::AccountId;
use postio_storage::{BlobStore, Store};

use crate::startup::Session;
use crate::window::FocusWindow;

/// `block_on` polls on this thread, where GTK lives; `multi_thread` because the store's reads from
/// a synchronous callback reach for `block_in_place`.
pub fn on_runtime<T>(future: impl std::future::Future<Output = T>) -> T {
    use std::sync::OnceLock;
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("a runtime for the demo")
        })
        .block_on(future)
}

pub struct Started {
    pub window: FocusWindow,
    pub session: Session,
    pub sink: postio_core::bridge::EventSink,
    pub account: AccountId,
    pub store: Store,
    _blobs: tempfile::TempDir,
    kept: Vec<tempfile::TempDir>,
}

impl Started {
    pub fn keep(&mut self, dir: tempfile::TempDir) {
        self.kept.push(dir);
    }

    pub fn finish(self) {
        self.window.destroy();
        self.session.stop();
    }
}

/// `config` is the TOML the window runs under, written to `config_path` first: Settings shows the
/// file it writes, and writes to it.
pub fn start(
    database: Store,
    account: AccountId,
    config: &str,
    config_path: &std::path::Path,
    size: (i32, i32),
    seed: postio_demo::Seed,
) -> Result<Started, String> {
    if let Some(parent) = config_path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| format!("no config folder: {error}"))?;
    }
    std::fs::write(config_path, config).map_err(|error| format!("no config: {error}"))?;
    let config = postio_config::Config::from_toml_str(config)
        .map_err(|error| format!("the demo's config: {error}"))?;
    let blobs_dir = tempfile::tempdir().map_err(|error| format!("no scratch: {error}"))?;
    let blobs = BlobStore::open(
        blobs_dir.path().to_path_buf(),
        &postio_storage::test_support::blob_keys(),
    )
    .map_err(|error| format!("no blob store: {error}"))?;
    postio_demo::store_blobs_for(seed, &blobs)
        .map_err(|error| format!("no seed files: {error}"))?;
    let store = database.clone();
    let files = blobs.clone();
    let sink = std::rc::Rc::new(std::cell::RefCell::new(None));
    let host = postio_host::Host::start(database, blobs, {
        let sink = std::rc::Rc::clone(&sink);
        move |mut wiring| {
            sink.replace(Some(wiring.events.clone()));
            // Download and attach answers from here: a storyboard must not
            // reach the network (spec 014 US8).
            wiring.images = std::sync::Arc::new(DemoImages);
            wiring
        }
    })
    .map_err(|error| format!("the host did not start: {error}"))?;
    let sink = sink.take().ok_or("the host kept its events to itself")?;
    // Index every body and file before the first frame: left to the idle passes, a word was found
    // or not by how far they had got, and a count grew between frames of one storyboard. Run on the
    // host's runtime and waited for here: the runner calls this from inside another, where a
    // `block_on` may not run.
    let (indexed, done) = std::sync::mpsc::channel();
    host.runtime().spawn({
        let store = store.clone();
        async move {
            let result = async {
                let connection = store.connect().await?;
                postio_storage::repository::SettingsRepository::new(&connection)
                    .set("catch_up_mark", "2026-01-01T00:00:00Z")
                    .await?;
                postio_session::index_local_bodies(&store).await?;
                postio_session::index_local_attachments(&store, &files).await
            }
            .await
            .map_err(|error| error.to_string());
            let _ = indexed.send(result);
        }
    });
    done.recv()
        .map_err(|_| "the demo's index never answered".to_owned())?
        .map_err(|error| format!("the demo's mail was not indexed: {error}"))?;
    let window = FocusWindow::new(None);
    window.set_default_size(size.0, size.1);
    window.present();
    host.read_config_at(config_path.to_path_buf());
    crate::startup::use_model_transport(std::sync::Arc::new(scripted_model()));
    let session = crate::startup::adopt_at(&window, host, &config, Some(config_path));
    Ok(Started {
        window,
        session,
        sink,
        account,
        store,
        _blobs: blobs_dir,
        kept: Vec::new(),
    })
}

pub const DEMO_MODEL: &str = "\n[focus.model]\nendpoint = \"http://127.0.0.1:1/v1\"\nmodel = \"demo\"\n\
needs_action = false\ndigest_summary = false\nlike_this = false\nvision = true\n";

fn opening_of(text: &str) -> String {
    text.split_inclusive(['.', '?'])
        .next()
        .unwrap_or(text)
        .trim()
        .to_owned()
}

static MEANING_HELD: (std::sync::Mutex<bool>, std::sync::Condvar) =
    (std::sync::Mutex::new(false), std::sync::Condvar::new());

/// The demo's query embedder answers only once released, so a storyboard films the words first.
pub fn hold_meaning() {
    *MEANING_HELD.0.lock().expect("never poisoned") = true;
}

pub fn release_meaning() {
    *MEANING_HELD.0.lock().expect("never poisoned") = false;
    MEANING_HELD.1.notify_all();
}

fn scripted_model() -> postio_ai::fake::FakeRuntime {
    use postio_ai::fake::{FakeRuntime, Reply};
    FakeRuntime::new(|request| {
        if request.path.ends_with("/embeddings") {
            let held = MEANING_HELD.0.lock().expect("never poisoned");
            drop(
                MEANING_HELD
                    .1
                    .wait_while(held, |held| *held)
                    .expect("never poisoned"),
            );
            let words = request.body["input"].as_str().unwrap_or_default();
            return Reply::Embedding(postio_demo::meaning_of_words(words));
        }
        let data = request.data();
        let data = data.strip_prefix("<<<").map_or(data, |fenced| {
            let inside = fenced.split_once('\n').map_or("", |(_, rest)| rest);
            inside.rsplit_once('\n').map_or(inside, |(body, _)| body)
        });
        if let Some(words) = data
            .strip_prefix("Words: ")
            .and_then(|rest| rest.lines().next())
        {
            let query = if words.contains("missed") {
                "is:unread"
            } else {
                ""
            };
            return Reply::content(serde_json::json!({ "query": query }).to_string());
        }
        let asking = data.starts_with("Question: ");
        let blocks: Vec<(usize, &str)> = data
            .split("\n\n[")
            .filter_map(|block| {
                let block = block.trim_start_matches('[');
                let (number, rest) = block.split_once("] From:")?;
                let (_, text) = rest.split_once('\n')?;
                Some((number.trim().parse().ok()?, text.trim()))
            })
            .collect();
        let (Some(&(first, opening)), Some(&(newest, last))) = (blocks.first(), blocks.last())
        else {
            return Reply::Status(400);
        };
        if asking {
            let (cited, text) = blocks
                .iter()
                .copied()
                .find(|(_, text)| text.contains("Atlas"))
                .unwrap_or((first, opening));
            return Reply::content(
                serde_json::json!({ "statements": [
                    { "kind": "context", "statement": "The memo attaches the budget.", "message": cited, "passage": opening_of(text) },
                ] })
                .to_string(),
            );
        }
        let sentence = |text: &str| -> String {
            let body = text.trim_end();
            let from = body[..body.len().saturating_sub(1)]
                .rfind(['.', '?'])
                .map_or(0, |at| at + 1);
            body[from..].trim().to_owned()
        };
        let opening = opening
            .split_inclusive(['.', '?'])
            .next()
            .unwrap_or(opening)
            .trim()
            .to_owned();
        let asked = sentence(last);
        Reply::content(
            serde_json::json!({ "statements": [
                { "kind": "context", "statement": "The thread opens with the draft.", "message": first, "passage": opening },
                { "kind": "asked_of_you", "statement": "The newest message has a question for you.", "message": newest, "passage": asked },
            ] })
            .to_string(),
        )
    })
}

/// What the demo's Download and attach answers with: a bar chart large enough to see in a
/// storyboard frame.
const DEMO_PICTURE: &[u8] = include_bytes!("../data/demo-chart.png");

/// The one address a storyboard can fail on: it is never dialled either.
pub const DEMO_UNREACHABLE_HOST: &str = "unreachable.example";

#[derive(Debug)]
struct DemoImages;

impl postio_session::attaching::Fetcher for DemoImages {
    fn get(
        &self,
        href: &postio_body::WebHref,
    ) -> Result<postio_session::attaching::Download, postio_session::attaching::FetchError> {
        if href.as_str().contains(DEMO_UNREACHABLE_HOST) {
            return Err(postio_session::attaching::FetchError::Unreachable(
                "it did not answer".to_owned(),
            ));
        }
        postio_session::attaching::LocalImage(DEMO_PICTURE.to_vec()).get(href)
    }
}

#[cfg(test)]
mod tests {
    use gtk::prelude::*;

    #[test]
    fn the_demo_picture_is_large_enough_to_see() {
        let texture =
            gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from_static(super::DEMO_PICTURE))
                .expect("the demo picture decodes");
        assert!(
            texture.width() >= 200 && texture.height() >= 100,
            "a reviewer cannot see a {}x{} picture in a frame",
            texture.width(),
            texture.height()
        );
    }
}
