use std::{sync::Arc, time::Instant};

use adapters::HEALTH_PATH;
use axum::{
    Router,
    extract::{MatchedPath, Request, State},
    http::{HeaderMap, StatusCode, Version, header, uri::Authority},
    middleware::{Next, from_fn_with_state},
    response::Response,
};
use opentelemetry::{
    KeyValue, global, metrics::Histogram, propagation::TextMapPropagator as _, trace::Status,
};
use opentelemetry_http::HeaderExtractor;
use opentelemetry_sdk::propagation::TraceContextPropagator;
use tracing::{Instrument as _, Span, field::Empty};
use tracing_opentelemetry::OpenTelemetrySpanExt as _;

use super::export::scope;

const DURATION_BOUNDARIES: [f64; 14] = [
    0.005, 0.01, 0.025, 0.05, 0.075, 0.1, 0.25, 0.5, 0.75, 1.0, 2.5, 5.0, 7.5, 10.0,
];
const OTHER_METHOD: &str = "_OTHER";
const UNKNOWN_METHOD_NAME: &str = "HTTP";
const SCHEME: &str = "http";

#[derive(Clone, Debug)]
struct Observer {
    known_methods: Arc<[String]>,
    duration: Histogram<f64>,
}

#[derive(Debug)]
struct Facts {
    method: String,
    known: bool,
    route: Option<String>,
    path: String,
    query: Option<String>,
    version: &'static str,
    host: Option<Authority>,
    user_agent: Option<String>,
}

pub fn observed(router: Router, known_methods: &[String]) -> Router {
    let duration = global::meter_with_scope(scope())
        .f64_histogram("http.server.request.duration")
        .with_unit("s")
        .with_description("Duration of HTTP server requests.")
        .with_boundaries(DURATION_BOUNDARIES.to_vec())
        .build();
    let observer = Observer {
        known_methods: known_methods.into(),
        duration,
    };
    router.layer(from_fn_with_state(observer, observe))
}

async fn observe(State(observer): State<Observer>, request: Request, next: Next) -> Response {
    let facts = Facts::of(&request, &observer.known_methods);
    let span = if facts.route.as_deref() == Some(HEALTH_PATH) {
        Span::none()
    } else {
        facts.span(request.headers())
    };
    let started = Instant::now();
    let response = next.run(request).instrument(span.clone()).await;
    let status = response.status();
    settle(&span, status);
    observer
        .duration
        .record(started.elapsed().as_secs_f64(), &facts.attributes(status));
    response
}

fn settle(span: &Span, status: StatusCode) {
    span.record("http.response.status_code", i64::from(status.as_u16()));
    if let Some(error_type) = error_type_of(status) {
        span.set_attribute("error.type", error_type);
        span.set_status(Status::error(""));
    }
}

fn error_type_of(status: StatusCode) -> Option<String> {
    status
        .is_server_error()
        .then(|| status.as_str().to_string())
}

impl Facts {
    fn of(request: &Request, known_methods: &[String]) -> Self {
        let method = request.method().as_str().to_string();
        let headers = request.headers();
        Self {
            known: known_methods.contains(&method),
            method,
            route: request
                .extensions()
                .get::<MatchedPath>()
                .map(|matched| matched.as_str().to_string()),
            path: request.uri().path().to_string(),
            query: request.uri().query().map(str::to_string),
            version: protocol_version(request.version()),
            host: text_header(headers, &header::HOST).and_then(|host| host.parse().ok()),
            user_agent: text_header(headers, &header::USER_AGENT),
        }
    }

    fn method(&self) -> &str {
        if self.known {
            &self.method
        } else {
            OTHER_METHOD
        }
    }

    fn span_name(&self) -> String {
        let method = if self.known {
            &self.method
        } else {
            UNKNOWN_METHOD_NAME
        };
        self.route
            .as_ref()
            .map_or_else(|| method.to_string(), |route| format!("{method} {route}"))
    }

    fn span(&self, headers: &HeaderMap) -> Span {
        let host = self.host.as_ref();
        let span = tracing::info_span!(
            parent: None,
            "pm3.http.request",
            otel.name = self.span_name(),
            otel.kind = "server",
            http.request.method = self.method(),
            http.request.method_original = (!self.known).then_some(self.method.as_str()),
            http.response.status_code = Empty,
            http.route = self.route.as_deref(),
            network.protocol.version = self.version,
            server.address = host.map(Authority::host),
            server.port = host.and_then(Authority::port_u16).map(i64::from),
            url.path = self.path.as_str(),
            url.query = self.query.as_deref(),
            url.scheme = SCHEME,
            user_agent.original = self.user_agent.as_deref(),
        );
        let caller = TraceContextPropagator::new().extract(&HeaderExtractor(headers));
        span.set_parent(caller).ok();
        span
    }

    fn attributes(&self, status: StatusCode) -> Vec<KeyValue> {
        let mut attributes = vec![
            KeyValue::new("http.request.method", self.method().to_string()),
            KeyValue::new("http.response.status_code", i64::from(status.as_u16())),
            KeyValue::new("network.protocol.version", self.version),
            KeyValue::new("url.scheme", SCHEME),
        ];
        attributes.extend(
            self.route
                .clone()
                .map(|route| KeyValue::new("http.route", route)),
        );
        attributes.extend(error_type_of(status).map(|kind| KeyValue::new("error.type", kind)));
        attributes
    }
}

fn text_header(headers: &HeaderMap, name: &header::HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

const fn protocol_version(version: Version) -> &'static str {
    match version {
        Version::HTTP_10 => "1.0",
        Version::HTTP_2 => "2",
        _ => "1.1",
    }
}

#[cfg(test)]
#[path = "../tests/telemetry_http_tests.rs"]
mod tests;
