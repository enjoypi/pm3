use std::sync::Arc;

use tracing_subscriber::{Registry, layer::SubscriberExt as _};

use super::TelemetryConfig;

pub fn telemetry_config(log_level: &str, log_format: &str) -> TelemetryConfig {
    TelemetryConfig {
        service_name: "pm3".to_string(),
        log_level: log_level.to_string(),
        log_format: log_format.to_string(),
        otlp: adapters::OtlpConfig::default(),
    }
}

pub fn events_during(work: impl FnOnce()) -> Vec<String> {
    let log = tempfile::NamedTempFile::new().expect("an event file");
    let layer = tracing_subscriber::fmt::layer()
        .json()
        .with_writer(Arc::new(log.reopen().expect("a second handle")));
    tracing::subscriber::with_default(Registry::default().with(layer), work);
    std::fs::read_to_string(log.path())
        .expect("the captured events")
        .lines()
        .map(str::to_string)
        .collect()
}

pub fn exporting_config(endpoint: &str) -> TelemetryConfig {
    let mut cfg = telemetry_config("info", "json");
    cfg.otlp.endpoint = endpoint.to_string();
    cfg
}
