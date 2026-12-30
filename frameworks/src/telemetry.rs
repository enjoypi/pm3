mod aggregation;
mod courier;
mod cutoff;
mod export;
mod filters;
mod fleet;
mod http;
mod record_format;
mod severity;
mod stamp;
mod tls;
mod transport;

use adapters::{LOG_FORMAT_PRETTY, OtlpHeaders, OtlpHeadersError, TelemetryConfig};
use opentelemetry::{global, trace::TracerProvider as _};
use opentelemetry_appender_tracing::layer::OpenTelemetryTracingBridge;
use opentelemetry_sdk::trace::SdkTracer;
use tracing::{Dispatch, Subscriber, level_filters::LevelFilter};
use tracing_opentelemetry::OpenTelemetryLayer;
use tracing_subscriber::{
    Layer as _, Registry, fmt::writer::BoxMakeWriter, layer::SubscriberExt as _,
    registry::LookupSpan,
};

pub use self::{export::TelemetryExport, fleet::Fleet, http::observed};
use self::{
    export::{ExportError, scope},
    filters::{WorthLogging, own_events, own_spans},
    record_format::RecordFormat,
};

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum LogSink {
    Stdout,
    Stderr,
}

pub fn init_cli_telemetry(cfg: &TelemetryConfig) {
    install(cfg, dispatch(cfg, LogSink::Stderr, None));
}

pub fn init_daemon_telemetry(
    cfg: &TelemetryConfig,
    headers: Result<OtlpHeaders, OtlpHeadersError>,
) -> Option<TelemetryExport> {
    let started = headers
        .map_err(ExportError::from)
        .and_then(|headers| TelemetryExport::start(cfg, &headers));
    let (export, refusal) = match started {
        Ok(export) => (export, None),
        Err(error) => (None, Some(error)),
    };
    install(cfg, dispatch(cfg, LogSink::Stdout, export.as_ref()));
    if let Some(provider) = export.as_ref().and_then(TelemetryExport::metrics) {
        global::set_meter_provider(provider.clone());
    }
    if let Some(error) = refusal {
        log_export_refused(&error);
    }
    export
}

fn log_export_refused(error: &ExportError) {
    tracing::error!(
        name: "pm3.telemetry.export_refused",
        { error.type = error.kind(), exception.message = %error },
        "pm3 daemon cannot export telemetry over otlp, so its logs stay in pm3.log only",
    );
}

fn dispatch(cfg: &TelemetryConfig, sink: LogSink, export: Option<&TelemetryExport>) -> Dispatch {
    let level = cfg.log_level.parse().unwrap_or(LevelFilter::INFO);
    let writer = match sink {
        LogSink::Stdout => BoxMakeWriter::new(std::io::stdout),
        LogSink::Stderr => BoxMakeWriter::new(std::io::stderr),
    };
    let format = if cfg.log_format == LOG_FORMAT_PRETTY {
        RecordFormat::Pretty
    } else {
        RecordFormat::Json
    };
    let traces = export
        .and_then(TelemetryExport::traces)
        .map(|provider| span_layer(provider.tracer_with_scope(scope())))
        .map(|layer| layer.with_filter(own_spans()));
    let logs = export
        .and_then(TelemetryExport::logs)
        .map(OpenTelemetryTracingBridge::new)
        .map(|layer| layer.with_filter(own_events(level)));
    Registry::default()
        .with(traces)
        .with(
            tracing_subscriber::fmt::layer()
                .event_format(format)
                .with_writer(writer)
                .with_filter(WorthLogging(level)),
        )
        .with(logs)
        .into()
}

fn span_layer<S>(tracer: SdkTracer) -> OpenTelemetryLayer<S, SdkTracer>
where
    S: Subscriber + for<'span> LookupSpan<'span>,
{
    tracing_opentelemetry::layer()
        .with_location(false)
        .with_threads(false)
        .with_target(false)
        .with_level(false)
        .with_tracked_inactivity(false)
        .with_tracer(tracer)
}

fn install(cfg: &TelemetryConfig, dispatch: Dispatch) {
    match tracing::dispatcher::set_global_default(dispatch) {
        Ok(()) => tracing::debug!(
            name: "pm3.telemetry.installed",
            {
                pm3.telemetry.log_level = %cfg.log_level,
                pm3.telemetry.log_format = %cfg.log_format,
            },
            "telemetry subscriber installed",
        ),
        Err(error) => tracing::debug!(
            name: "pm3.telemetry.install_skipped",
            {
                pm3.telemetry.log_level = %cfg.log_level,
                pm3.telemetry.log_format = %cfg.log_format,
                exception.message = %error,
            },
            "telemetry subscriber already installed, this config is ignored",
        ),
    }
}

#[cfg(test)]
#[path = "test_helpers/telemetry_fixture_tests.rs"]
pub mod test_helpers;
#[cfg(test)]
#[path = "tests/telemetry_tests.rs"]
mod tests;
