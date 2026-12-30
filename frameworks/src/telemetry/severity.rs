use opentelemetry::logs::Severity;
use tracing::{Level, Metadata};

const UNNAMED_EVENT: &str = "event ";
pub const FATAL: &str = "FATAL";

pub const PANIC_EVENT: &str = "exception";
pub const DAEMON_EXCEPTION_EVENT: &str = "pm3.daemon.exception";

pub fn is_fatal(event_name: &str) -> bool {
    [PANIC_EVENT, DAEMON_EXCEPTION_EVENT].contains(&event_name)
}

pub fn is_named(event_name: &str) -> bool {
    !event_name.starts_with(UNNAMED_EVENT)
}

pub fn event_name_of(metadata: &Metadata<'static>) -> Option<&'static str> {
    Some(metadata.name()).filter(|name| is_named(name))
}

pub fn severity_of(metadata: &Metadata<'_>) -> (&'static str, Severity) {
    if is_fatal(metadata.name()) {
        return (FATAL, Severity::Fatal);
    }
    let severity = match *metadata.level() {
        Level::TRACE => Severity::Trace,
        Level::DEBUG => Severity::Debug,
        Level::INFO => Severity::Info,
        Level::WARN => Severity::Warn,
        Level::ERROR => Severity::Error,
    };
    (metadata.level().as_str(), severity)
}
