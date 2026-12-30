use std::{
    ops::ControlFlow,
    path::Path,
    process::{Output, Stdio},
    time::{Duration, Instant},
};

use tokio::{process::Command, time::timeout};
use tracing::{
    Instrument as _, Span,
    field::{self, Empty},
};
use usecases::{Liveness, ProcessProbe, fail_span};

pub const TIMED_OUT: &str = "timeout";
pub const IO_ERROR: &str = "std::io::Error";
const KILLED: &str = "signal";

#[derive(Debug)]
pub enum CommandOutcome {
    Stalled,
    SpawnFailed(std::io::Error),
    Finished(Output),
}

impl CommandOutcome {
    #[must_use]
    pub fn error_type(&self) -> Option<String> {
        match self {
            Self::Stalled => Some(TIMED_OUT.to_string()),
            Self::SpawnFailed(_) => Some(IO_ERROR.to_string()),
            Self::Finished(output) if output.status.success() => None,
            Self::Finished(_) => Some(
                self.exit_code()
                    .map_or_else(|| KILLED.to_string(), |code| code.to_string()),
            ),
        }
    }

    fn exit_code(&self) -> Option<i32> {
        match self {
            Self::Finished(output) => output.status.code(),
            Self::Stalled | Self::SpawnFailed(_) => None,
        }
    }
}

#[derive(Debug)]
pub struct Timed {
    pub outcome: CommandOutcome,
    pub duration_ms: u64,
    pub pid: Option<u32>,
}

#[must_use]
pub fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

pub async fn capture_timed(mut command: Command, timeout_ms: u64) -> Timed {
    let started = Instant::now();
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    own_group(&mut command);
    let mut leader = None;
    let outcome = match command.spawn() {
        Err(error) => CommandOutcome::SpawnFailed(error),
        Ok(child) => {
            leader = child.id();
            match timeout(Duration::from_millis(timeout_ms), child.wait_with_output()).await {
                Err(_elapsed) => {
                    kill_group(leader);
                    CommandOutcome::Stalled
                }
                Ok(waited) => {
                    waited.map_or_else(CommandOutcome::SpawnFailed, CommandOutcome::Finished)
                }
            }
        }
    };
    Timed {
        outcome,
        duration_ms: elapsed_ms(started),
        pid: leader,
    }
}

pub async fn capture_traced(command: Command, timeout_ms: u64) -> Timed {
    if Span::current().is_none() {
        return capture_timed(command, timeout_ms).await;
    }
    let span = client_span(command.as_std().get_program().as_ref());
    let timed = capture_timed(command, timeout_ms)
        .instrument(span.clone())
        .await;
    span.record("process.pid", timed.pid.map(i64::from));
    span.record(
        "process.exit.code",
        timed.outcome.exit_code().map(i64::from),
    );
    if let Some(error_type) = timed.outcome.error_type() {
        fail_span(&span, &error_type);
    }
    timed
}

fn client_span(program: &Path) -> Span {
    let name = program.file_name().unwrap_or_default().to_string_lossy();
    tracing::info_span!(
        "pm3.command_line",
        otel.name = %name,
        otel.kind = "client",
        process.executable.name = %name,
        process.executable.path = program.is_absolute().then(|| field::display(program.display())),
        process.pid = Empty,
        process.exit.code = Empty,
        otel.status_code = Empty,
        error.type = Empty,
    )
}

#[cfg(unix)]
fn own_group(command: &mut Command) {
    command.process_group(0);
}

#[cfg(not(unix))]
const fn own_group(_command: &mut Command) {}

#[cfg(unix)]
fn kill_group(leader: Option<u32>) {
    let _ = leader
        .and_then(|pid| rustix::process::Pid::from_raw(pid.cast_signed()))
        .map(|pgid| rustix::process::kill_process_group(pgid, rustix::process::Signal::KILL));
}

#[cfg(not(unix))]
const fn kill_group(_leader: Option<u32>) {}

#[must_use]
pub fn next_pause(elapsed: Duration, budget: Duration, step: Duration) -> Option<Duration> {
    let remaining = budget.saturating_sub(elapsed);
    if remaining.is_zero() {
        return None;
    }
    Some(remaining.min(step))
}

pub async fn poll_until<T, F>(timeout_ms: u64, step: Duration, mut check: impl FnMut() -> F) -> T
where
    F: Future<Output = ControlFlow<T, T>>,
{
    let started = tokio::time::Instant::now();
    let budget = Duration::from_millis(timeout_ms);
    loop {
        let last = match check().await {
            ControlFlow::Break(settled) => return settled,
            ControlFlow::Continue(last) => last,
        };
        let Some(pause) = next_pause(started.elapsed(), budget, step) else {
            return last;
        };
        tokio::time::sleep(pause).await;
    }
}

pub async fn identity_of(probe: &impl ProcessProbe, pid: u32) -> Liveness {
    probe
        .identities(&[pid])
        .await
        .remove(&pid)
        .unwrap_or(Liveness::Unreadable)
}

pub async fn wait_gone_with(
    probe: &impl ProcessProbe,
    pid: u32,
    timeout_ms: u64,
    step: Duration,
) -> Liveness {
    poll_until(timeout_ms, step, || async move {
        let liveness = probe.identity(pid).await;
        if matches!(liveness, Liveness::Gone) {
            return ControlFlow::Break(liveness);
        }
        ControlFlow::Continue(liveness)
    })
    .await
}

#[cfg(test)]
#[path = "../tests/process_timed_tests.rs"]
mod tests;
