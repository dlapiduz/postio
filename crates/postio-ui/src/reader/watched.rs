pub const DISMISS: &str = "Dismiss";

/// The model's sentence is the message's own, and the line says only what it saw: it warns, and
/// is never an all-clear when absent.
pub fn banner(sentence: &str) -> crate::thread_bar::BannerView {
    crate::thread_bar::BannerView {
        text: format!("This message asks: \u{201c}{sentence}\u{201d} Be careful."),
        action: DISMISS.to_owned(),
        key: None,
    }
}
