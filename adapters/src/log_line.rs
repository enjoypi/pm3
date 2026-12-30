use std::{collections::BTreeMap, fmt::Write as _};

use chrono::{DateTime, SecondsFormat};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum LogValue {
    Text(String),
    Signed(i64),
    Unsigned(u64),
    Float(f64),
    Flag(bool),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LogTrace {
    pub trace_id: String,
    pub span_id: String,
    pub trace_flags: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LogLine {
    pub time_unix_nano: i64,
    pub severity_text: &'static str,
    pub severity_number: i32,
    pub event_name: Option<&'static str>,
    pub body: String,
    pub trace: Option<LogTrace>,
    pub scope: String,
    pub attributes: BTreeMap<&'static str, LogValue>,
}

#[derive(Serialize)]
struct Scope<'a> {
    name: &'a str,
}

#[derive(Serialize)]
struct JsonLine<'a> {
    time_unix_nano: String,
    timestamp: String,
    severity_text: &'static str,
    severity_number: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    event_name: Option<&'static str>,
    body: &'a str,
    #[serde(flatten)]
    trace: Option<&'a LogTrace>,
    scope: Scope<'a>,
    attributes: &'a BTreeMap<&'static str, LogValue>,
}

impl LogLine {
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string(&JsonLine {
            time_unix_nano: self.time_unix_nano.to_string(),
            timestamp: self.timestamp(),
            severity_text: self.severity_text,
            severity_number: self.severity_number,
            event_name: self.event_name,
            body: &self.body,
            trace: self.trace.as_ref(),
            scope: Scope { name: &self.scope },
            attributes: &self.attributes,
        })
        .expect("internal error: a log line holds only strings, numbers and flags")
    }

    #[must_use]
    pub fn to_text(&self) -> String {
        let mut line = format!("{} {:>5} ", self.timestamp(), self.severity_text);
        if let Some(name) = self.event_name {
            line.push_str(name);
            line.push(' ');
        }
        line.push_str(&self.scope);
        line.push_str(": ");
        line.push_str(&self.body);
        for (key, value) in &self.attributes {
            write!(line, " {key}={}", value.shown())
                .expect("internal error: writing to a string never fails");
        }
        if let Some(trace) = &self.trace {
            write!(
                line,
                " trace_id={} span_id={} trace_flags={}",
                trace.trace_id, trace.span_id, trace.trace_flags
            )
            .expect("internal error: writing to a string never fails");
        }
        line
    }

    fn timestamp(&self) -> String {
        DateTime::from_timestamp_nanos(self.time_unix_nano)
            .to_rfc3339_opts(SecondsFormat::Micros, true)
    }
}

impl LogValue {
    fn shown(&self) -> String {
        match self {
            Self::Text(text) => format!("{text:?}"),
            Self::Signed(number) => number.to_string(),
            Self::Unsigned(number) => number.to_string(),
            Self::Float(number) => number.to_string(),
            Self::Flag(flag) => flag.to_string(),
        }
    }
}

#[cfg(test)]
#[path = "tests/log_line_tests.rs"]
mod tests;
