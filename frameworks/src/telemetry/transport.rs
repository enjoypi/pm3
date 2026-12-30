use std::time::Duration;

use opentelemetry_proto::tonic::collector::logs::v1::ExportLogsServiceResponse;
use prost::Message as _;
use ureq::{
    Agent, Body,
    http::{Response, StatusCode, header::RETRY_AFTER},
};

const CONTENT_TYPE: &str = "application/x-protobuf";
const USER_AGENT: &str = concat!("pm3/", env!("CARGO_PKG_VERSION"));
const REPLY_LIMIT_BYTES: u64 = 4 * 1024 * 1024;
const TRANSIENT_STATUSES: [StatusCode; 5] = [
    StatusCode::REQUEST_TIMEOUT,
    StatusCode::TOO_MANY_REQUESTS,
    StatusCode::BAD_GATEWAY,
    StatusCode::SERVICE_UNAVAILABLE,
    StatusCode::GATEWAY_TIMEOUT,
];

#[derive(Debug)]
pub struct Transport {
    agent: Agent,
    endpoint: String,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Refusal {
    pub reason: String,
    pub wait_at_least: Option<Duration>,
}

impl Transport {
    pub fn new(endpoint: &str) -> Self {
        let agent = Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            .build()
            .new_agent();
        Self {
            agent,
            endpoint: endpoint.to_string(),
        }
    }

    pub fn post(&self, batch: &[u8], budget: Duration) -> Result<(), Refusal> {
        let reply = self
            .agent
            .post(&self.endpoint)
            .config()
            .timeout_global(Some(budget))
            .build()
            .content_type(CONTENT_TYPE)
            .send(batch)
            .map_err(|error| Refusal {
                reason: error.to_string(),
                wait_at_least: Some(Duration::ZERO),
            })?;
        if reply.status().is_success() {
            return acknowledge(reply);
        }
        Err(refuse(&reply))
    }
}

fn acknowledge(mut reply: Response<Body>) -> Result<(), Refusal> {
    let body = reply
        .body_mut()
        .with_config()
        .limit(REPLY_LIMIT_BYTES)
        .read_to_vec()
        .unwrap_or_default();
    ExportLogsServiceResponse::decode(body.as_slice())
        .unwrap_or_default()
        .partial_success
        .filter(|partial| partial.rejected_log_records > 0)
        .map_or(Ok(()), |partial| {
            Err(Refusal {
                reason: format!(
                    "{} log records rejected: {}",
                    partial.rejected_log_records, partial.error_message
                ),
                wait_at_least: None,
            })
        })
}

fn refuse(reply: &Response<Body>) -> Refusal {
    Refusal {
        reason: format!("http status {}", reply.status().as_u16()),
        wait_at_least: TRANSIENT_STATUSES
            .contains(&reply.status())
            .then(|| retry_after(reply)),
    }
}

fn retry_after(reply: &Response<Body>) -> Duration {
    reply
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
        .map_or(Duration::ZERO, Duration::from_secs)
}

#[cfg(test)]
#[path = "../tests/telemetry_transport_tests.rs"]
mod tests;
