use std::time::Duration;

use opentelemetry::{
    InstrumentationScope,
    logs::{LogRecord as _, Severity},
};
use opentelemetry_sdk::{
    error::OTelSdkResult,
    logs::{LogProcessor, SdkLogRecord},
};

use super::severity::{FATAL, is_fatal, is_named};

#[derive(Debug)]
pub struct Stamp;

impl LogProcessor for Stamp {
    fn emit(&self, record: &mut SdkLogRecord, _scope: &InstrumentationScope) {
        if let Some(observed) = record.observed_timestamp() {
            record.set_timestamp(observed);
        }
        let name = record.event_name().unwrap_or_default();
        if is_fatal(name) {
            record.set_severity_text(FATAL);
            record.set_severity_number(Severity::Fatal);
        }
        if !is_named(name) {
            record.set_event_name("");
        }
    }

    fn force_flush(&self) -> OTelSdkResult {
        Ok(())
    }

    fn shutdown_with_timeout(&self, _timeout: Duration) -> OTelSdkResult {
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/telemetry_stamp_tests.rs"]
mod tests;
