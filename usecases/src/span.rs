use tracing::{Span, field::Empty};

const FAILED: &str = "ERROR";

pub fn fail_span(span: &Span, error_type: &str) {
    span.record("otel.status_code", FAILED);
    span.record("error.type", error_type);
}

pub fn memory_restart_span(app: &str) -> Span {
    tracing::info_span!(
        parent: None,
        "pm3.app.memory_restart",
        pm3.app.name = app,
        otel.status_code = Empty,
        error.type = Empty,
    )
}

pub fn liveness_restart_span(app: &str) -> Span {
    tracing::info_span!(
        parent: None,
        "pm3.app.liveness_restart",
        pm3.app.name = app,
        otel.status_code = Empty,
        error.type = Empty,
    )
}

#[cfg(test)]
#[path = "tests/span_tests.rs"]
mod tests;
