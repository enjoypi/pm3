use std::time::Instant;

use tracing_subscriber::{Registry, layer::SubscriberExt as _};

use super::*;
use crate::{
    otlp_collector::{Collector, Delivery, closed_endpoint, string_of, text_of},
    telemetry::test_helpers::{events_during, exporting_config, telemetry_config},
};

fn delivered(work: impl FnOnce()) -> Delivery {
    let collector = Collector::accepting();
    let export =
        LogExport::start(&exporting_config(&collector.endpoint)).expect("the export is on");
    tracing::subscriber::with_default(Registry::default().with(export.bridge()), work);
    drop(export);
    collector.next_delivery()
}

#[test]
fn an_empty_endpoint_starts_nothing() {
    assert!(LogExport::start(&telemetry_config("info", "json")).is_none());
}

#[test]
fn an_event_arrives_with_its_fields_once_the_export_is_dropped() {
    let records = delivered(|| {
        tracing::warn!(feature = "server", request_id = "r-1", "the daemon stopped");
    })
    .records();
    let [record] = records.as_slice() else {
        panic!("exactly one record was sent: {records:?}");
    };
    assert_eq!(
        string_of(record.body.as_ref()).as_deref(),
        Some("the daemon stopped")
    );
    assert_eq!(record.severity_text, "WARN");
    assert_eq!(
        text_of(&record.attributes, "feature").as_deref(),
        Some("server")
    );
    assert_eq!(
        text_of(&record.attributes, "request_id").as_deref(),
        Some("r-1")
    );
}

#[test]
fn the_resource_names_the_service_its_version_and_the_sdk() {
    let logs = delivered(|| tracing::info!("hello")).resource_logs();
    let attributes = logs
        .first()
        .and_then(|entry| entry.resource.as_ref())
        .map(|resource| resource.attributes.as_slice())
        .expect("a resource");
    assert_eq!(text_of(attributes, "service.name").as_deref(), Some("pm3"));
    assert_eq!(
        text_of(attributes, "service.version").as_deref(),
        Some(env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(
        text_of(attributes, "telemetry.sdk.language").as_deref(),
        Some("rust")
    );
}

#[test]
fn an_unreachable_collector_holds_the_exit_for_the_flush_budget_only() {
    let mut cfg = exporting_config(&closed_endpoint());
    cfg.otlp.flush_timeout_ms = 200;
    let export = LogExport::start(&cfg).expect("the export is on");
    tracing::subscriber::with_default(Registry::default().with(export.bridge()), || {
        tracing::info!("nobody is listening");
    });
    let started = Instant::now();
    let events = events_during(|| drop(export));
    assert!(started.elapsed() < Duration::from_millis(cfg.otlp.timeout_ms));
    let [event] = events.as_slice() else {
        panic!("one warning about the lost tail: {events:?}");
    };
    assert!(event.contains(r#""level":"WARN""#), "{event}");
    assert!(event.contains(r#""action":"flush""#), "{event}");
}
