use super::*;

fn line() -> LogLine {
    LogLine {
        time_unix_nano: 1_798_593_609_123_456_789,
        severity_text: "WARN",
        severity_number: 13,
        event_name: Some("pm3.app.ready_timeout"),
        body: "a service never became ready".to_string(),
        trace: Some(LogTrace {
            trace_id: "0af7651916cd43dd8448eb211c80319c".to_string(),
            span_id: "b7ad6b7169203331".to_string(),
            trace_flags: "01".to_string(),
        }),
        scope: "usecases::supervisor_log".to_string(),
        attributes: BTreeMap::from([
            ("pm3.app.name", LogValue::Text("web".to_string())),
            ("process.pid", LogValue::Unsigned(42)),
            ("process.exit.code", LogValue::Signed(-1)),
            ("pm3.ratio", LogValue::Float(0.5)),
            ("pm3.removed", LogValue::Flag(true)),
        ]),
    }
}

fn anonymous() -> LogLine {
    LogLine {
        event_name: None,
        trace: None,
        attributes: BTreeMap::new(),
        ..line()
    }
}

#[test]
fn a_json_line_follows_the_log_data_model() {
    assert_eq!(
        line().to_json(),
        concat!(
            r#"{"time_unix_nano":"1798593609123456789","#,
            r#""timestamp":"2026-12-30T01:20:09.123456Z","#,
            r#""severity_text":"WARN","severity_number":13,"#,
            r#""event_name":"pm3.app.ready_timeout","#,
            r#""body":"a service never became ready","#,
            r#""trace_id":"0af7651916cd43dd8448eb211c80319c","#,
            r#""span_id":"b7ad6b7169203331","trace_flags":"01","#,
            r#""scope":{"name":"usecases::supervisor_log"},"#,
            r#""attributes":{"pm3.app.name":"web","pm3.ratio":0.5,"pm3.removed":true,"#,
            r#""process.exit.code":-1,"process.pid":42}}"#
        )
    );
}

#[test]
fn a_json_line_leaves_out_what_the_record_lacks() {
    let shown = anonymous().to_json();
    for absent in ["event_name", "trace_id", "span_id", "trace_flags"] {
        assert!(!shown.contains(absent), "got: {shown}");
    }
}

#[test]
fn a_text_line_reads_left_to_right() {
    assert_eq!(
        line().to_text(),
        concat!(
            "2026-12-30T01:20:09.123456Z  WARN pm3.app.ready_timeout usecases::supervisor_log: ",
            "a service never became ready pm3.app.name=\"web\" pm3.ratio=0.5 pm3.removed=true ",
            "process.exit.code=-1 process.pid=42 ",
            "trace_id=0af7651916cd43dd8448eb211c80319c span_id=b7ad6b7169203331 trace_flags=01"
        )
    );
}

#[test]
fn a_text_line_leaves_out_what_the_record_lacks() {
    assert_eq!(
        anonymous().to_text(),
        "2026-12-30T01:20:09.123456Z  WARN usecases::supervisor_log: a service never became ready"
    );
}
