mod export;
mod shipper;
mod transport;

use adapters::{LOG_FORMAT_PRETTY, TelemetryConfig};
use tracing::Dispatch;
use tracing_subscriber::{
    EnvFilter, Layer as _, Registry, fmt::writer::BoxMakeWriter, layer::SubscriberExt as _,
};

pub use self::export::LogExport;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum LogSink {
    Stdout,
    Stderr,
}

pub fn init_cli_telemetry(cfg: &TelemetryConfig) {
    install(cfg, dispatch(cfg, LogSink::Stderr, None));
}

pub fn init_daemon_telemetry(cfg: &TelemetryConfig) -> Option<LogExport> {
    let export = LogExport::start(cfg);
    install(cfg, dispatch(cfg, LogSink::Stdout, export.as_ref()));
    export
}

fn dispatch(cfg: &TelemetryConfig, sink: LogSink, export: Option<&LogExport>) -> Dispatch {
    let writer = match sink {
        LogSink::Stdout => BoxMakeWriter::new(std::io::stdout),
        LogSink::Stderr => BoxMakeWriter::new(std::io::stderr),
    };
    let fmt_layer = if cfg.log_format == LOG_FORMAT_PRETTY {
        tracing_subscriber::fmt::layer()
            .with_target(true)
            .with_writer(writer)
            .boxed()
    } else {
        tracing_subscriber::fmt::layer()
            .json()
            .with_target(true)
            .with_writer(writer)
            .boxed()
    };

    Registry::default()
        .with(EnvFilter::new(&cfg.log_level))
        .with(fmt_layer)
        .with(export.map(LogExport::bridge))
        .into()
}

fn install(cfg: &TelemetryConfig, dispatch: Dispatch) {
    match tracing::dispatcher::set_global_default(dispatch) {
        Ok(()) => tracing::debug!(
            feature = "lifecycle",
            action = "telemetry_init",
            result = "ok",
            log_level = %cfg.log_level,
            log_format = %cfg.log_format,
            "telemetry subscriber installed",
        ),
        Err(e) => tracing::debug!(
            feature = "lifecycle",
            action = "telemetry_init",
            result = "skipped",
            log_level = %cfg.log_level,
            log_format = %cfg.log_format,
            error = %e,
            "telemetry subscriber already installed, this config is ignored",
        ),
    }
}

#[cfg(test)]
#[path = "test_helpers/telemetry_fixture_tests.rs"]
mod test_helpers;
#[cfg(test)]
#[path = "tests/telemetry_tests.rs"]
mod tests;
