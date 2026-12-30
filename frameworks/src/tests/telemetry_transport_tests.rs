use std::{net::TcpListener, time::Instant};

use super::*;
use crate::otlp_collector::{Collector, Delivery, LOGS_PATH, accepted, closed_endpoint, reply};

const PATIENCE: Duration = Duration::from_secs(10);
const REPLY_LIMIT: u64 = 1024;
const EXPORTER_AGENT: &str = "OTel-OTLP-Exporter-Rust/0.33.1";

fn request_to(base: &str) -> Request<Bytes> {
    Request::post(format!("{base}{LOGS_PATH}"))
        .header(CONTENT_TYPE, "application/x-protobuf")
        .header(USER_AGENT, EXPORTER_AGENT)
        .header("x-from-environment", "leaked")
        .body(Bytes::from_static(b"batch"))
        .expect("a request")
}

fn plain_transport() -> Transport {
    Transport::new(TlsConfig::default(), HeaderMap::new(), REPLY_LIMIT)
}

fn answer_to(raw_reply: Vec<u8>) -> Result<Response<Bytes>, Refusal> {
    let collector = Collector::answering(vec![raw_reply]);
    plain_transport().post(&request_to(&collector.endpoint), PATIENCE)
}

fn sent(transport: &Transport, request: impl Fn(&str) -> Request<Bytes>) -> Delivery {
    let collector = Collector::accepting();
    transport
        .post(&request(&collector.endpoint), PATIENCE)
        .expect("the collector accepts");
    collector.first(1).remove(0)
}

#[test]
fn a_request_carries_its_body_type_and_both_products() {
    let delivery = sent(&plain_transport(), request_to);
    assert!(
        delivery.head.starts_with("POST /v1/logs HTTP/1.1\r\n"),
        "got: {}",
        delivery.head
    );
    assert_eq!(
        delivery.header("content-type").as_deref(),
        Some("application/x-protobuf")
    );
    assert_eq!(
        delivery.header("user-agent"),
        Some(format!(
            "pm3/{} {EXPORTER_AGENT}",
            env!("CARGO_PKG_VERSION")
        ))
    );
    assert_eq!(delivery.body, b"batch");
}

#[test]
fn only_configured_headers_join_the_request() {
    let mut headers = HeaderMap::new();
    headers.insert("authorization", HeaderValue::from_static("Bearer secret"));
    let transport = Transport::new(TlsConfig::default(), headers, REPLY_LIMIT);
    let delivery = sent(&transport, |base| {
        let mut request = request_to(base);
        request
            .headers_mut()
            .insert(CONTENT_ENCODING, HeaderValue::from_static("identity"));
        request
    });
    assert_eq!(
        delivery.header("authorization").as_deref(),
        Some("Bearer secret")
    );
    assert_eq!(
        delivery.header("content-encoding").as_deref(),
        Some("identity")
    );
    assert_eq!(delivery.header("x-from-environment"), None);
}

#[test]
fn a_request_without_an_agent_still_names_pm3() {
    let delivery = sent(&plain_transport(), |base| {
        let mut request = request_to(base);
        request.headers_mut().remove(USER_AGENT);
        request
    });
    assert_eq!(delivery.header("user-agent").as_deref(), Some(PRODUCT));
}

#[test]
fn only_the_transient_statuses_may_be_retried() {
    for status in [408, 429, 502, 503, 504] {
        let refusal = answer_to(reply(&format!("{status} Busy"), "", &[])).unwrap_err();
        assert_eq!(refusal.wait_at_least, Some(Duration::ZERO), "{status}");
        assert_eq!(refusal.kind, status.to_string());
        assert_eq!(refusal.to_string(), format!("http status {status}"));
    }
    for status in [302, 400, 401, 404, 413, 500, 501] {
        let location = "Location: http://127.0.0.1:1/elsewhere\r\n";
        let refusal = answer_to(reply(&format!("{status} No"), location, &[])).unwrap_err();
        assert_eq!(refusal.wait_at_least, None, "{status}");
        assert_eq!(refusal.reason, format!("http status {status}"));
    }
}

#[test]
fn a_retry_after_sets_the_shortest_wait() {
    let refusal = answer_to(reply("503 Busy", "Retry-After: 7\r\n", &[])).unwrap_err();
    assert_eq!(refusal.wait_at_least, Some(Duration::from_secs(7)));
}

#[test]
fn a_retry_after_may_be_a_date() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_mins(29_976_928);
    let wait = |value: &'static str| {
        let headers = HeaderMap::from_iter([(RETRY_AFTER, HeaderValue::from_static(value))]);
        retry_after(&headers, now)
    };
    assert_eq!(
        wait("Wed, 30 Dec 2026 07:28:30 GMT"),
        Duration::from_secs(30)
    );
    assert_eq!(wait("Wed, 30 Dec 2026 07:27:00 GMT"), Duration::ZERO);
    assert_eq!(wait("soon"), Duration::ZERO);
}

#[test]
fn a_reply_body_reaches_the_exporter() {
    let answer = answer_to(reply("200 OK", "", b"partial")).expect("accepted");
    assert_eq!(answer.body().as_ref(), b"partial");
}

#[test]
fn an_oversized_reply_is_an_error_and_not_retried() {
    let flood = vec![0_u8; usize::try_from(REPLY_LIMIT).expect("fits") + 1];
    let refusal = answer_to(reply("200 OK", "", &flood)).unwrap_err();
    assert_eq!(refusal.kind, "response_too_large");
    assert_eq!(refusal.wait_at_least, None);
}

#[test]
fn a_collector_that_is_not_listening_may_be_retried() {
    let refusal = plain_transport()
        .post(&request_to(&closed_endpoint()), PATIENCE)
        .unwrap_err();
    assert_eq!(refusal.wait_at_least, Some(Duration::ZERO));
    assert_eq!(refusal.kind, "ureq::Error");
    assert!(!refusal.reason.is_empty(), "the reason must be named");
}

#[test]
fn a_silent_collector_is_given_up_within_the_budget() {
    let silent = TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", silent.local_addr().expect("local address"));
    let started = Instant::now();
    let refusal = plain_transport()
        .post(&request_to(&base), Duration::from_millis(200))
        .unwrap_err();
    assert_eq!(refusal.wait_at_least, Some(Duration::ZERO));
    assert_eq!(refusal.kind, "timeout");
    assert!(started.elapsed() < PATIENCE, "the request must be cut off");
}

#[test]
fn an_exhausted_budget_sends_nothing() {
    let collector = Collector::answering(vec![accepted()]);
    let refusal = plain_transport()
        .post(&request_to(&collector.endpoint), Duration::ZERO)
        .unwrap_err();
    assert_eq!(refusal.wait_at_least, None);
    assert_eq!(refusal.kind, "timeout");
    assert!(collector.deliveries().is_empty());
}
