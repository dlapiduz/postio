use postio_client::protocol::Resp;
use postio_model::MessageId;
use postio_storage::repository::MessageRepository;

use crate::Inner;

fn translator(inner: &Inner) -> Option<std::sync::Arc<dyn postio_ai::Translator>> {
    let focus = inner.focus.lock().expect("never poisoned");
    focus.as_ref()?.translator.clone()
}

pub(crate) fn can_translate(inner: &Inner) -> bool {
    translator(inner).is_some()
}

/// The translator blocks, so it runs off the runtime's threads.
pub(crate) async fn translate_message(inner: &Inner, message: MessageId, target: String) -> Resp {
    let Some(translator) = translator(inner) else {
        return Resp::Translation(None);
    };
    let Ok(connection) = inner.wiring.database.read().await else {
        return Resp::Translation(None);
    };
    let stored = MessageRepository::new(&connection)
        .body(message)
        .await
        .ok()
        .flatten();
    drop(connection);
    let words = stored.and_then(|stored| {
        stored
            .text
            .filter(|text| !text.trim().is_empty())
            .or_else(|| Some(postio_body::parse(&stored.html?).to_search_text()))
            .filter(|text| !text.trim().is_empty())
    });
    let Some(words) = words else {
        return Resp::Translation(None);
    };
    let done = tokio::task::spawn_blocking(move || {
        postio_ai::translate(translator.as_ref(), &words, &target)
    })
    .await;
    Resp::Translation(Some(done.unwrap_or(Err(postio_ai::Untranslated::Failed))))
}
