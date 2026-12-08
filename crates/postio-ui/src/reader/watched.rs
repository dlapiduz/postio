pub const DISMISS: &str = "Dismiss warning";

pub fn said(sentence: &str) -> String {
    format!("\u{201c}{sentence}\u{201d} Be careful.")
}

/// The model's sentence is the message's own, and the line says only what it saw: it warns, and
/// is never an all-clear when absent.
pub fn banner(sentence: &str, key: Option<String>) -> crate::thread_bar::BannerView {
    crate::thread_bar::BannerView {
        text: said(sentence),
        action: DISMISS.to_owned(),
        key,
    }
}
