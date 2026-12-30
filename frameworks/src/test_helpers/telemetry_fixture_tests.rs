use std::sync::Arc;

use adapters::{OtlpExporterConfig, OtlpHeaders, OtlpSignal};
use tracing::subscriber::DefaultGuard;
use tracing_subscriber::{Registry, layer::SubscriberExt as _};

use super::{
    LogSink, TelemetryConfig, TelemetryExport, dispatch, init_daemon_telemetry,
    record_format::RecordFormat,
};
use crate::otlp_collector::Collector;

pub fn telemetry_config(log_level: &str, log_format: &str) -> TelemetryConfig {
    TelemetryConfig {
        log_level: log_level.to_string(),
        log_format: log_format.to_string(),
        ..adapters::default_telemetry()
    }
}

pub fn exporting_config(endpoint: &str) -> TelemetryConfig {
    let mut cfg = telemetry_config("info", "json");
    cfg.otlp.endpoint = endpoint.to_string();
    cfg
}

pub fn exporter_config(endpoint: &str) -> OtlpExporterConfig {
    exporting_config(endpoint).otlp.exporter(OtlpSignal::Logs)
}

pub fn lines_during(format: RecordFormat, work: impl FnOnce()) -> Vec<String> {
    let log = tempfile::NamedTempFile::new().expect("an event file");
    let layer = tracing_subscriber::fmt::layer()
        .event_format(format)
        .with_writer(Arc::new(log.reopen().expect("a second handle")));
    tracing::subscriber::with_default(Registry::default().with(layer), work);
    std::fs::read_to_string(log.path())
        .expect("the captured events")
        .lines()
        .map(str::to_string)
        .collect()
}

pub fn events_during(work: impl FnOnce()) -> Vec<String> {
    lines_during(RecordFormat::Json, work)
}

pub struct Recording {
    collector: Collector,
    export: TelemetryExport,
    guard: DefaultGuard,
}

impl Recording {
    pub fn start() -> Self {
        let collector = Collector::accepting();
        let cfg = exporting_config(&collector.endpoint);
        let export =
            init_daemon_telemetry(&cfg, Ok(OtlpHeaders::default())).expect("the export is on");
        let exporting = dispatch(&cfg, LogSink::Stdout, Some(&export));
        Self {
            collector,
            export,
            guard: tracing::dispatcher::set_default(&exporting),
        }
    }

    pub fn finish(self) -> Collector {
        drop(self.guard);
        drop(self.export);
        self.collector
    }
}
