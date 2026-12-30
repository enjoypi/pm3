use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use adapters::{OtlpExporterConfig, OtlpSignal};
use async_trait::async_trait;
use opentelemetry_http::{Bytes, HttpClient, HttpError, Request, Response};

use super::{
    cutoff::Cutoff,
    transport::{Refusal, Transport},
};
use crate::runtime::demote_current_thread;

const FIRST_BACKOFF: Duration = Duration::from_millis(100);
const BACKOFF_CEILING: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub struct Courier {
    signal: OtlpSignal,
    transport: Transport,
    timeout: Duration,
    cutoff: Arc<Cutoff>,
    failing: AtomicBool,
}

impl Courier {
    pub const fn new(
        signal: OtlpSignal,
        exporter: &OtlpExporterConfig,
        transport: Transport,
        cutoff: Arc<Cutoff>,
    ) -> Self {
        Self {
            signal,
            transport,
            timeout: Duration::from_millis(exporter.timeout_ms),
            cutoff,
            failing: AtomicBool::new(false),
        }
    }

    fn deliver(&self, request: &Request<Bytes>) -> Result<Response<Bytes>, Refusal> {
        let started = Instant::now();
        let mut backoff = FIRST_BACKOFF;
        loop {
            let refusal = match self.transport.post(request, self.budget(started)) {
                Ok(reply) => return Ok(reply),
                Err(refusal) => refusal,
            };
            let Some(wait_at_least) = refusal.wait_at_least else {
                return Err(refusal);
            };
            let pause = jittered(backoff).max(wait_at_least);
            if pause >= self.budget(started) {
                return Err(refusal);
            }
            self.cutoff.pause(pause);
            backoff = (backoff * 2).min(BACKOFF_CEILING);
        }
    }

    fn budget(&self, started: Instant) -> Duration {
        self.timeout
            .saturating_sub(started.elapsed())
            .min(self.cutoff.remaining())
    }

    fn settle(
        &self,
        outcome: Result<Response<Bytes>, Refusal>,
    ) -> Result<Response<Bytes>, Refusal> {
        let was_failing = self.failing.swap(outcome.is_err(), Ordering::Relaxed);
        let signal = self.signal.as_str();
        match &outcome {
            Ok(_reply) if was_failing => log_recovered(signal),
            Err(refusal) if !was_failing => log_refused(signal, refusal),
            Ok(_) | Err(_) => {}
        }
        outcome
    }
}

#[async_trait]
impl HttpClient for Courier {
    async fn send_bytes(&self, request: Request<Bytes>) -> Result<Response<Bytes>, HttpError> {
        demote_current_thread();
        Ok(self.settle(self.deliver(&request))?)
    }
}

fn log_recovered(signal: &str) {
    tracing::info!(
        name: "pm3.telemetry.export_recovered",
        { pm3.telemetry.signal = signal },
        "the otlp collector accepts daemon telemetry again",
    );
}

fn log_refused(signal: &str, refusal: &Refusal) {
    let error_type = refusal.kind.as_str();
    let reason = refusal.reason.as_str();
    tracing::warn!(
        name: "pm3.telemetry.export_failed",
        {
            pm3.telemetry.signal = signal,
            error.type = error_type,
            exception.message = reason,
        },
        "the otlp collector did not take daemon telemetry, which is lost until it recovers; logs stay in pm3.log",
    );
}

fn jittered(step: Duration) -> Duration {
    step.mul_f64(0.5 + fastrand::f64() / 2.0)
}

#[cfg(test)]
#[path = "../tests/telemetry_courier_tests.rs"]
mod tests;
