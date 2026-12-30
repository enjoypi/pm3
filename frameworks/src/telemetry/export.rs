use std::time::Duration;

use adapters::TelemetryConfig;
use opentelemetry::KeyValue;
use opentelemetry_appender_tracing::layer::OpenTelemetryTracingBridge;
use opentelemetry_sdk::{
    Resource,
    logs::{SdkLogger, SdkLoggerProvider},
};

use super::shipper::Shipper;

#[derive(Debug)]
pub struct LogExport {
    provider: SdkLoggerProvider,
    flush_timeout: Duration,
}

impl LogExport {
    pub fn start(cfg: &TelemetryConfig) -> Option<Self> {
        if cfg.otlp.endpoint.is_empty() {
            return None;
        }
        let resource = Resource::builder()
            .with_service_name(cfg.service_name.clone())
            .with_attribute(KeyValue::new("service.version", env!("CARGO_PKG_VERSION")))
            .build();
        Some(Self {
            provider: SdkLoggerProvider::builder()
                .with_resource(resource)
                .with_batch_exporter(Shipper::new(&cfg.otlp))
                .build(),
            flush_timeout: Duration::from_millis(cfg.otlp.flush_timeout_ms),
        })
    }

    pub fn bridge(&self) -> OpenTelemetryTracingBridge<SdkLoggerProvider, SdkLogger> {
        OpenTelemetryTracingBridge::new(&self.provider)
    }
}

impl Drop for LogExport {
    fn drop(&mut self) {
        if let Err(error) = self.provider.shutdown_with_timeout(self.flush_timeout) {
            tracing::warn!(
                feature = "telemetry",
                action = "flush",
                result = "failed",
                reason = %error,
                "the last daemon logs did not reach the otlp collector, they stay in pm3.log only",
            );
        }
    }
}

#[cfg(test)]
#[path = "../tests/telemetry_export_tests.rs"]
mod tests;
