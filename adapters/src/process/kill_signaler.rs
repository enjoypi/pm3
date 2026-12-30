use tokio::process::Command;
use usecases::{SignalError, Signaler};

use super::timed::{CommandOutcome, capture_traced};
use crate::exit_status::{describe_refusal, exit_code_of};

const FORCE_SIGNAL: &str = "KILL";
#[cfg(unix)]
const ARGUMENT_TERMINATOR: &str = "--";
const LOWEST_SIGNALABLE_PID: u32 = 2;
const UNSAFE_PID_REASON: &str = "pid is outside the safe range";

#[derive(Clone, Debug)]
pub struct KillSignaler {
    program: String,
    stop_signal: String,
    timeout_ms: u64,
}

impl KillSignaler {
    #[must_use]
    pub const fn new(program: String, stop_signal: String, timeout_ms: u64) -> Self {
        Self {
            program,
            stop_signal,
            timeout_ms,
        }
    }

    #[must_use]
    pub fn with_stop_signal(
        stop_signal: String,
        timeout_ms: u64,
        kill_path: &str,
        taskkill_path: &str,
    ) -> Self {
        Self::new(
            kill_program(kill_path, taskkill_path),
            stop_signal,
            timeout_ms,
        )
    }

    async fn signal(&self, signal: &str, target: &str, pid: u32) -> Result<(), SignalError> {
        let arguments = signal_arguments(signal, target, pid);
        let mut command = Command::new(&self.program);
        command.args(&arguments);
        let timed = capture_traced(command, self.timeout_ms).await;
        let duration_ms = timed.duration_ms;
        let output = match timed.outcome {
            CommandOutcome::Stalled => {
                let refusal = self.stalled(pid);
                log_undelivered_signal(pid, signal, target, duration_ms, &refusal);
                return Err(refusal);
            }
            CommandOutcome::SpawnFailed(error) => {
                let refusal = SignalError::Delivery {
                    pid,
                    reason: error.to_string(),
                };
                log_undelivered_signal(pid, signal, target, duration_ms, &refusal);
                return Err(refusal);
            }
            CommandOutcome::Finished(output) => output,
        };
        let code = exit_code_of(output.status);
        tracing::debug!(
            name: "pm3.process.signalled",
            {
                process.pid = pid,
                pm3.signal = signal,
                pm3.signal_target = target,
                pm3.command.exit_code = code,
                pm3.duration_ms = duration_ms,
            },
            "delivered a signal to a managed process",
        );
        if output.status.success() {
            return Ok(());
        }
        Err(SignalError::Delivery {
            pid,
            reason: describe_refusal(&String::from_utf8_lossy(&output.stderr), code),
        })
    }

    #[cfg(windows)]
    fn ends_the_tree(&self, signal: &str, pid: u32) -> Result<(), SignalError> {
        if signal == FORCE_SIGNAL || signal == self.stop_signal {
            return Ok(());
        }
        Err(SignalError::Delivery {
            pid,
            reason: format!(
                "windows has no SIG{signal}: only {} and {FORCE_SIGNAL} end the process tree",
                self.stop_signal
            ),
        })
    }

    fn stalled(&self, pid: u32) -> SignalError {
        SignalError::Delivery {
            pid,
            reason: format!(
                "{} did not answer within {}ms",
                self.program, self.timeout_ms
            ),
        }
    }
}

impl Signaler for KillSignaler {
    async fn terminate(&self, pid: u32) -> Result<(), SignalError> {
        let signal = self.stop_signal.clone();
        self.deliver(&signal, pid).await
    }

    async fn force_kill(&self, pid: u32) -> Result<(), SignalError> {
        self.deliver(FORCE_SIGNAL, pid).await
    }

    async fn deliver(&self, signal: &str, pid: u32) -> Result<(), SignalError> {
        if !is_signalable(pid) {
            return Err(SignalError::Delivery {
                pid,
                reason: UNSAFE_PID_REASON.to_string(),
            });
        }
        #[cfg(unix)]
        if self.signal(signal, &group_target(pid), pid).await.is_ok() {
            return Ok(());
        }
        #[cfg(windows)]
        self.ends_the_tree(signal, pid)?;
        self.signal(signal, &pid.to_string(), pid).await
    }
}

#[cfg(unix)]
fn signal_arguments(signal: &str, target: &str, _pid: u32) -> Vec<String> {
    vec![
        format!("-{signal}"),
        ARGUMENT_TERMINATOR.to_string(),
        target.to_string(),
    ]
}

#[cfg(windows)]
fn signal_arguments(_signal: &str, _target: &str, pid: u32) -> Vec<String> {
    vec![
        "/PID".to_string(),
        pid.to_string(),
        "/T".to_string(),
        "/F".to_string(),
    ]
}

#[cfg(unix)]
fn kill_program(kill_path: &str, _taskkill_path: &str) -> String {
    kill_path.to_string()
}

#[cfg(windows)]
fn kill_program(_kill_path: &str, taskkill_path: &str) -> String {
    taskkill_path.to_string()
}

fn log_undelivered_signal(
    pid: u32,
    signal: &str,
    target: &str,
    duration_ms: u64,
    refusal: &SignalError,
) {
    tracing::warn!(
        name: "pm3.process.signal_failed",
        {
            process.pid = pid,
            pm3.signal = signal,
            pm3.signal_target = target,
            pm3.duration_ms = duration_ms,
            error.type = "usecases::SignalError",
            exception.message = %refusal,
        },
        "pm3 never delivered a signal, so the process may outlive its service",
    );
}

fn is_signalable(pid: u32) -> bool {
    if pid < LOWEST_SIGNALABLE_PID {
        return false;
    }
    i32::try_from(pid).is_ok()
}

#[cfg(unix)]
fn group_target(pid: u32) -> String {
    format!("-{pid}")
}

#[cfg(test)]
#[path = "../tests/process_kill_signaler_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "../tests/process_kill_signaler_windows_tests.rs"]
mod windows_tests;
