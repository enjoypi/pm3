use std::{collections::BTreeMap, fmt, time::SystemTime};

use adapters::{LogLine, LogTrace, LogValue};
use opentelemetry::{Context, trace::TraceContextExt as _};
use tracing::{
    Event, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{
    fmt::{FmtContext, FormatEvent, FormatFields, format::Writer},
    registry::LookupSpan,
};

use super::severity::{event_name_of, severity_of};

const BODY_FIELD: &str = "message";

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum RecordFormat {
    Json,
    Pretty,
}

impl<S, N> FormatEvent<S, N> for RecordFormat
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _context: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        self.write(&mut writer, event)
    }
}

impl RecordFormat {
    fn write(self, writer: &mut Writer<'_>, event: &Event<'_>) -> fmt::Result {
        let line = log_line(event);
        let shown = match self {
            Self::Json => line.to_json(),
            Self::Pretty => line.to_text(),
        };
        writeln!(writer, "{shown}")
    }
}

fn log_line(event: &Event<'_>) -> LogLine {
    let metadata = event.metadata();
    let (severity_text, severity) = severity_of(metadata);
    let mut fields = Fields::default();
    event.record(&mut fields);
    LogLine {
        time_unix_nano: nanos_since_epoch(SystemTime::now()),
        severity_text,
        severity_number: severity as i32,
        event_name: event_name_of(metadata),
        body: fields.body,
        trace: active_trace(),
        scope: metadata.target().to_string(),
        attributes: fields.attributes,
    }
}

fn nanos_since_epoch(now: SystemTime) -> i64 {
    now.duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_nanos()).ok())
        .unwrap_or_default()
}

fn active_trace() -> Option<LogTrace> {
    let context = Context::current();
    let span = context.span();
    let active = span.span_context();
    active.is_valid().then(|| LogTrace {
        trace_id: active.trace_id().to_string(),
        span_id: active.span_id().to_string(),
        trace_flags: format!("{:02x}", active.trace_flags().to_u8()),
    })
}

#[derive(Default)]
struct Fields {
    body: String,
    attributes: BTreeMap<&'static str, LogValue>,
}

impl Fields {
    fn keep(&mut self, field: &Field, value: LogValue) {
        self.attributes.insert(field.name(), value);
    }

    fn keep_text(&mut self, field: &Field, text: String) {
        if field.name() == BODY_FIELD {
            self.body = text;
        } else {
            self.keep(field, LogValue::Text(text));
        }
    }
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.keep_text(field, format!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.keep_text(field, value.to_string());
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.keep(field, LogValue::Signed(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.keep(field, LogValue::Unsigned(value));
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.keep(field, LogValue::Float(value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.keep(field, LogValue::Flag(value));
    }
}

#[cfg(test)]
#[path = "../tests/telemetry_record_format_tests.rs"]
mod tests;
