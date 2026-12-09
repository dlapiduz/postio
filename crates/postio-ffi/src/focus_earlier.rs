use crate::Session;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EarlierRowFfi {
    pub message: i64,
    pub line: String,
    /// Opens this row's conversation when handed to `focus_open_link`, so the controller knows
    /// which message a verb is then about.
    pub link: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EarlierFfi {
    pub heading: String,
    pub rows: Vec<EarlierRowFfi>,
}

#[uniffi::export]
impl Session {
    /// Other conversations about what `message` is about, newest first, or `None` when nothing is
    /// near or meaning is switched off: the section is then not drawn. Scans the store, so it is
    /// asked apart from the reading and the body never waits on it.
    #[uniffi::method(name = "earlierAbout")]
    pub async fn earlier_about(&self, message: i64) -> Option<EarlierFfi> {
        let client = self.client()?;
        let found = client
            .earlier_about(postio_model::MessageId::new(message))
            .await
            .ok()?;
        let view = postio_ui::earlier::view(&found, postio_ui::clock::now())?;
        Some(EarlierFfi {
            heading: view.heading.to_owned(),
            rows: view
                .rows
                .iter()
                .map(|row| EarlierRowFfi {
                    message: row.message.get(),
                    line: row.line(),
                    link: postio_ui::links::message_uri(row.message),
                })
                .collect(),
        })
    }
}
