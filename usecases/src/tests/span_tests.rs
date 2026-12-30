use test_trace::SpanLog;

use super::*;

#[test]
fn a_failed_span_carries_its_status_and_type() {
    let log = SpanLog::start();

    fail_span(&memory_restart_span("web"), "timeout");

    let span = log.named("pm3.app.memory_restart");
    assert_eq!(span.field("pm3.app.name"), Some("web"));
    assert_eq!(span.field("otel.status_code"), Some("ERROR"));
    assert_eq!(span.field("error.type"), Some("timeout"));
}

#[test]
fn a_forced_restart_starts_a_trace_of_its_own() {
    let log = SpanLog::start();
    let _caller = tracing::info_span!("caller").entered();

    drop(memory_restart_span("web"));
    drop(liveness_restart_span("api"));

    for name in ["pm3.app.memory_restart", "pm3.app.liveness_restart"] {
        assert_eq!(log.named(name).parent, None, "{name}");
    }
}

#[test]
fn a_healthy_span_says_nothing_about_failure() {
    let log = SpanLog::start();

    drop(liveness_restart_span("api"));

    let span = log.named("pm3.app.liveness_restart");
    assert_eq!(span.field("otel.status_code"), None);
    assert_eq!(span.field("error.type"), None);
}
