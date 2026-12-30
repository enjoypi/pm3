use std::{
    fmt,
    time::{Duration, SystemTime},
};

use opentelemetry_http::{Bytes, Request, Response};
use ureq::{
    Agent, Body,
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{CONTENT_ENCODING, CONTENT_TYPE, RETRY_AFTER, USER_AGENT},
    },
    tls::TlsConfig,
};

const PRODUCT: &str = concat!("pm3/", env!("CARGO_PKG_VERSION"));
const TRANSIENT_STATUSES: [StatusCode; 5] = [
    StatusCode::REQUEST_TIMEOUT,
    StatusCode::TOO_MANY_REQUESTS,
    StatusCode::BAD_GATEWAY,
    StatusCode::SERVICE_UNAVAILABLE,
    StatusCode::GATEWAY_TIMEOUT,
];

const TIMED_OUT: &str = "timeout";
const REPLY_TOO_LARGE: &str = "response_too_large";
const UNREACHABLE: &str = "ureq::Error";

#[derive(Debug)]
pub struct Transport {
    agent: Agent,
    headers: HeaderMap,
    reply_limit: u64,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Refusal {
    pub kind: String,
    pub reason: String,
    pub wait_at_least: Option<Duration>,
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.reason)
    }
}

impl std::error::Error for Refusal {}

impl Transport {
    pub fn new(tls: TlsConfig, headers: HeaderMap, reply_limit: u64) -> Self {
        let agent = Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .tls_config(tls)
            .build()
            .new_agent();
        Self {
            agent,
            headers,
            reply_limit,
        }
    }

    pub fn post(
        &self,
        request: &Request<Bytes>,
        budget: Duration,
    ) -> Result<Response<Bytes>, Refusal> {
        if budget.is_zero() {
            return Err(out_of_time());
        }
        let outgoing = self
            .agent
            .configure_request(self.dressed(request))
            .timeout_global(Some(budget))
            .build();
        let reply = self
            .agent
            .run(outgoing)
            .map_err(|error| unanswered(&error))?;
        if !reply.status().is_success() {
            return Err(refuse(&reply));
        }
        self.read(reply)
    }

    fn dressed<'r>(&self, request: &'r Request<Bytes>) -> Request<&'r [u8]> {
        let mut outgoing = Request::new(request.body().as_ref());
        *outgoing.method_mut() = request.method().clone();
        *outgoing.uri_mut() = request.uri().clone();
        let headers = outgoing.headers_mut();
        for name in [CONTENT_TYPE, CONTENT_ENCODING] {
            if let Some(value) = request.headers().get(&name) {
                headers.insert(name, value.clone());
            }
        }
        headers.insert(USER_AGENT, user_agent(request.headers()));
        headers.extend(self.headers.clone());
        outgoing
    }

    fn read(&self, reply: Response<Body>) -> Result<Response<Bytes>, Refusal> {
        let (parts, mut body) = reply.into_parts();
        let bytes = body
            .with_config()
            .limit(self.reply_limit)
            .read_to_vec()
            .map_err(|error| unanswered(&error))?;
        Ok(Response::from_parts(parts, Bytes::from(bytes)))
    }
}

fn user_agent(headers: &HeaderMap) -> HeaderValue {
    let exporter = headers
        .get(USER_AGENT)
        .map_or(&b""[..], HeaderValue::as_bytes);
    HeaderValue::from_bytes(&[PRODUCT.as_bytes(), exporter].join(&b' '))
        .expect("internal error: two header values joined by a space stay a header value")
}

fn out_of_time() -> Refusal {
    Refusal {
        kind: TIMED_OUT.to_string(),
        reason: "the export ran out of time before it reached the collector".to_string(),
        wait_at_least: None,
    }
}

fn unanswered(error: &ureq::Error) -> Refusal {
    let (kind, wait_at_least) = if matches!(error, ureq::Error::BodyExceedsLimit(_)) {
        (REPLY_TOO_LARGE, None)
    } else if matches!(error, ureq::Error::Timeout(_)) {
        (TIMED_OUT, Some(Duration::ZERO))
    } else {
        (UNREACHABLE, Some(Duration::ZERO))
    };
    Refusal {
        kind: kind.to_string(),
        reason: error.to_string(),
        wait_at_least,
    }
}

fn refuse(reply: &Response<Body>) -> Refusal {
    let status = reply.status();
    Refusal {
        kind: status.as_str().to_string(),
        reason: format!("http status {}", status.as_u16()),
        wait_at_least: TRANSIENT_STATUSES
            .contains(&status)
            .then(|| retry_after(reply.headers(), SystemTime::now())),
    }
}

fn retry_after(headers: &HeaderMap, now: SystemTime) -> Duration {
    headers
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| parse_wait(value, now))
        .unwrap_or_default()
}

fn parse_wait(value: &str, now: SystemTime) -> Option<Duration> {
    if let Ok(seconds) = value.parse() {
        return Some(Duration::from_secs(seconds));
    }
    let due = httpdate::parse_http_date(value).ok()?;
    Some(due.duration_since(now).unwrap_or_default())
}

#[cfg(test)]
#[path = "../tests/telemetry_transport_tests.rs"]
mod tests;
