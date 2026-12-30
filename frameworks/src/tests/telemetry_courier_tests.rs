use tokio::runtime::{Builder, Runtime};
use ureq::{http::HeaderMap, tls::TlsConfig};

use super::*;
use crate::{
    otlp_collector::{Collector, LOGS_PATH, accepted, closed_endpoint, reply},
    telemetry::test_helpers::{events_during, exporter_config},
};

const GENEROUS_MS: u64 = 20_000;
const REPLY_LIMIT: u64 = 1024;

fn courier(timeout_ms: u64, cutoff: Arc<Cutoff>) -> Courier {
    let mut exporter = exporter_config("");
    exporter.timeout_ms = timeout_ms;
    let transport = Transport::new(TlsConfig::default(), HeaderMap::new(), REPLY_LIMIT);
    Courier::new(OtlpSignal::Logs, &exporter, transport, cutoff)
}

fn patient_courier() -> Courier {
    courier(GENEROUS_MS, Arc::default())
}

fn batch_for(base: &str) -> Request<Bytes> {
    Request::post(format!("{base}{LOGS_PATH}"))
        .body(Bytes::from_static(b"batch"))
        .expect("a request")
}

fn runtime() -> Runtime {
    Builder::new_current_thread().build().expect("a runtime")
}

fn send(courier: &Courier, base: &str) -> Result<Response<Bytes>, HttpError> {
    runtime().block_on(courier.send_bytes(batch_for(base)))
}

#[test]
fn a_busy_collector_gets_the_same_batch_again() {
    let collector = Collector::answering(vec![
        reply("503 Busy", "", &[]),
        reply("429 Slow Down", "", &[]),
        accepted(),
    ]);
    send(&patient_courier(), &collector.endpoint).expect("delivered in the end");
    let sent = collector.first(3);
    assert!(sent.iter().all(|delivery| delivery.body == b"batch"));
}

#[test]
fn a_refused_batch_is_not_sent_again() {
    let collector = Collector::answering(vec![reply("400 Bad Request", "", &[]), accepted()]);
    let error = send(&patient_courier(), &collector.endpoint).unwrap_err();
    assert_eq!(error.to_string(), "http status 400");
    assert_eq!(collector.deliveries().len(), 1);
}

#[test]
fn a_wait_longer_than_the_budget_gives_up_at_once() {
    let collector = Collector::answering(vec![reply("503 Busy", "Retry-After: 3600\r\n", &[])]);
    let started = Instant::now();
    send(&patient_courier(), &collector.endpoint).unwrap_err();
    assert!(started.elapsed() < Duration::from_millis(GENEROUS_MS));
}

#[test]
fn every_attempt_and_every_wait_share_one_budget() {
    let started = Instant::now();
    send(&courier(300, Arc::default()), &closed_endpoint()).unwrap_err();
    let spent = started.elapsed();
    assert!(
        spent < Duration::from_millis(GENEROUS_MS),
        "spent {spent:?}"
    );
}

#[test]
fn a_cutoff_ends_a_wait_that_already_started() {
    let cutoff = Arc::new(Cutoff::default());
    let courier = courier(GENEROUS_MS, Arc::clone(&cutoff));
    let collector = Collector::answering(vec![reply("503 Busy", "Retry-After: 15\r\n", &[])]);
    let started = Instant::now();
    std::thread::scope(|threads| {
        threads.spawn(|| {
            collector.first(1);
            std::thread::sleep(Duration::from_millis(200));
            cutoff.set(Instant::now());
        });
        send(&courier, &collector.endpoint).unwrap_err();
    });
    assert!(started.elapsed() < Duration::from_secs(15));
}

#[test]
fn an_outage_is_reported_once_and_so_is_its_end() {
    let collector = Collector::answering(vec![
        reply("400 Bad Request", "", &[]),
        reply("400 Bad Request", "", &[]),
        accepted(),
    ]);
    let courier = patient_courier();
    let events = events_during(|| {
        send(&courier, &collector.endpoint).unwrap_err();
        send(&courier, &collector.endpoint).unwrap_err();
        send(&courier, &collector.endpoint).expect("recovered");
        send(&courier, &collector.endpoint).expect("still fine");
    });
    let [failed, recovered] = events.as_slice() else {
        panic!("one failure and one recovery: {events:?}");
    };
    for part in [
        r#""event_name":"pm3.telemetry.export_failed""#,
        r#""severity_text":"WARN""#,
        r#""error.type":"400""#,
        r#""exception.message":"http status 400""#,
        r#""pm3.telemetry.signal":"logs""#,
    ] {
        assert!(failed.contains(part), "{failed}");
    }
    assert!(
        recovered.contains(r#""event_name":"pm3.telemetry.export_recovered""#),
        "{recovered}"
    );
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
