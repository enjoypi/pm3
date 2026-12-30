use std::{
    backtrace::{Backtrace, BacktraceStatus},
    process::ExitCode,
};

use crate::{Error, Result};

const PANIC: &str = "panic";
const DAEMON_ERROR: &str = "frameworks::Error";

#[must_use = "the exit code must be returned from main"]
pub fn report(outcome: Result<()>, is_logged: bool) -> ExitCode {
    let Err(error) = outcome else {
        return ExitCode::SUCCESS;
    };
    if !is_logged {
        emit_error(&error);
    }
    ExitCode::FAILURE
}

#[expect(clippy::print_stderr, reason = "CLI error output")]
fn emit_error(error: &Error) {
    eprintln!("{error}");
}

pub fn log_daemon_failure(error: &Error) {
    tracing::error!(
        name: "pm3.daemon.exception",
        { exception.type = DAEMON_ERROR, exception.message = %error },
        "pm3 daemon gave up and exits",
    );
}

pub fn log_panics() {
    std::panic::set_hook(Box::new(|panic| {
        let stacktrace = stacktrace_of(&Backtrace::capture());
        log_panic(&panic.to_string(), stacktrace.as_deref());
    }));
}

fn log_panic(message: &str, stacktrace: Option<&str>) {
    tracing::error!(
        name: "exception",
        {
            exception.type = PANIC,
            exception.message = message,
            exception.stacktrace = stacktrace,
        },
        "pm3 daemon hit an internal error",
    );
}

fn stacktrace_of(backtrace: &Backtrace) -> Option<String> {
    (backtrace.status() == BacktraceStatus::Captured).then(|| backtrace.to_string())
}

#[cfg(test)]
#[path = "tests/report_tests.rs"]
mod tests;
