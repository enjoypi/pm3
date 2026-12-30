use axum::{body::Body, routing::get};
use opentelemetry_proto::tonic::{
    metrics::v1::{HistogramDataPoint, metric::Data},
    trace::v1::{Span as SentSpan, span::SpanKind, status::StatusCode as SentStatus},
};
use tower::ServiceExt as _;

use super::*;
use crate::{
    otlp_collector::{Collector, hex, int_of, text_of},
    telemetry::test_helpers::Recording,
};

const APP_ROUTE: &str = "/apps/{name}";
const BROKEN_PATH: &str = "/broken";
const TRACE_ID: &str = "0af7651916cd43dd8448eb211c80319c";
const CALLER_SPAN_ID: &str = "b7ad6b7169203331";

fn api() -> Router {
    let known_methods = ["GET".to_string(), "POST".to_string()];
    let router = Router::new()
        .route(HEALTH_PATH, get(|| async { "up" }))
        .route(APP_ROUTE, get(|| async { "an app" }))
        .route(
            BROKEN_PATH,
            get(|| async { StatusCode::SERVICE_UNAVAILABLE }),
        );
    observed(router, &known_methods)
}

fn asking(method: &str, target: &str) -> Request {
    Request::builder()
        .method(method)
        .uri(target)
        .body(Body::empty())
        .expect("a request")
}

async fn collected(requests: Vec<Request>) -> Collector {
    let recording = Recording::start();
    let api = api();
    for request in requests {
        api.clone().oneshot(request).await.expect("a response");
    }
    recording.finish()
}

async fn span_for(request: Request) -> SentSpan {
    collected(vec![request]).await.find_span(|_span| true)
}

fn text(span: &SentSpan, key: &str) -> Option<String> {
    text_of(&span.attributes, key)
}

fn is_error(span: &SentSpan) -> bool {
    span.status
        .as_ref()
        .is_some_and(|status| status.code() == SentStatus::Error)
}

fn durations(collector: &Collector) -> Vec<HistogramDataPoint> {
    let metric = collector.find_metric(|metric| metric.name == "http.server.request.duration");
    assert_eq!(metric.unit, "s");
    let Some(Data::Histogram(histogram)) = metric.data else {
        panic!("a histogram is sent: {metric:?}");
    };
    histogram.data_points
}

#[tokio::test]
async fn a_request_becomes_a_server_span_named_after_its_route() {
    let mut request = asking("GET", "/apps/web?lines=5");
    let headers = request.headers_mut();
    headers.insert(header::HOST, "localhost:8080".parse().expect("a header"));
    headers.insert(header::USER_AGENT, "pm3/2.0.0".parse().expect("a header"));

    let span = span_for(request).await;

    assert_eq!(span.name, "GET /apps/{name}");
    assert_eq!(span.kind(), SpanKind::Server);
    for (key, value) in [
        ("http.request.method", "GET"),
        ("http.route", APP_ROUTE),
        ("network.protocol.version", "1.1"),
        ("server.address", "localhost"),
        ("url.path", "/apps/web"),
        ("url.query", "lines=5"),
        ("url.scheme", "http"),
        ("user_agent.original", "pm3/2.0.0"),
    ] {
        assert_eq!(text(&span, key).as_deref(), Some(value), "{key}");
    }
    assert_eq!(int_of(&span.attributes, "server.port"), Some(8080));
    assert_eq!(
        int_of(&span.attributes, "http.response.status_code"),
        Some(200)
    );
    assert_eq!(text(&span, "http.request.method_original"), None);
    assert!(!is_error(&span), "got: {:?}", span.status);
}

#[tokio::test]
async fn a_request_without_a_route_is_named_after_its_method() {
    let span = span_for(asking("POST", "/nowhere")).await;
    assert_eq!(span.name, "POST");
    assert_eq!(text(&span, "http.route"), None);
    assert_eq!(text(&span, "url.query"), None);
    assert_eq!(text(&span, "server.address"), None);
    assert_eq!(text(&span, "error.type"), None);
    assert!(!is_error(&span), "a client mistake is no server error");
}

#[tokio::test]
async fn an_unknown_method_cannot_grow_the_set_of_names() {
    let span = span_for(asking("BREW", "/apps/web")).await;
    assert_eq!(span.name, "HTTP /apps/{name}");
    assert_eq!(
        text(&span, "http.request.method").as_deref(),
        Some("_OTHER")
    );
    assert_eq!(
        text(&span, "http.request.method_original").as_deref(),
        Some("BREW")
    );
}

#[tokio::test]
async fn a_server_error_fails_the_span() {
    let span = span_for(asking("GET", BROKEN_PATH)).await;
    assert!(is_error(&span), "got: {:?}", span.status);
    assert_eq!(text(&span, "error.type").as_deref(), Some("503"));
}

#[tokio::test]
async fn a_caller_that_is_traced_becomes_the_parent() {
    let mut request = asking("GET", "/apps/web");
    let traceparent = format!("00-{TRACE_ID}-{CALLER_SPAN_ID}-01");
    let headers = request.headers_mut();
    headers.insert("traceparent", traceparent.parse().expect("a header"));
    headers.insert("tracestate", "vendor=1".parse().expect("a header"));

    let span = span_for(request).await;

    assert_eq!(hex(&span.trace_id), TRACE_ID);
    assert_eq!(hex(&span.parent_span_id), CALLER_SPAN_ID);
    assert_eq!(span.trace_state, "vendor=1");
}

#[tokio::test]
async fn a_health_check_is_measured_but_not_traced() {
    let collector = collected(vec![asking("GET", HEALTH_PATH)]).await;
    let points = durations(&collector);
    let [point] = points.as_slice() else {
        panic!("one series is measured: {points:?}");
    };
    assert_eq!(
        text_of(&point.attributes, "http.route").as_deref(),
        Some(HEALTH_PATH)
    );
    assert!(
        collector
            .deliveries()
            .iter()
            .all(|sent| sent.spans().is_empty()),
        "the cli polls this route"
    );
}

#[tokio::test]
async fn every_request_is_measured_by_its_attributes() {
    let requests = vec![
        asking("GET", "/apps/web"),
        asking("GET", "/apps/api"),
        asking("BREW", BROKEN_PATH),
        asking("GET", BROKEN_PATH),
    ];
    let points = durations(&collected(requests).await);
    let find = |method: &str, status: i64| {
        points
            .iter()
            .find(|point| {
                text_of(&point.attributes, "http.request.method").as_deref() == Some(method)
                    && int_of(&point.attributes, "http.response.status_code") == Some(status)
            })
            .unwrap_or_else(|| panic!("{method} {status} is measured: {points:?}"))
    };
    let served = find("GET", 200);
    assert_eq!(served.count, 2, "one series per route, not per path");
    assert_eq!(served.explicit_bounds, DURATION_BOUNDARIES);
    assert_eq!(
        text_of(&served.attributes, "url.scheme").as_deref(),
        Some("http")
    );
    assert_eq!(text_of(&served.attributes, "error.type"), None);
    assert_eq!(find("_OTHER", 405).count, 1);
    let broken = find("GET", 503);
    assert_eq!(
        text_of(&broken.attributes, "error.type").as_deref(),
        Some("503")
    );
}

#[test]
fn protocol_versions_carry_no_name() {
    for (version, expected) in [
        (Version::HTTP_10, "1.0"),
        (Version::HTTP_11, "1.1"),
        (Version::HTTP_2, "2"),
    ] {
        assert_eq!(protocol_version(version), expected);
    }
}
