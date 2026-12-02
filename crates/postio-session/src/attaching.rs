//! Putting a file on a draft (#1269): bytes into the blob store first, then the row, so a draft
//! never names a missing blob.
//! The MIME type is handed in because sniffing is a platform service; the caller falls back to
//! `application/octet-stream`.

use std::path::Path;

use postio_model::attachment::Attachment;
use postio_model::ids::MessageId;
use postio_storage::BlobStore;

/// The largest file this will attach: a guard against dragging a disk image into the store,
/// refusing before the bytes are copied.
pub const LARGEST_ATTACHMENT: u64 = 100 * 1024 * 1024;

/// Copy `path` into the blob store and describe it as an attachment, with `MessageId::UNASSIGNED`
/// until the draft is sent.
pub fn attach_file(blobs: &BlobStore, path: &Path, mime_type: &str) -> Result<Attachment, String> {
    let size = std::fs::metadata(path)
        // The path stays out of the message: error strings get pasted into bug reports.
        .map_err(|error| format!("That file could not be read: {error}"))?
        .len();
    if size > LARGEST_ATTACHMENT {
        return Err(format!(
            "That file is {} and Postio will not attach anything over {}.",
            postio_ui::format::human_size(size),
            postio_ui::format::human_size(LARGEST_ATTACHMENT)
        ));
    }

    let file = std::fs::File::open(path)
        .map_err(|error| format!("That file could not be opened: {error}"))?;
    let blob_id = blobs
        .put_reader(file)
        .map_err(|error| format!("The attachment could not be stored: {error}"))?;

    let mut attachment = Attachment::new(MessageId::UNASSIGNED, mime_type.to_owned(), size);
    attachment.filename = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    attachment.blob_id = Some(blob_id);
    Ok(attachment)
}

const UNNAMED_IMAGE: &str = "inline-image";

const NOT_AN_IMAGE: &str = "That file is not an image. Use Attach file to send it alongside.";

/// Store `bytes` as a picture in the body rather than a file beside it (#1571).
///
/// The `Content-ID` is the blob's digest at the reserved `postio.invalid`, so one rule serves every
/// frontend and the same picture twice is one part. A non-image `mime_type` is refused.
pub fn inline_image(
    blobs: &BlobStore,
    bytes: &[u8],
    mime_type: &str,
) -> Result<Attachment, String> {
    if !mime_type.starts_with("image/") {
        return Err(NOT_AN_IMAGE.to_owned());
    }
    let size = bytes.len() as u64;
    if size > LARGEST_ATTACHMENT {
        return Err(format!(
            "That image is {} and Postio will not attach anything over {}.",
            postio_ui::format::human_size(size),
            postio_ui::format::human_size(LARGEST_ATTACHMENT)
        ));
    }
    let blob_id = blobs
        .put(bytes)
        .map_err(|error| format!("The image could not be stored: {error}"))?;

    let extension = mime_type.strip_prefix("image/").unwrap_or("png");
    let mut attachment = Attachment::new(MessageId::UNASSIGNED, mime_type.to_owned(), size);
    attachment.filename = Some(format!("{UNNAMED_IMAGE}.{extension}"));
    attachment.disposition = postio_model::attachment::Disposition::Inline;
    attachment.content_id = Some(format!("{}@postio.invalid", blob_id.as_str()));
    attachment.blob_id = Some(blob_id);
    Ok(attachment)
}

// ---------------------------------------------------------------------------
// Remote images: Download and attach (spec 014 D7, `contracts/remote-image.md`)
// ---------------------------------------------------------------------------

/// The largest picture Download and attach takes. Larger is not meant to be
/// inline, and the attachment path already warns about large files.
pub const REMOTE_IMAGE_LIMIT: usize = 10 * 1024 * 1024;

/// How long one download may take, connection to last byte.
pub const REMOTE_IMAGE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// Why a fetcher came back without a picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// It could not be reached: DNS, the connection, TLS, the time limit,
    /// a status of 400 or more. The reason is a few words, never the address.
    Unreachable(String),
    /// Over [`REMOTE_IMAGE_LIMIT`], declared or streamed.
    TooLarge,
    /// Not a PNG, JPEG, GIF or WebP by its own bytes.
    NotAnImage,
}

/// What one download brought back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    /// The body, unchecked: [`fetch_remote_image`] decides whether it is a picture.
    pub bytes: Vec<u8>,
    /// The file name the server gave in `Content-Disposition`, unsanitised.
    pub filename: Option<String>,
}

/// What makes the one request a press makes.
///
/// A trait so the privacy rule is testable: a counting fake stands in, and
/// no case reaches the network. The production one is [`HttpFetcher`].
pub trait Fetcher: Send + Sync {
    /// One GET of `href`, within the limits, or why not.
    fn get(&self, href: &postio_body::WebHref) -> Result<Download, FetchError>;
}

/// The production [`Fetcher`]: Pimalaya's `io-http`, through the reader's
/// remote-image fetch -- one plain GET with no cookie, credential or
/// `Referer` and a `User-Agent` that says nothing about who, at most three
/// redirects, http and https only.
#[derive(Clone, Copy, Debug, Default)]
pub struct HttpFetcher;

impl Fetcher for HttpFetcher {
    fn get(&self, href: &postio_body::WebHref) -> Result<Download, FetchError> {
        use postio_runtime::remote_images::{Failure, Fetched, fetch_download};
        let url = url::Url::parse(href.as_str())
            .map_err(|_| FetchError::Unreachable("the address does not parse".to_owned()))?;
        let (fetched, disposition) = fetch_download(&url, REMOTE_IMAGE_TIMEOUT, REMOTE_IMAGE_LIMIT);
        match fetched {
            Fetched::Image(bytes) => Ok(Download {
                bytes: bytes.to_vec(),
                filename: disposition.as_deref().and_then(disposition_filename),
            }),
            Fetched::Failed(Failure::TooLarge) => Err(FetchError::TooLarge),
            Fetched::Failed(Failure::NotAnImage) => Err(FetchError::NotAnImage),
            Fetched::Failed(failure) => Err(FetchError::Unreachable(match failure {
                Failure::Status(status) => format!("it answered {status}"),
                Failure::TimedOut => "it took too long".to_owned(),
                Failure::TooManyRedirects => "it redirected too often".to_owned(),
                Failure::NotHttp => "it redirected away from the web".to_owned(),
                _ => "the connection failed".to_owned(),
            })),
        }
    }
}

/// A [`Fetcher`] that answers every request with the same picture and
/// never dials: for a demo, whose storyboards must not reach the network.
#[derive(Clone, Debug)]
pub struct LocalImage(pub Vec<u8>);

impl Fetcher for LocalImage {
    fn get(&self, _href: &postio_body::WebHref) -> Result<Download, FetchError> {
        Ok(Download {
            bytes: self.0.clone(),
            filename: None,
        })
    }
}

/// Why Download and attach left the image as a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchRefusal {
    /// It could not be reached, and why, in a few words.
    Unreachable {
        /// The few words.
        reason: String,
    },
    /// Over [`REMOTE_IMAGE_LIMIT`].
    TooLarge,
    /// Not a picture: a page, an SVG, anything but PNG, JPEG, GIF or WebP.
    NotAnImage,
    /// The session knows it is offline, so no request was made.
    Offline,
}

/// Download `href` once and attach it as an inline image: the one network
/// gesture the composer has, made only by the `attach_remote_image` press
/// (spec 014 FR-031). Nothing is retried or queued, and offline nothing is
/// requested at all.
///
/// POSTIO-CONSENT: the only caller is that command's handler, which
/// `scripts/checks/check-remote-image-fetch-site.py` holds. The log line
/// carries the outcome and the byte count, never the address.
pub fn fetch_remote_image(
    fetcher: &dyn Fetcher,
    blobs: &BlobStore,
    draft: postio_model::DraftId,
    href: &postio_body::WebHref,
    online: bool,
) -> Result<Attachment, FetchRefusal> {
    let draft = draft.get();
    if !online {
        tracing::info!(
            draft,
            outcome = "offline",
            bytes = 0,
            "remote image not fetched"
        );
        return Err(FetchRefusal::Offline);
    }
    let outcome = match fetcher.get(href) {
        Ok(download) if download.bytes.len() > REMOTE_IMAGE_LIMIT => Err(FetchRefusal::TooLarge),
        Ok(download) => match image_mime(&download.bytes) {
            Some(mime_type) => inline_image(blobs, &download.bytes, mime_type)
                .map(|mut attachment| {
                    attachment.filename =
                        Some(download_name(download.filename.as_deref(), href, mime_type));
                    attachment
                })
                .map_err(|reason| FetchRefusal::Unreachable { reason }),
            None => Err(FetchRefusal::NotAnImage),
        },
        Err(FetchError::TooLarge) => Err(FetchRefusal::TooLarge),
        Err(FetchError::NotAnImage) => Err(FetchRefusal::NotAnImage),
        Err(FetchError::Unreachable(reason)) => Err(FetchRefusal::Unreachable { reason }),
    };
    match &outcome {
        Ok(attachment) => {
            tracing::info!(
                outcome = "attached",
                bytes = attachment.size,
                "remote image fetched"
            );
        }
        Err(refusal) => {
            tracing::info!(
                draft,
                outcome = refusal_word(refusal),
                bytes = 0,
                "remote image refused"
            );
        }
    }
    outcome
}

fn refusal_word(refusal: &FetchRefusal) -> &'static str {
    match refusal {
        FetchRefusal::Unreachable { .. } => "unreachable",
        FetchRefusal::TooLarge => "too_large",
        FetchRefusal::NotAnImage => "not_an_image",
        FetchRefusal::Offline => "offline",
    }
}

/// The server's name, else the address's last segment, made safe to save as a file, with the
/// extension the bytes call for: a receiver opens a file by its extension.
fn download_name(server: Option<&str>, href: &postio_body::WebHref, mime_type: &str) -> String {
    let extension = mime_type.strip_prefix("image/").unwrap_or("png");
    let extension = if extension == "jpeg" {
        "jpg"
    } else {
        extension
    };
    let from_address = || {
        let url = url::Url::parse(href.as_str()).ok()?;
        let segment = url
            .path_segments()?
            .rev()
            .find(|segment| !segment.is_empty())?;
        Some(percent_decoded(segment))
    };
    let stem_and_extension = server
        .map(safe_file_name)
        .filter(|name| !name.is_empty())
        .or_else(|| from_address().map(|name| safe_file_name(&name)))
        .filter(|name| !name.is_empty());
    let Some(name) = stem_and_extension else {
        return format!("{UNNAMED_IMAGE}.{extension}");
    };
    let (stem, given) = match name.rsplit_once('.') {
        Some((stem, given)) if !stem.is_empty() => (stem, Some(given)),
        _ => (name.as_str(), None),
    };
    let fits = given.is_some_and(|given| {
        let given = given.to_ascii_lowercase();
        given == extension || (extension == "jpg" && given == "jpeg")
    });
    if fits {
        name.clone()
    } else {
        format!("{stem}.{extension}")
    }
}

/// The last path component, without control or reserved characters or leading and trailing dots,
/// so it can never name a place outside the folder it is saved into.
fn safe_file_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '-'
            } else {
                c
            }
        })
        .take(80)
        .collect();
    cleaned.trim().trim_matches('.').trim().to_owned()
}

/// `%XX` escapes decoded as UTF-8; a malformed escape stays as written.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let escaped = (bytes[at] == b'%')
            .then(|| bytes.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        match escaped {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The file name a `Content-Disposition` value gives, `filename*` (RFC 6266, UTF-8 only) before
/// `filename`, or `None` when it names none.
pub fn disposition_filename(header: &str) -> Option<String> {
    let mut plain = None;
    let mut extended = None;
    for (key, value) in disposition_parameters(header) {
        match key.to_ascii_lowercase().as_str() {
            "filename*" => {
                let mut parts = value.splitn(3, '\'');
                let (charset, _language, encoded) = (parts.next()?, parts.next(), parts.next());
                if let Some(encoded) = encoded.filter(|_| charset.eq_ignore_ascii_case("utf-8")) {
                    extended = Some(percent_decoded(encoded));
                }
            }
            "filename" => plain = Some(value),
            _ => {}
        }
    }
    extended.or(plain).filter(|name| !name.is_empty())
}

/// `key=value` pairs after the disposition type; a quoted value may hold `;` and `\"`.
fn disposition_parameters(header: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut rest = header.split_once(';').map_or("", |(_, rest)| rest);
    while let Some((key, after)) = rest.split_once('=') {
        let key = key.trim().trim_start_matches(';').trim().to_owned();
        let after = after.trim_start();
        let (value, remaining) = if let Some(quoted) = after.strip_prefix('"') {
            let mut value = String::new();
            let mut chars = quoted.char_indices();
            let mut end = quoted.len();
            while let Some((at, c)) = chars.next() {
                match c {
                    '\\' => value.extend(chars.next().map(|(_, next)| next)),
                    '"' => {
                        end = at + 1;
                        break;
                    }
                    c => value.push(c),
                }
            }
            (value, &quoted[end..])
        } else {
            let end = after.find(';').unwrap_or(after.len());
            (after[..end].trim().to_owned(), &after[end..])
        };
        pairs.push((key, value));
        rest = remaining.split_once(';').map_or("", |(_, rest)| rest);
    }
    pairs
}

/// A picture's type by its own bytes, or `None` for anything else.
fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    if !postio_runtime::remote_images::image_format(bytes) {
        return None;
    }
    Some(if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "image/jpeg"
    } else if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else {
        "image/webp"
    })
}
