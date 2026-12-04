use std::sync::Arc;

use postio_body::{Block, Document};
use postio_ui::editor::{markdown_edit, source};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MarkdownEditFfi {
    pub text: String,
    pub start_utf16: u32,
    pub end_utf16: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MarkdownClosedFfi {
    pub html: String,
    pub notice: Option<String>,
}

#[derive(uniffi::Object)]
pub struct MarkdownSource {
    before: Document,
    quotes: Vec<Block>,
    text: String,
}

#[uniffi::export]
impl MarkdownSource {
    #[uniffi::constructor]
    pub fn new(html: String) -> Arc<Self> {
        let before = postio_body::parse(&html);
        let opened = source::open(&before, None);
        Arc::new(MarkdownSource {
            before,
            quotes: opened.quotes,
            text: opened.text,
        })
    }

    pub fn text(&self) -> String {
        self.text.clone()
    }

    pub fn edit(
        &self,
        command: String,
        text: String,
        start_utf16: u32,
        end_utf16: u32,
    ) -> Option<MarkdownEditFfi> {
        let id = command.parse::<postio_core::CommandId>().ok()?;
        let selection = byte_at(&text, start_utf16)..byte_at(&text, end_utf16);
        let edit = markdown_edit::for_command(id, &text, selection)?;
        Some(MarkdownEditFfi {
            start_utf16: utf16_at(&edit.text, edit.selection.start),
            end_utf16: utf16_at(&edit.text, edit.selection.end),
            text: edit.text,
        })
    }

    pub fn close(&self, text: String) -> MarkdownClosedFfi {
        let returned = source::close(&text, &self.quotes, None);
        let document = source::kept(self.before.clone(), returned.document);
        MarkdownClosedFfi {
            html: document.editor_html(),
            notice: postio_ui::compose::narrowed_notice(returned.lost),
        }
    }
}
#[uniffi::export]
pub fn markdown_source_strip(key: String, narrow: bool) -> String {
    postio_ui::compose::source_strip(&key, narrow)
}
#[uniffi::export]
pub fn in_markdown_view_for_now(command: String, key: String) -> Option<String> {
    let id = command.parse::<postio_core::CommandId>().ok()?;
    Some(postio_ui::compose::in_markdown_view_for_now(
        postio_core::registry::get(id).title,
        &key,
    ))
}
#[uniffi::export]
pub fn markdown_quote_mark() -> String {
    source::QUOTE_LINE.to_string()
}

fn byte_at(text: &str, utf16: u32) -> usize {
    let mut counted = 0;
    for (at, c) in text.char_indices() {
        if counted >= utf16 as usize {
            return at;
        }
        counted += c.len_utf16();
    }
    text.len()
}

fn utf16_at(text: &str, byte: usize) -> u32 {
    text[..byte.min(text.len())].encode_utf16().count() as u32
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RemoteImageFfi {
    pub href: String,
    pub alt: String,
    pub host: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum RemoteAttachFfi {
    Attached {
        draft: i64,
        attachments: Vec<crate::AttachmentFfi>,
        content_id: String,
    },
    Refused {
        words: String,
    },
}

#[uniffi::export]
pub fn remote_images(html: String) -> Vec<RemoteImageFfi> {
    postio_body::parse(&html)
        .remote_images()
        .into_iter()
        .map(|(href, alt)| RemoteImageFfi {
            host: postio_ui::compose::remote_host(href.as_str()),
            href: href.as_str().to_owned(),
            alt,
        })
        .collect()
}

#[uniffi::export]
pub fn unlink_remote_image(html: String, href: String) -> String {
    let mut document = postio_body::parse(&html);
    if let Some(href) = postio_body::WebHref::parse(&href) {
        document.unlink_remote(&href);
    }
    document.editor_html()
}

#[uniffi::export]
pub fn remote_images_warning(count: u32, key: String) -> Option<String> {
    postio_ui::compose::remote_images_warning(count as usize, &key)
}

#[uniffi::export]
pub fn attach_remote_image_into(html: String, href: String, content_id: String) -> String {
    let mut document = postio_body::parse(&html);
    if let (Some(href), Some(content_id)) = (
        postio_body::WebHref::parse(&href),
        postio_body::ContentId::parse(&content_id),
    ) {
        document.attach_remote(&href, &content_id);
    }
    document.editor_html()
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RemoteImageWordsFfi {
    pub heading: String,
    pub download: String,
    pub downloading: String,
    pub none: String,
}

#[uniffi::export]
pub fn remote_image_words() -> RemoteImageWordsFfi {
    use postio_ui::compose;
    RemoteImageWordsFfi {
        heading: compose::NOT_ATTACHED_YET.to_owned(),
        download: compose::DOWNLOAD_AND_ATTACH.to_owned(),
        downloading: compose::DOWNLOADING.to_owned(),
        none: compose::NO_REMOTE_IMAGE.to_owned(),
    }
}
