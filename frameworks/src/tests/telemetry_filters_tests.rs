use std::sync::Arc;

use tracing_subscriber::{Layer as _, Registry, layer::SubscriberExt as _};

use super::*;

fn logged(level: LevelFilter, work: impl FnOnce()) -> String {
    let log = tempfile::NamedTempFile::new().expect("an event file");
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(Arc::new(log.reopen().expect("a second handle")))
        .with_filter(WorthLogging(level));
    tracing::subscriber::with_default(Registry::default().with(layer), work);
    std::fs::read_to_string(log.path()).expect("the captured events")
}

#[test]
fn only_events_at_the_level_are_logged() {
    let log = logged(LevelFilter::INFO, || {
        let _span = tracing::info_span!("pm3.command").entered();
        tracing::info!("wanted");
        tracing::debug!("too fine");
    });
    assert_eq!(log.lines().count(), 1, "got: {log}");
    assert!(log.contains("wanted"), "got: {log}");
}

#[test]
fn the_sdk_is_heard_only_when_it_warns_of_something_new() {
    let log = logged(LevelFilter::TRACE, || {
        tracing::info!(target: "opentelemetry_sdk", "chatter");
        tracing::warn!(name: "BatchLogProcessor.LogsDropped", target: "opentelemetry_sdk", "queue full");
        tracing::warn!(name: "BatchLogProcessor.Emit.AfterShutdown", target: "opentelemetry_sdk", "late");
        tracing::warn!(name: "Export.Failed.HttpError", target: "opentelemetry-otlp", "refused");
    });
    assert_eq!(log.lines().count(), 1, "got: {log}");
    assert!(log.contains("queue full"), "got: {log}");
}

#[test]
fn an_export_the_courier_already_reported_is_not_repeated() {
    let log = logged(LevelFilter::INFO, || {
        tracing::error!(
            name: "BatchLogProcessor.ExportError",
            target: "opentelemetry_sdk",
            error = "HTTP export failed: network error",
            "reported by the courier",
        );
        tracing::error!(
            name: "BatchLogProcessor.ExportError",
            target: "opentelemetry_sdk",
            error = "OTLP HTTP request body exceeds the configured limit",
            "news",
        );
        tracing::error!(name: "pm3.ExportError", error = "HTTP export failed", "our own");
    });
    assert_eq!(log.lines().count(), 2, "got: {log}");
    assert!(!log.contains("reported by the courier"), "got: {log}");
}

#[test]
fn only_our_own_coarse_spans_are_traced() {
    let traced = |span: &tracing::Span| span.metadata().is_some_and(is_own_span);
    let (own, fine, foreign) = tracing::subscriber::with_default(Registry::default(), || {
        (
            tracing::info_span!("pm3.command"),
            tracing::debug_span!("pm3.detail"),
            tracing::info_span!("hyper.connection"),
        )
    });
    assert!(traced(&own));
    assert!(!traced(&fine));
    assert!(!traced(&foreign));
}
