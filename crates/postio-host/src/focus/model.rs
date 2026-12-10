//! The model `[focus.model]` names, as Focus's tasks reach it; never asked with the switch off.
//! One model is kept across batches, so one that is down is left alone (`postio_ai::RETRY_AFTER`).

use std::sync::{Arc, Mutex};

use postio_ai::{
    Client, Embedder, FilingModel, Model, NeedsActionModel, OrderReader, System, SystemEmbedder,
    SystemEmbedding, SystemModel, Transport,
};
use postio_config::{FocusConfig, ModelEndpoint, ModelFeature, ModelSource};
use postio_model::egress::EgressSink;

pub(crate) fn recorded_as(feature: ModelFeature) -> Option<&'static str> {
    match feature {
        ModelFeature::NeedsAction => Some("needs_action"),
        ModelFeature::Filing => Some("filing"),
        ModelFeature::TodayOrder => Some("today_order"),
        ModelFeature::FollowUps => Some("follow_ups"),
        ModelFeature::ScamWarnings => Some("scam_warnings"),
        ModelFeature::DigestSummary
        | ModelFeature::LikeThis
        | ModelFeature::TodayWhy
        | ModelFeature::Orders
        | ModelFeature::AttachmentSummary
        | ModelFeature::RulesFromWords
        | ModelFeature::EventFromProse
        | ModelFeature::ContactFromSignature
        | ModelFeature::ThreadSummary
        | ModelFeature::QuerySuggestion
        | ModelFeature::AskMail
        | ModelFeature::CatchUp
        | ModelFeature::ImageDescription
        | ModelFeature::Gist
        | ModelFeature::ReplySuggestion
        | ModelFeature::Rewrite
        | ModelFeature::ShortReplies
        | ModelFeature::CommandsFromWords
        | ModelFeature::ComposeSubject
        | ModelFeature::ComposeChecks => None,
    }
}

pub(crate) struct Models {
    last_sent: Arc<Mutex<Option<String>>>,
    transport: Option<Arc<dyn Transport>>,
    egress: Arc<dyn EgressSink>,
    client: Mutex<Option<(ModelEndpoint, String, Arc<Client>)>>,
    embedder: Mutex<Option<(ModelEndpoint, String, Arc<Client>)>>,
    system: Option<Arc<dyn SystemModel>>,
    system_embedding: Option<Arc<dyn SystemEmbedding>>,
    asked_of_system: Mutex<Option<Arc<System>>>,
}

impl std::fmt::Debug for Models {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Models").finish_non_exhaustive()
    }
}

impl Models {
    pub(crate) fn new(
        transport: Option<Arc<dyn Transport>>,
        egress: Arc<dyn EgressSink>,
        system: Option<Arc<dyn SystemModel>>,
        system_embedding: Option<Arc<dyn SystemEmbedding>>,
    ) -> Self {
        Self {
            last_sent: Arc::default(),
            transport,
            egress,
            client: Mutex::new(None),
            embedder: Mutex::new(None),
            system,
            system_embedding,
            asked_of_system: Mutex::new(None),
        }
    }

    pub(crate) fn last_sent(&self) -> Option<String> {
        self.last_sent.lock().expect("never poisoned").clone()
    }

    pub(crate) fn client(
        &self,
        config: &FocusConfig,
        feature: ModelFeature,
    ) -> Option<Arc<dyn Model>> {
        let asked = self.unrecorded(config, feature)?;
        Some(Arc::new(Recording {
            inner: asked,
            last_sent: Arc::clone(&self.last_sent),
        }))
    }

    fn unrecorded(&self, config: &FocusConfig, feature: ModelFeature) -> Option<Arc<dyn Model>> {
        let (endpoint, model) = match config.model_for(feature)? {
            ModelSource::Runtime { endpoint, model } => (endpoint, model),
            ModelSource::System => return self.system(feature),
        };
        let sees = config.vision();
        let mut kept = self.client.lock().expect("never poisoned");
        if let Some((kept_endpoint, kept_model, client)) = &*kept
            && *kept_endpoint == endpoint
            && kept_model == model
            && client.takes_images() == sees
        {
            return Some(Arc::clone(client) as Arc<dyn Model>);
        }
        let mut client = Client::new(endpoint.clone(), model)
            .with_egress(Arc::clone(&self.egress))
            .with_images(sees);
        if let Some(transport) = &self.transport {
            client = client.with_transport(Arc::clone(transport));
        }
        let client = Arc::new(client);
        *kept = Some((endpoint, model.to_owned(), Arc::clone(&client)));
        Some(client as Arc<dyn Model>)
    }

    pub(crate) fn embedder(&self, config: &FocusConfig) -> Option<Arc<dyn Embedder>> {
        let Some((endpoint, model)) = config.embedding() else {
            return self
                .system_embedding
                .as_ref()
                .filter(|_| matches!(config.embedding_source(), Some(ModelSource::System)))
                .map(|embedding| {
                    Arc::new(SystemEmbedder(Arc::clone(embedding))) as Arc<dyn Embedder>
                });
        };
        let mut kept = self.embedder.lock().expect("never poisoned");
        if let Some((kept_endpoint, kept_model, client)) = &*kept
            && *kept_endpoint == endpoint
            && kept_model == model
        {
            return Some(Arc::clone(client) as Arc<dyn Embedder>);
        }
        let mut client = Client::new(endpoint.clone(), model).with_egress(Arc::clone(&self.egress));
        if let Some(transport) = &self.transport {
            client = client.with_transport(Arc::clone(transport));
        }
        let client = Arc::new(client);
        *kept = Some((endpoint, model.to_owned(), Arc::clone(&client)));
        Some(client as Arc<dyn Embedder>)
    }

    fn system(&self, feature: ModelFeature) -> Option<Arc<dyn Model>> {
        let provided = self
            .system
            .as_ref()
            .filter(|system| system.is_available())?;
        // Marks land on mail nobody pointed at, so the path without the model stands until this
        // model has been measured against it on this system.
        if recorded_as(feature)
            .is_some_and(|row| !postio_ai::evaluation::passed(row, &provided.identity()))
        {
            return None;
        }
        let mut asked = self.asked_of_system.lock().expect("never poisoned");
        let system = asked.get_or_insert_with(|| {
            Arc::new(System::new(Arc::clone(provided)).with_egress(Arc::clone(&self.egress)))
        });
        Some(Arc::clone(system) as Arc<dyn Model>)
    }

    pub(crate) fn order_reader(&self, config: &FocusConfig) -> Option<Arc<OrderReader>> {
        self.client(config, ModelFeature::Orders)
            .map(|client| Arc::new(OrderReader::new(client)))
    }

    pub(crate) fn composing(
        &self,
        config: &FocusConfig,
        feature: ModelFeature,
    ) -> Option<Arc<postio_ai::Composing>> {
        self.client(config, feature)
            .map(|client| Arc::new(postio_ai::Composing::new(client)))
    }

    pub(crate) fn filing(&self, config: &FocusConfig) -> Option<Arc<FilingModel>> {
        self.client(config, ModelFeature::Filing)
            .map(|model| Arc::new(FilingModel::new(model)))
    }

    pub(crate) fn needs_action(&self, config: &FocusConfig) -> Option<Arc<NeedsActionModel>> {
        self.client(config, ModelFeature::NeedsAction)
            .map(|client| Arc::new(NeedsActionModel::new(client)))
    }
}

#[derive(Debug)]
struct Recording {
    inner: Arc<dyn Model>,
    last_sent: Arc<Mutex<Option<String>>>,
}

impl Model for Recording {
    fn ask(
        &self,
        question: &postio_ai::Question<'_>,
    ) -> Result<serde_json::Map<String, serde_json::Value>, postio_ai::AiError> {
        *self.last_sent.lock().expect("never poisoned") =
            Some(format!("{}\n\n{}", question.instructions, question.data));
        self.inner.ask(question)
    }

    fn takes_images(&self) -> bool {
        self.inner.takes_images()
    }
}

#[cfg(test)]
mod tests {
    use postio_ai::fake::FakeSystemModel;
    use postio_model::egress::EgressEvent;

    use super::*;

    struct Nowhere;

    impl EgressSink for Nowhere {
        fn record(&self, _: EgressEvent) {}
    }

    fn config(endpoint: &str) -> FocusConfig {
        postio_config::Config::from_toml_str(&format!(
            "[focus.model]\nendpoint = \"{endpoint}\"\nmodel = \"a-small-model\"\n\
             today_order = true\n"
        ))
        .expect("a config")
        .focus
    }

    #[test]
    fn only_the_system_model_needs_a_passing_record_to_order_needs_you() {
        let system: Arc<dyn SystemModel> = Arc::new(FakeSystemModel::always(Ok(String::new())));
        let models = Models::new(None, Arc::new(Nowhere), Some(system), None);

        let on_system = config("system");
        assert!(models.client(&on_system, ModelFeature::TodayWhy).is_some());
        assert!(
            models
                .client(&on_system, ModelFeature::TodayOrder)
                .is_none(),
            "no record for this system model"
        );
        assert!(
            models
                .client(
                    &config("http://127.0.0.1:11434/v1"),
                    ModelFeature::TodayOrder
                )
                .is_some(),
            "the person's own runtime is not gated by a record"
        );
    }

    fn models_with(system: Option<FakeSystemModel>) -> Models {
        Models::new(
            None,
            Arc::new(Nowhere),
            system.map(|system| Arc::new(system) as Arc<dyn SystemModel>),
            None,
        )
    }

    fn watching(endpoint: &str, switch: &str) -> FocusConfig {
        postio_config::Config::from_toml_str(&format!(
            "[focus.model]\nendpoint = \"{endpoint}\"\nmodel = \"a-small-model\"\n{switch}\n"
        ))
        .expect("a config")
        .focus
    }

    fn filing_on(endpoint: &str) -> FocusConfig {
        postio_config::Config::from_toml_str(&format!(
            "[focus.model]\nendpoint = \"{endpoint}\"\nmodel = \"a-small-model\"\n\
             needs_action = false\nfiling = true\n"
        ))
        .expect("a config")
        .focus
    }

    #[test]
    fn follow_ups_use_the_mac_s_model_only_with_a_passing_record() {
        use postio_config::ModelFeature::FollowUps;
        let models = models_with(Some(FakeSystemModel::always(Ok(String::new()))));
        assert!(
            models
                .client(&watching("system", "follow_ups = true"), FollowUps)
                .is_none(),
            "nothing is recorded for this Mac yet"
        );
    }

    #[test]
    fn follow_ups_use_the_person_s_runtime_when_its_switch_is_on() {
        use postio_config::ModelFeature::FollowUps;
        let models = models_with(None);
        let url = "http://127.0.0.1:11434/v1";
        assert!(
            models
                .client(&watching(url, "follow_ups = true"), FollowUps)
                .is_some()
        );
        assert!(
            models.client(&watching(url, ""), FollowUps).is_none(),
            "off until switched on"
        );
    }

    #[test]
    fn a_feature_that_marks_mail_has_a_record_name_and_one_that_writes_has_none() {
        use postio_config::ModelFeature::{
            DigestSummary, FollowUps, Gist, NeedsAction, ScamWarnings,
        };
        assert_eq!(recorded_as(NeedsAction), Some("needs_action"));
        assert_eq!(recorded_as(FollowUps), Some("follow_ups"));
        assert_eq!(recorded_as(ScamWarnings), Some("scam_warnings"));
        assert_eq!(recorded_as(DigestSummary), None);
        assert_eq!(recorded_as(Gist), None);
    }

    #[test]
    fn scam_warnings_use_the_mac_s_model_only_with_a_passing_record() {
        use postio_config::ModelFeature::ScamWarnings;
        let models = models_with(Some(FakeSystemModel::always(Ok(String::new()))));
        assert!(
            models
                .client(&watching("system", "scam_warnings = true"), ScamWarnings)
                .is_none(),
            "nothing is recorded for this Mac yet"
        );
    }

    #[test]
    fn scam_warnings_use_the_person_s_runtime_when_its_switch_is_on() {
        use postio_config::ModelFeature::ScamWarnings;
        let models = models_with(None);
        let url = "http://127.0.0.1:11434/v1";
        assert!(
            models
                .client(&watching(url, "scam_warnings = true"), ScamWarnings)
                .is_some()
        );
        assert!(models.client(&watching(url, ""), ScamWarnings).is_none());
    }

    #[test]
    fn the_gist_needs_no_record_because_it_must_point_into_its_message() {
        use postio_config::ModelFeature::Gist;
        let models = models_with(Some(FakeSystemModel::always(Ok(String::new()))));
        assert!(
            models
                .client(&watching("system", "gist = true"), Gist)
                .is_some()
        );
        assert!(
            models.client(&watching("system", ""), Gist).is_none(),
            "off until switched on"
        );
    }

    #[test]
    fn the_mac_s_model_files_nothing_until_it_has_been_measured_on_this_system() {
        let system = FakeSystemModel::always(Ok(r#"{"file":"promotion"}"#.to_owned()));
        let models = models_with(Some(system));
        assert!(
            models.filing(&filing_on("system")).is_none(),
            "\"a fake system model\" has no record"
        );
        assert!(
            models
                .filing(&filing_on("http://127.0.0.1:11434/v1"))
                .is_some()
        );
    }
}
