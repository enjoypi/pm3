use std::time::{Duration, Instant, UNIX_EPOCH};

use opentelemetry::{
    InstrumentationScope, KeyValue,
    logs::{AnyValue, LogRecord as _, Logger as _, LoggerProvider as _, Severity},
};
use opentelemetry_sdk::logs::{SdkLogRecord, SdkLoggerProvider};
use tokio::runtime::{Builder, Runtime};

use super::*;
use crate::{
    otlp_collector::{Collector, closed_endpoint, reply, string_of, text_of},
    telemetry::test_helpers::events_during,
};

const OBSERVED_NANOS: u64 = 1_780_000_000_000_000_123;
const GENEROUS_MS: u64 = 20_000;

fn shipper(endpoint: &str, timeout_ms: u64) -> Shipper {
    Shipper::new(&OtlpConfig {
        endpoint: endpoint.to_string(),
        timeout_ms,
        ..OtlpConfig::default()
    })
}

fn observed_record() -> SdkLogRecord {
    let mut record = SdkLoggerProvider::builder()
        .build()
        .logger("pm3")
        .create_log_record();
    record.set_observed_timestamp(UNIX_EPOCH + Duration::from_nanos(OBSERVED_NANOS));
    record.set_event_name("event frameworks/src/server.rs:1");
    record.set_severity_number(Severity::Warn);
    record.set_severity_text("WARN");
    record.set_body(AnyValue::from("a service stopped"));
    record.add_attribute("feature", "lifecycle");
    record
}

fn ship(shipper: &Shipper) -> OTelSdkResult {
    let record = observed_record();
    let scope = InstrumentationScope::builder("pm3").build();
    let batch = [(&record, &scope)];
    current_thread_runtime().block_on(shipper.export(LogBatch::new(&batch)))
}

fn current_thread_runtime() -> Runtime {
    Builder::new_current_thread().build().expect("a runtime")
}

#[test]
fn a_record_keeps_its_severity_body_attributes_and_time() {
    let collector = Collector::accepting();
    ship(&shipper(&collector.endpoint, GENEROUS_MS)).expect("delivered");
    let records = collector.next_delivery().records();
    let [record] = records.as_slice() else {
        panic!("exactly one record was sent: {records:?}");
    };
    assert_eq!(record.severity_text, "WARN");
    assert_eq!(record.severity_number, 13);
    assert_eq!(
        string_of(record.body.as_ref()).as_deref(),
        Some("a service stopped")
    );
    assert_eq!(
        text_of(&record.attributes, "feature").as_deref(),
        Some("lifecycle")
    );
    assert_eq!(record.observed_time_unix_nano, OBSERVED_NANOS);
    assert_eq!(record.time_unix_nano, OBSERVED_NANOS);
    assert_eq!(record.event_name, "");
}

#[test]
fn a_batch_names_the_resource_it_was_given() {
    let collector = Collector::accepting();
    let mut shipper = shipper(&collector.endpoint, GENEROUS_MS);
    shipper.set_resource(
        &Resource::builder_empty()
            .with_attribute(KeyValue::new("service.name", "pm3"))
            .build(),
    );
    ship(&shipper).expect("delivered");
    let logs = collector.next_delivery().resource_logs();
    let resource = logs
        .first()
        .and_then(|entry| entry.resource.as_ref())
        .expect("a resource");
    assert_eq!(
        text_of(&resource.attributes, "service.name").as_deref(),
        Some("pm3")
    );
}

#[test]
fn a_busy_collector_gets_the_same_batch_again() {
    let collector = Collector::answering(vec![
        reply("503 Busy", "", &[]),
        reply("429 Slow Down", "", &[]),
        reply("200 OK", "", &[]),
    ]);
    ship(&shipper(&collector.endpoint, GENEROUS_MS)).expect("delivered in the end");
    let first = collector.next_delivery().body;
    assert_eq!(collector.next_delivery().body, first);
    assert_eq!(collector.next_delivery().body, first);
}

#[test]
fn a_refused_batch_is_not_sent_again() {
    let collector = Collector::answering(vec![
        reply("400 Bad Request", "", &[]),
        reply("200 OK", "", &[]),
    ]);
    let error = ship(&shipper(&collector.endpoint, GENEROUS_MS)).unwrap_err();
    assert!(error.to_string().contains("http status 400"), "{error}");
    collector.next_delivery();
    assert!(
        collector.is_idle(),
        "a permanent refusal must not be retried"
    );
}

#[test]
fn a_wait_longer_than_the_budget_gives_up_at_once() {
    let collector = Collector::answering(vec![reply("503 Busy", "Retry-After: 3600\r\n", &[])]);
    let started = Instant::now();
    ship(&shipper(&collector.endpoint, GENEROUS_MS)).unwrap_err();
    assert!(started.elapsed() < Duration::from_millis(GENEROUS_MS));
}

#[test]
fn an_unreachable_collector_is_given_up_within_the_budget() {
    let started = Instant::now();
    ship(&shipper(&closed_endpoint(), 300)).unwrap_err();
    assert!(started.elapsed() < Duration::from_millis(GENEROUS_MS));
}

#[test]
fn an_outage_is_reported_once_and_so_is_its_end() {
    let collector = Collector::answering(vec![
        reply("400 Bad Request", "", &[]),
        reply("400 Bad Request", "", &[]),
        reply("200 OK", "", &[]),
    ]);
    let shipper = shipper(&collector.endpoint, GENEROUS_MS);
    let events = events_during(|| {
        ship(&shipper).unwrap_err();
        ship(&shipper).unwrap_err();
        ship(&shipper).expect("recovered");
        ship(&shipper).expect("still fine");
    });
    let [failed, recovered] = events.as_slice() else {
        panic!("one failure and one recovery: {events:?}");
    };
    assert!(failed.contains(r#""level":"WARN""#), "{failed}");
    assert!(failed.contains("http status 400"), "{failed}");
    assert!(recovered.contains(r#""level":"INFO""#), "{recovered}");
}

#[test]
fn the_backoff_is_random_and_never_exceeds_its_step() {
    let step = Duration::from_secs(4);
    let pauses: Vec<Duration> = (0..64).map(|_| jittered(step)).collect();
    assert!(
        pauses
            .iter()
            .all(|pause| *pause >= step / 2 && *pause <= step),
        "{pauses:?}"
    );
    assert!(
        pauses.windows(2).any(|pair| pair.first() != pair.last()),
        "every pause was the same: {pauses:?}"
    );
}
