use std::{
    future::ready,
    sync::atomic::{AtomicBool, Ordering},
    thread::sleep,
    time::{Duration, Instant},
};

use adapters::OtlpConfig;
use opentelemetry_proto::{
    tonic::{collector::logs::v1::ExportLogsServiceRequest, logs::v1::ResourceLogs},
    transform::{
        common::tonic::ResourceAttributesWithSchema, logs::tonic::group_logs_by_resource_and_scope,
    },
};
use opentelemetry_sdk::{
    Resource,
    error::{OTelSdkError, OTelSdkResult},
    logs::{LogBatch, LogExporter},
};
use prost::Message as _;

use super::transport::Transport;
use crate::runtime::demote_current_thread;

const FIRST_BACKOFF: Duration = Duration::from_millis(100);
const BACKOFF_CEILING: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub struct Shipper {
    transport: Transport,
    timeout: Duration,
    resource: ResourceAttributesWithSchema,
    failing: AtomicBool,
}

impl Shipper {
    pub fn new(otlp: &OtlpConfig) -> Self {
        Self {
            transport: Transport::new(&otlp.endpoint),
            timeout: Duration::from_millis(otlp.timeout_ms),
            resource: ResourceAttributesWithSchema::default(),
            failing: AtomicBool::new(false),
        }
    }

    fn deliver(&self, batch: &[u8]) -> Result<(), String> {
        let started = Instant::now();
        let mut backoff = FIRST_BACKOFF;
        loop {
            let budget = self.timeout.saturating_sub(started.elapsed());
            let Err(refusal) = self.transport.post(batch, budget) else {
                return Ok(());
            };
            let Some(wait_at_least) = refusal.wait_at_least else {
                return Err(refusal.reason);
            };
            let pause = jittered(backoff).max(wait_at_least);
            if pause >= self.timeout.saturating_sub(started.elapsed()) {
                return Err(refusal.reason);
            }
            sleep(pause);
            backoff = (backoff * 2).min(BACKOFF_CEILING);
        }
    }

    fn settle(&self, outcome: Result<(), String>) -> OTelSdkResult {
        let was_failing = self.failing.swap(outcome.is_err(), Ordering::Relaxed);
        let Err(reason) = outcome else {
            if was_failing {
                tracing::info!(
                    feature = "telemetry",
                    action = "export",
                    result = "ok",
                    "the otlp collector accepts daemon logs again",
                );
            }
            return Ok(());
        };
        if !was_failing {
            tracing::warn!(
                feature = "telemetry",
                action = "export",
                result = "failed",
                reason,
                "the otlp collector did not take the daemon logs, they stay in pm3.log only until it recovers",
            );
        }
        Err(OTelSdkError::InternalFailure(reason))
    }
}

impl LogExporter for Shipper {
    fn export(&self, batch: LogBatch<'_>) -> impl Future<Output = OTelSdkResult> + Send {
        ready(self.settle(self.deliver(&encode(&batch, &self.resource))))
    }

    fn set_resource(&mut self, resource: &Resource) {
        self.resource = resource.into();
        demote_current_thread();
    }
}

fn encode(batch: &LogBatch<'_>, resource: &ResourceAttributesWithSchema) -> Vec<u8> {
    let mut resource_logs = group_logs_by_resource_and_scope(batch, resource);
    resource_logs.iter_mut().for_each(date_and_unname);
    ExportLogsServiceRequest { resource_logs }.encode_to_vec()
}

fn date_and_unname(logs: &mut ResourceLogs) {
    for record in logs
        .scope_logs
        .iter_mut()
        .flat_map(|scope| &mut scope.log_records)
    {
        record.time_unix_nano = record.observed_time_unix_nano;
        record.event_name.clear();
    }
}

fn jittered(step: Duration) -> Duration {
    step.mul_f64(0.5 + fastrand::f64() / 2.0)
}

#[cfg(test)]
#[path = "../tests/telemetry_shipper_tests.rs"]
mod tests;
