use adapters::OtlpSignal;

use super::{test_helpers::*, *};
use crate::otlp_collector::{Collector, Delivery, string_of, value_of};

#[test]
fn both_log_formats_install() {
    init_cli_telemetry(&telemetry_config("info", "pretty"));
    init_cli_telemetry(&telemetry_config("debug", "json"));
}

#[test]
fn a_daemon_without_an_endpoint_exports_nothing() {
    let cfg = telemetry_config("info", "json");
    assert!(init_daemon_telemetry(&cfg, Ok(OtlpHeaders::default())).is_none());
}

#[test]
fn a_daemon_that_cannot_export_says_why_and_goes_on() {
    let cfg = exporting_config("http://127.0.0.1:4318");
    let sealed = OtlpHeadersError::Malformed {
        key: "OTEL_EXPORTER_OTLP_HEADERS".to_string(),
    };
    let events = events_during(|| {
        assert!(init_daemon_telemetry(&cfg, Err(sealed)).is_none());
    });
    let refusal = events
        .iter()
        .find(|event| event.contains(r#""event_name":"pm3.telemetry.export_refused""#))
        .expect("the refusal is logged");
    assert!(
        refusal.contains(r#""error.type":"adapters::OtlpHeadersError""#),
        "got: {refusal}"
    );
}

#[test]
fn a_daemon_exports_its_own_events_and_spans_only() {
    let collector = Collector::accepting();
    let cfg = exporting_config(&collector.endpoint);
    let export = init_daemon_telemetry(&cfg, Ok(OtlpHeaders::default())).expect("the export is on");
    tracing::dispatcher::with_default(&dispatch(&cfg, LogSink::Stdout, Some(&export)), || {
        let _foreign = tracing::info_span!("hyper.connection").entered();
        let _command = tracing::info_span!("pm3.command", pm3.count = 3_i64).entered();
        tracing::debug!("below the level");
        tracing::warn!(target: "opentelemetry_sdk", "a diagnosis of the export itself");
        tracing::info!("at the level");
    });
    global::meter("pm3")
        .u64_counter("pm3.count")
        .build()
        .add(1, &[]);
    drop(export);
    let deliveries = collector.first(OtlpSignal::ALL.len());
    let records: Vec<_> = deliveries.iter().flat_map(Delivery::records).collect();
    let [record] = records.as_slice() else {
        panic!("one event passes: {records:?}");
    };
    assert_eq!(
        string_of(record.body.as_ref()).as_deref(),
        Some("at the level")
    );
    let spans: Vec<_> = deliveries.iter().flat_map(Delivery::spans).collect();
    let [span] = spans.as_slice() else {
        panic!("one span passes: {spans:?}");
    };
    assert_eq!(span.name, "pm3.command");
    assert_eq!(span.attributes.len(), 1, "got: {:?}", span.attributes);
    assert!(value_of(&span.attributes, "pm3.count").is_some());
    assert!(span.events.is_empty(), "logs are no span events");
    assert_eq!(record.trace_id, span.trace_id);
    assert_eq!(record.span_id, span.span_id);
}
