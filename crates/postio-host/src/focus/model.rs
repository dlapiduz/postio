//! The model `[focus.model]` names, as Focus's tasks reach it; never asked with the switch off.
//! One model is kept across batches, so one that is down is left alone (`postio_ai::RETRY_AFTER`).

use std::sync::{Arc, Mutex};

use postio_ai::{
    Client, Embedder, FilingModel, Model, NeedsActionModel, OrderReader, System, SystemModel,
    Transport,
};
use postio_config::{FocusConfig, ModelEndpoint, ModelFeature, ModelSource};
use postio_model::egress::EgressSink;

pub(crate) struct Models {
    transport: Option<Arc<dyn Transport>>,
    egress: Arc<dyn EgressSink>,
    client: Mutex<Option<(ModelEndpoint, String, Arc<Client>)>>,
    embedder: Mutex<Option<(ModelEndpoint, String, Arc<Client>)>>,
    system: Option<Arc<dyn SystemModel>>,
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
    ) -> Self {
        Self {
            transport,
            egress,
            client: Mutex::new(None),
            embedder: Mutex::new(None),
            system,
            asked_of_system: Mutex::new(None),
        }
    }

    pub(crate) fn client(
        &self,
        config: &FocusConfig,
        feature: ModelFeature,
    ) -> Option<Arc<dyn Model>> {
        let (endpoint, model) = match config.model_for(feature)? {
            ModelSource::Runtime { endpoint, model } => (endpoint, model),
            ModelSource::System => return self.system(feature),
        };
        let mut kept = self.client.lock().expect("never poisoned");
        if let Some((kept_endpoint, kept_model, client)) = &*kept
            && *kept_endpoint == endpoint
            && kept_model == model
        {
            return Some(Arc::clone(client) as Arc<dyn Model>);
        }
        let mut client = Client::new(endpoint.clone(), model).with_egress(Arc::clone(&self.egress));
        if let Some(transport) = &self.transport {
            client = client.with_transport(Arc::clone(transport));
        }
        let client = Arc::new(client);
        *kept = Some((endpoint, model.to_owned(), Arc::clone(&client)));
        Some(client as Arc<dyn Model>)
    }

    pub(crate) fn embedder(&self, config: &FocusConfig) -> Option<Arc<dyn Embedder>> {
        let (endpoint, model) = config.embedding()?;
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
        // Markers and filing act on mail nobody pointed at, so the path without the model keeps
        // doing it until this model has been measured against that path on this system.
        let measured = match feature {
            ModelFeature::NeedsAction => Some("needs_action"),
            ModelFeature::Filing => Some("filing"),
            ModelFeature::TodayOrder => Some("today_order"),
            _ => None,
        };
        if let Some(feature) = measured
            && !postio_ai::evaluation::passed(feature, &provided.identity())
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

    pub(crate) fn filing(&self, config: &FocusConfig) -> Option<Arc<FilingModel>> {
        self.client(config, ModelFeature::Filing)
            .map(|model| Arc::new(FilingModel::new(model)))
    }

    pub(crate) fn needs_action(&self, config: &FocusConfig) -> Option<Arc<NeedsActionModel>> {
        self.client(config, ModelFeature::NeedsAction)
            .map(|client| Arc::new(NeedsActionModel::new(client)))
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
        let models = Models::new(None, Arc::new(Nowhere), Some(system));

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
}
