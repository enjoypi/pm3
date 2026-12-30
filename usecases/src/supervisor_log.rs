use entities::ProcessStatus;
use tracing::Span;

use crate::{
    LogRotateError, SignalError, SpecResolveError, UsecaseError,
    ports::{ExitOutcome, RotatedLog},
    span::fail_span,
};

const USECASE_ERROR: &str = "usecases::UsecaseError";
const SIGNAL_ERROR: &str = "usecases::SignalError";

pub fn log_rotated(rotated: &RotatedLog) {
    let path = rotated.path.as_str();
    let bytes = rotated.bytes;
    tracing::info!(
        name: "pm3.log.rotated",
        { file.path = path, pm3.bytes = bytes },
        "pm3 rotated a service log past its size limit",
    );
}

pub fn log_probe_ready(app: &str) {
    tracing::info!(
        name: "pm3.app.ready",
        { pm3.app.name = app },
        "pm3 marks a service online after its readiness probe passed",
    );
}

pub fn log_ready_timeout(app: &str, reason: &str) {
    tracing::warn!(
        name: "pm3.app.ready_timeout",
        { pm3.app.name = app, error.type = "timeout", pm3.reason = reason },
        "pm3 stops a service that never became ready",
    );
}

pub fn log_waiter_cancelled(app: &str) {
    tracing::warn!(
        name: "pm3.app.dependency_failed",
        { pm3.app.name = app },
        "pm3 cancels a service whose dependency never became ready",
    );
}

pub fn log_rotate_failed(error: &LogRotateError) {
    tracing::warn!(
        name: "pm3.log.scan_failed",
        { error.type = "usecases::LogRotateError", exception.message = %error },
        "pm3 could not scan the log directory for rotation",
    );
}

pub fn log_settled(app: &str, status: ProcessStatus, outcome: ExitOutcome) {
    let status = status.as_str();
    let exit = outcome.as_str();
    let exit_code = outcome.code();
    tracing::info!(
        name: "pm3.app.exited",
        {
            pm3.app.name = app,
            pm3.app.state = status,
            pm3.exit = exit,
            process.exit.code = exit_code,
        },
        "pm3 stopped supervising a service that exited",
    );
}

pub fn log_stale_restart(app: &str) {
    tracing::debug!(
        name: "pm3.app.restart_dropped",
        { pm3.app.name = app },
        "pm3 daemon dropped a restart that was cancelled while it was waiting",
    );
}

pub fn log_exit_after_delete(app: &str) {
    tracing::debug!(
        name: "pm3.app.exited_after_delete",
        { pm3.app.name = app },
        "pm3 daemon observed the exit of a service that was already deleted",
    );
}

pub fn log_spared_force_kill(app: &str, pid: u32) {
    tracing::warn!(
        name: "pm3.app.force_kill_spared",
        { pm3.app.name = app, process.pid = pid },
        "pm3 daemon spared a pid the kernel handed to another process",
    );
}

pub fn log_stuck_force_kill(app: &str, pid: u32, error: &SignalError) {
    fail_span(&Span::current(), SIGNAL_ERROR);
    tracing::warn!(
        name: "pm3.app.force_kill_failed",
        {
            pm3.app.name = app,
            process.pid = pid,
            error.type = SIGNAL_ERROR,
            exception.message = %error,
        },
        "pm3 daemon cannot force kill a process, so it may outlive the service",
    );
}

pub fn log_handover(draining: usize) {
    tracing::debug!(
        name: "pm3.daemon.handed_over",
        { pm3.draining = draining },
        "pm3 daemon left the services it was told to stop for the next daemon to settle",
    );
}

pub fn log_partial_start(refused: &[String], error: &UsecaseError) {
    let apps = refused.join(",");
    tracing::warn!(
        name: "pm3.app.batch_partially_started",
        { pm3.apps = apps, error.type = USECASE_ERROR, exception.message = %error },
        "pm3 daemon started part of the batch and keeps the service files of what it started",
    );
}

pub fn log_failure(action: &str, app: Option<&str>, error: &UsecaseError) {
    fail_span(&Span::current(), USECASE_ERROR);
    tracing::warn!(
        name: "pm3.app.operation_failed",
        {
            pm3.operation.name = action,
            pm3.app.name = app,
            error.type = USECASE_ERROR,
            exception.message = %error,
        },
        "pm3 daemon cannot finish a supervision step",
    );
}

pub fn log_batch_skip(action: &str, app: &str, error: &SpecResolveError) {
    tracing::warn!(
        name: "pm3.app.operation_skipped",
        {
            pm3.operation.name = action,
            pm3.app.name = app,
            error.type = "usecases::SpecResolveError",
            exception.message = %error,
        },
        "pm3 daemon skipped a service while applying a batch request",
    );
}

pub fn log_armed(app: &str, fire_at_ms: u64) {
    tracing::debug!(
        name: "pm3.cron.armed",
        { pm3.app.name = app, pm3.fire_at_ms = fire_at_ms },
        "pm3 daemon armed the next cron fire",
    );
}

pub fn log_unschedulable(app: &str, cron: &str) {
    tracing::warn!(
        name: "pm3.cron.unschedulable",
        { pm3.app.name = app, pm3.cron = cron },
        "pm3 daemon cannot work out a next fire for a schedule",
    );
}

pub fn log_memory_breach(breach: &crate::query::MemoryBreach) {
    let app = breach.name.as_str();
    let rss_kib = breach.rss_kib;
    let limit_kib = breach.limit_kib;
    tracing::warn!(
        name: "pm3.app.memory_exceeded",
        { pm3.app.name = app, pm3.rss_kib = rss_kib, pm3.limit_kib = limit_kib },
        "pm3 restarts a service that grew past its memory limit",
    );
}

pub fn log_liveness_failure(app: &str, threshold: u32) {
    tracing::warn!(
        name: "pm3.app.liveness_failed",
        { pm3.app.name = app, pm3.threshold = threshold },
        "pm3 restarts a service whose liveness probe kept failing",
    );
}

pub fn log_stability_settled(app: &str) {
    tracing::info!(
        name: "pm3.app.stability_settled",
        { pm3.app.name = app },
        "pm3 clears the unstable restart tally of a service that has stayed up",
    );
}
