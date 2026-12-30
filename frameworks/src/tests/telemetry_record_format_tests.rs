use opentelemetry::trace::{SpanContext, SpanId, TraceFlags, TraceId, TraceState};

use super::*;
use crate::telemetry::test_helpers::lines_during;

const TRACE_ID: &str = "0af7651916cd43dd8448eb211c80319c";
const SPAN_ID: &str = "b7ad6b7169203331";

fn only_line(format: RecordFormat, work: impl FnOnce()) -> String {
    let mut lines = lines_during(format, work);
    assert_eq!(lines.len(), 1, "got: {lines:?}");
    lines.remove(0)
}

fn announce() {
    tracing::warn!(
        name: "pm3.app.probed",
        {
            pm3.app.name = "web",
            pm3.count = 3_u64,
            process.exit.code = -1_i64,
            pm3.ratio = 0.5,
            pm3.removed = true,
            exception.message = %"gone",
        },
        "a probe {}", "answered",
    );
}

#[test]
fn an_event_keeps_the_type_of_every_attribute() {
    let line = only_line(RecordFormat::Json, announce);
    for part in [
        r#""severity_text":"WARN","severity_number":13"#,
        r#""event_name":"pm3.app.probed""#,
        r#""body":"a probe answered""#,
        r#""scope":{"name":"frameworks::telemetry::record_format::tests"}"#,
        r#""exception.message":"gone","pm3.app.name":"web","pm3.count":3,"pm3.ratio":0.5,"pm3.removed":true,"process.exit.code":-1"#,
    ] {
        assert!(line.contains(part), "got: {line}");
    }
    assert!(!line.contains("trace_id"), "got: {line}");
}

#[test]
fn an_event_inside_a_span_names_it() {
    let parent = SpanContext::new(
        TraceId::from_hex(TRACE_ID).expect("a trace id"),
        SpanId::from_hex(SPAN_ID).expect("a span id"),
        TraceFlags::SAMPLED,
        true,
        TraceState::NONE,
    );
    let _entered = Context::new().with_remote_span_context(parent).attach();
    let line = only_line(RecordFormat::Json, announce);
    let ids = format!(r#""trace_id":"{TRACE_ID}","span_id":"{SPAN_ID}","trace_flags":"01""#);
    assert!(line.contains(&ids), "got: {line}");
}

#[test]
fn an_unnamed_event_has_no_event_name() {
    let line = only_line(RecordFormat::Json, || {
        tracing::info!(message = "hello");
    });
    assert!(line.contains(r#""body":"hello""#), "got: {line}");
    assert!(!line.contains("event_name"), "got: {line}");
}

#[test]
fn a_pretty_line_reads_as_text() {
    let line = only_line(RecordFormat::Pretty, announce);
    assert!(
        line.contains(
            " WARN pm3.app.probed frameworks::telemetry::record_format::tests: a probe answered"
        ),
        "got: {line}"
    );
}

#[test]
fn every_level_has_its_severity_number() {
    let lines = lines_during(RecordFormat::Json, || {
        tracing::trace!("t");
        tracing::debug!("d");
        tracing::info!("i");
        tracing::warn!("w");
        tracing::error!("e");
        tracing::error!(name: "exception", "f");
    });
    let expected = [
        ("TRACE", 1),
        ("DEBUG", 5),
        ("INFO", 9),
        ("WARN", 13),
        ("ERROR", 17),
        ("FATAL", 21),
    ];
    assert_eq!(lines.len(), expected.len());
    for (line, (text, number)) in lines.iter().zip(expected) {
        let severity = format!(r#""severity_text":"{text}","severity_number":{number},"#);
        assert!(line.contains(&severity), "got: {line}");
    }
}

#[test]
fn a_clock_before_the_epoch_reads_as_unknown() {
    assert_eq!(nanos_since_epoch(SystemTime::UNIX_EPOCH), 0);
    let before = SystemTime::UNIX_EPOCH - std::time::Duration::from_secs(1);
    assert_eq!(nanos_since_epoch(before), 0);
}
