use std::sync::Arc;

use postio_model::AccountId;
use serde_json::Value;

use crate::client::{AiError, Image, Model, Question};
use crate::schema::{Field, Kind, Schema};
use crate::summary::plain;

#[derive(Debug, Clone)]
pub struct ImageDescriber {
    client: Arc<dyn Model>,
}

impl ImageDescriber {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    pub fn takes_images(&self) -> bool {
        self.client.takes_images()
    }

    /// Only an attachment already on this machine is ever given here (FR-070). A model that takes
    /// no images declines without being asked.
    pub fn describe(
        &self,
        image: Image<'_>,
        account: Option<AccountId>,
    ) -> Result<String, AiError> {
        if !self.client.takes_images() {
            return Err(AiError::Declined);
        }
        let answer = self.client.ask(&Question {
            schema: &SCHEMA,
            instructions: ASKED,
            data: "The image is attached.",
            account,
            image: Some(image),
        })?;
        let text = answer
            .get("description")
            .and_then(Value::as_str)
            .map(plain)
            .unwrap_or_default();
        if text.is_empty() {
            return Err(AiError::Declined);
        }
        Ok(text)
    }
}

const SCHEMA: Schema = Schema {
    name: "describe_image",
    fields: &[Field {
        name: "description",
        kind: Kind::Text { max: 300 },
    }],
};

const ASKED: &str = "Describe the attached image in one or two plain sentences for someone who \
    cannot see it: what it shows, and any words that are written in it. Say nothing the image \
    does not show. Use no links, markup or formatting.";

#[cfg(test)]
mod tests {
    use postio_config::ModelEndpoint;

    use super::*;
    use crate::Client;
    use crate::fake::{FakeRuntime, FakeSystemModel, Reply};

    const PNG: &[u8] = b"\x89PNGfake";

    fn runtime_client(runtime: &FakeRuntime, images: bool) -> Arc<dyn Model> {
        Arc::new(
            Client::new(
                ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
                "a-vision-model",
            )
            .with_transport(Arc::new(runtime.clone()))
            .with_images(images),
        )
    }

    fn image() -> Image<'static> {
        Image {
            mime: "image/png",
            bytes: PNG,
        }
    }

    #[test]
    fn a_runtime_that_takes_images_is_sent_the_attachment_as_image_content() {
        let runtime = FakeRuntime::always(Reply::content(
            r#"{"description":"A <b>harbor</b>\nat dawn."}"#,
        ));
        let said = ImageDescriber::new(runtime_client(&runtime, true))
            .describe(image(), None)
            .expect("a description");
        assert_eq!(
            said, "A <b>harbor</b> at dawn.",
            "plain characters, one line"
        );

        let requests = runtime.requests();
        let user = &requests[0].body["messages"][1]["content"];
        assert_eq!(user[0]["type"], "text");
        assert_eq!(user[1]["type"], "image_url");
        let url = user[1]["image_url"]["url"].as_str().expect("a data url");
        assert!(url.starts_with("data:image/png;base64,"), "{url}");
        assert!(!url.contains("http"), "never a remote address: {url}");
        assert_eq!(
            requests[0].body["response_format"]["json_schema"]["name"],
            "describe_image"
        );
    }

    #[test]
    fn a_model_that_takes_no_images_is_never_asked_and_nothing_connects() {
        let runtime = FakeRuntime::always(Reply::content(r#"{"description":"x"}"#));
        let described =
            ImageDescriber::new(runtime_client(&runtime, false)).describe(image(), None);
        assert_eq!(described, Err(AiError::Declined));
        assert_eq!(runtime.connections(), 0);
    }

    #[test]
    fn the_system_model_is_handed_the_image_through_its_own_seam() {
        let fake = FakeSystemModel::always(Ok(r#"{"description":"A receipt."}"#.to_owned()))
            .taking_images(true);
        let said = ImageDescriber::new(Arc::new(crate::System::new(Arc::new(fake.clone()))))
            .describe(image(), None)
            .expect("a description");
        assert_eq!(said, "A receipt.");
        assert_eq!(
            fake.asks()[0].image,
            Some(("image/png".to_owned(), PNG.len()))
        );

        let blind = FakeSystemModel::always(Ok(r#"{"description":"x"}"#.to_owned()));
        assert_eq!(
            ImageDescriber::new(Arc::new(crate::System::new(Arc::new(blind.clone()))))
                .describe(image(), None),
            Err(AiError::Declined)
        );
        assert!(blind.asks().is_empty());
    }
}
