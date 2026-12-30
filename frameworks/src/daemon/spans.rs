use adapters::SupervisionRequest;
use tracing::{Span, field::Empty};

use super::events::DaemonEvent;

macro_rules! app_span {
    ($name:literal, $app:expr) => {
        tracing::info_span!(
            parent: None,
            $name,
            pm3.app.name = $app.as_str(),
            otel.status_code = Empty,
            error.type = Empty,
        )
    };
}

macro_rules! daemon_span {
    ($name:literal) => {
        tracing::info_span!(
            parent: None,
            $name,
            otel.status_code = Empty,
            error.type = Empty,
        )
    };
}

pub fn span_of(event: &DaemonEvent) -> Span {
    match event {
        DaemonEvent::Exited { name, .. } => app_span!("pm3.app.exit", name),
        DaemonEvent::Restart { name } => app_span!("pm3.app.restart", name),
        DaemonEvent::Fire { name, .. } => app_span!("pm3.app.fire", name),
        DaemonEvent::ForceKill { name, .. } => app_span!("pm3.app.force_kill", name),
        DaemonEvent::Ready { name, .. } => app_span!("pm3.app.settle_ready", name),
        DaemonEvent::ReadyTimeout { name, .. } => app_span!("pm3.app.settle_unready", name),
        DaemonEvent::Shutdown => daemon_span!("pm3.daemon.shutdown"),
        DaemonEvent::Command(_)
        | DaemonEvent::Resolved { .. }
        | DaemonEvent::SampleMemory
        | DaemonEvent::SampleLiveness
        | DaemonEvent::LivenessChecked { .. }
        | DaemonEvent::RotateLogs
        | DaemonEvent::Survey(_) => Span::none(),
    }
}

pub fn resurrect_span() -> Span {
    daemon_span!("pm3.daemon.resurrect")
}

pub fn command_span(parent: &Span, request: &SupervisionRequest) -> Span {
    tracing::info_span!(
        parent: parent,
        "pm3.command",
        pm3.operation.name = request.action(),
        pm3.request.target = request.target(),
        otel.status_code = Empty,
        error.type = Empty,
    )
}

#[cfg(test)]
#[path = "../tests/daemon_spans_tests.rs"]
mod tests;
