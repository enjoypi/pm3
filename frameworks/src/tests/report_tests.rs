use super::*;
use crate::telemetry::test_helpers::events_during;

fn usage_error() -> Error {
    Error::InlineUsage {
        reason: "no program".to_string(),
    }
}

#[test]
fn a_command_reports_its_outcome_as_an_exit_code() {
    assert_eq!(report(Ok(()), false), ExitCode::SUCCESS);
    assert_eq!(report(Err(usage_error()), false), ExitCode::FAILURE);
    assert_eq!(report(Err(usage_error()), true), ExitCode::FAILURE);
}

#[test]
fn a_failed_daemon_logs_a_fatal_exception() {
    let events = events_during(|| log_daemon_failure(&usage_error()));
    let [event] = events.as_slice() else {
        panic!("exactly one event: {events:?}");
    };
    for part in [
        r#""severity_text":"FATAL","severity_number":21"#,
        r#""event_name":"pm3.daemon.exception""#,
        r#""exception.message":"cannot start: no program""#,
        r#""exception.type":"frameworks::Error""#,
    ] {
        assert!(event.contains(part), "got: {event}");
    }
}

#[test]
fn a_panic_logs_a_fatal_exception() {
    let events = events_during(|| {
        log_panics();
        std::panic::catch_unwind(|| panic!("out of cheese")).unwrap_err();
        drop(std::panic::take_hook());
    });
    let [event] = events.as_slice() else {
        panic!("exactly one event: {events:?}");
    };
    for part in [
        r#""severity_text":"FATAL","severity_number":21"#,
        r#""event_name":"exception""#,
        r#""exception.message":"panicked at "#,
        "out of cheese",
    ] {
        assert!(event.contains(part), "got: {event}");
    }
}

#[test]
fn a_stacktrace_appears_only_when_one_was_captured() {
    assert_eq!(stacktrace_of(&Backtrace::disabled()), None);
    let captured = stacktrace_of(&Backtrace::force_capture()).expect("a stacktrace");
    assert_ne!(captured, "");
}
