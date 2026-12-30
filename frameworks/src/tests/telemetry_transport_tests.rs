use std::{
    net::TcpListener,
    time::{Duration, Instant},
};

use opentelemetry_proto::tonic::collector::logs::v1::ExportLogsPartialSuccess;

use super::*;
use crate::otlp_collector::{Collector, closed_endpoint, endpoint_of, reply};

const PATIENCE: Duration = Duration::from_secs(10);

fn answer_to(raw_reply: Vec<u8>) -> Result<(), Refusal> {
    let collector = Collector::answering(vec![raw_reply]);
    Transport::new(&collector.endpoint).post(b"batch", PATIENCE)
}

fn acknowledged(rejected: i64, message: &str) -> Vec<u8> {
    let body = ExportLogsServiceResponse {
        partial_success: Some(ExportLogsPartialSuccess {
            rejected_log_records: rejected,
            error_message: message.to_string(),
        }),
    }
    .encode_to_vec();
    reply("200 OK", "", &body)
}

#[test]
fn a_batch_is_posted_as_binary_protobuf() {
    let collector = Collector::accepting();
    Transport::new(&collector.endpoint)
        .post(b"batch", PATIENCE)
        .expect("the collector accepts");
    let delivery = collector.next_delivery();
    let head = delivery.head.to_ascii_lowercase();
    assert!(
        head.starts_with("post /v1/logs http/1.1\r\n"),
        "got: {head}"
    );
    assert!(
        head.contains("content-type: application/x-protobuf\r\n"),
        "got: {head}"
    );
    assert!(
        head.contains(concat!(
            "user-agent: pm3/",
            env!("CARGO_PKG_VERSION"),
            "\r\n"
        )),
        "got: {head}"
    );
    assert_eq!(delivery.body, b"batch");
}

#[test]
fn only_the_transient_statuses_may_be_retried() {
    for status in [408, 429, 502, 503, 504] {
        let refusal = answer_to(reply(&format!("{status} Busy"), "", &[])).unwrap_err();
        assert_eq!(refusal.wait_at_least, Some(Duration::ZERO), "{status}");
        assert_eq!(refusal.reason, format!("http status {status}"));
    }
    for status in [302, 400, 401, 404, 413, 500, 501] {
        let location = "Location: http://127.0.0.1:1/elsewhere\r\n";
        let refusal = answer_to(reply(&format!("{status} No"), location, &[])).unwrap_err();
        assert_eq!(refusal.wait_at_least, None, "{status}");
        assert_eq!(refusal.reason, format!("http status {status}"));
    }
}

#[test]
fn a_retry_after_in_seconds_sets_the_shortest_wait() {
    let refusal = answer_to(reply("503 Busy", "Retry-After: 7\r\n", &[])).unwrap_err();
    assert_eq!(refusal.wait_at_least, Some(Duration::from_secs(7)));
}

#[test]
fn a_retry_after_given_as_a_date_leaves_the_backoff_in_charge() {
    let dated = "Retry-After: Wed, 30 Dec 2026 07:28:00 GMT\r\n";
    let refusal = answer_to(reply("503 Busy", dated, &[])).unwrap_err();
    assert_eq!(refusal.wait_at_least, Some(Duration::ZERO));
}

#[test]
fn records_the_collector_rejected_are_reported_and_not_sent_again() {
    let refusal = answer_to(acknowledged(3, "too old")).unwrap_err();
    assert_eq!(refusal.wait_at_least, None);
    assert_eq!(refusal.reason, "3 log records rejected: too old");
}

#[test]
fn an_acknowledgement_without_rejections_is_a_success() {
    answer_to(acknowledged(0, "consider batching")).expect("nothing was rejected");
    answer_to(reply("200 OK", "", b"\xff\xff")).expect("an unreadable body is still a success");
}

#[test]
fn an_oversized_acknowledgement_is_dropped_and_not_sent_again() {
    let flood = vec![0_u8; usize::try_from(REPLY_LIMIT_BYTES).expect("fits") + 1];
    answer_to(reply("200 OK", "", &flood)).expect("the batch was accepted");
}

#[test]
fn a_collector_that_is_not_listening_may_be_retried() {
    let refusal = Transport::new(&closed_endpoint())
        .post(b"batch", PATIENCE)
        .unwrap_err();
    assert_eq!(refusal.wait_at_least, Some(Duration::ZERO));
    assert!(!refusal.reason.is_empty(), "the reason must be named");
}

#[test]
fn a_silent_collector_is_given_up_within_the_budget() {
    let silent = TcpListener::bind("127.0.0.1:0").expect("bind");
    let started = Instant::now();
    let refusal = Transport::new(&endpoint_of(&silent))
        .post(b"batch", Duration::from_millis(200))
        .unwrap_err();
    assert_eq!(refusal.wait_at_least, Some(Duration::ZERO));
    assert!(started.elapsed() < PATIENCE, "the request must be cut off");
}
