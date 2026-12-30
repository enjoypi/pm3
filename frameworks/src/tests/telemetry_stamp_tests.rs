use std::time::SystemTime;

use opentelemetry::logs::{Logger as _, LoggerProvider as _};
use opentelemetry_sdk::logs::SdkLoggerProvider;

use super::*;

fn stamped(event_name: Option<&'static str>, observed: Option<SystemTime>) -> SdkLogRecord {
    let mut record = SdkLoggerProvider::builder()
        .build()
        .logger("pm3")
        .create_log_record();
    record.set_severity_number(Severity::Error);
    record.set_severity_text("ERROR");
    if let Some(name) = event_name {
        record.set_event_name(name);
    }
    if let Some(at) = observed {
        record.set_observed_timestamp(at);
    }
    Stamp.emit(&mut record, &InstrumentationScope::builder("pm3").build());
    record
}

#[test]
fn a_record_is_dated_when_it_was_observed() {
    let now = SystemTime::now();
    assert_eq!(stamped(None, Some(now)).timestamp(), Some(now));
    assert_eq!(stamped(None, None).timestamp(), None);
}

#[test]
fn a_named_event_keeps_its_name_and_severity() {
    let record = stamped(Some("pm3.app.started"), None);
    assert_eq!(record.event_name(), Some("pm3.app.started"));
    assert_eq!(record.severity_number(), Some(Severity::Error));
    assert_eq!(record.severity_text(), Some("ERROR"));
}

#[test]
fn a_name_made_of_a_source_position_is_no_event_name() {
    let record = stamped(Some("event src/lib.rs:1"), None);
    assert_eq!(record.event_name(), Some(""));
}

#[test]
fn an_error_nobody_handled_is_fatal() {
    for name in ["exception", "pm3.daemon.exception"] {
        let record = stamped(Some(name), None);
        assert_eq!(record.severity_number(), Some(Severity::Fatal));
        assert_eq!(record.severity_text(), Some("FATAL"));
    }
}

#[test]
fn a_stamp_holds_nothing_back() {
    Stamp.force_flush().expect("nothing to flush");
    Stamp
        .shutdown_with_timeout(Duration::ZERO)
        .expect("nothing to close");
}
