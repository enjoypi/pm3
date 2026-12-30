use std::{
    collections::{HashMap, HashSet},
    process::Stdio,
    time::Instant,
};

use tokio::{
    fs::File,
    process::{Child, Command},
    sync::Mutex,
};
use usecases::{ExitOutcome, LaunchError, LaunchSpec, LaunchedProcess, ProcessLauncher};

use super::timed::elapsed_ms;
use crate::exit_status::exit_outcome_of;

#[derive(Debug, Default)]
pub struct TokioProcessLauncher {
    tracked: Mutex<Tracked>,
}

#[derive(Debug, Default)]
struct Tracked {
    children: HashMap<u32, Child>,
    live: HashSet<u32>,
}

impl TokioProcessLauncher {
    pub async fn is_child(&self, pid: u32) -> bool {
        self.tracked.lock().await.children.contains_key(&pid)
    }

    pub async fn release(&self, pid: u32) {
        self.tracked.lock().await.live.remove(&pid);
    }

    pub async fn wait(&self, pid: u32) -> Option<ExitOutcome> {
        let owned = { self.tracked.lock().await.children.remove(&pid) };
        let mut child = owned?;
        let outcome = child
            .wait()
            .await
            .map_or(ExitOutcome::Unobserved, exit_outcome_of);
        {
            self.tracked.lock().await.live.remove(&pid);
        }
        tracing::debug!(
            name: "pm3.process.exited",
            {
                process.pid = pid,
                pm3.exit = outcome.as_str(),
                process.exit.code = outcome.code(),
            },
            "child process exited",
        );
        Some(outcome)
    }
}

impl ProcessLauncher for TokioProcessLauncher {
    async fn tracked_pids(&self) -> Vec<u32> {
        self.tracked.lock().await.live.iter().copied().collect()
    }

    async fn spawn(&self, spec: &LaunchSpec) -> Result<LaunchedProcess, LaunchError> {
        let stdout = open_for_append(&spec.name, &spec.stdout_path).await?;
        let stderr = open_for_append(&spec.name, &spec.stderr_path).await?;
        let started = Instant::now();
        let child = build_command(spec, stdout, stderr)
            .await
            .spawn()
            .map_err(|failure| {
                let duration_ms = elapsed_ms(started);
                let reason = failure.to_string();
                tracing::warn!(
                    name: "pm3.process.spawn_failed",
                    {
                        pm3.app.name = spec.name,
                        process.executable.path = spec.program,
                        pm3.duration_ms = duration_ms,
                        error.type = "std::io::Error",
                        exception.message = reason,
                    },
                    "cannot spawn child process",
                );
                LaunchError::Spawn {
                    app: spec.name.clone(),
                    reason,
                }
            })?;
        let pid = child
            .id()
            .expect("internal error: a freshly spawned child always reports a pid");
        {
            let mut tracked = self.tracked.lock().await;
            tracked.live.insert(pid);
            tracked.children.insert(pid, child);
        }
        let duration_ms = elapsed_ms(started);
        tracing::debug!(
            name: "pm3.process.spawned",
            {
                pm3.app.name = spec.name,
                process.pid = pid,
                process.executable.path = spec.program,
                pm3.duration_ms = duration_ms,
            },
            "child process launched",
        );
        Ok(LaunchedProcess { pid })
    }

    async fn adopt(&self, pid: u32) {
        self.tracked.lock().await.live.insert(pid);
        tracing::debug!(
            name: "pm3.process.adopted",
            { process.pid = pid },
            "took over an inherited process",
        );
    }
}

async fn build_command(spec: &LaunchSpec, stdout: File, stderr: File) -> Command {
    let mut command = clean_command(spec.program.as_ref());
    command
        .args(&spec.args)
        .current_dir(&spec.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout.into_std().await))
        .stderr(Stdio::from(stderr.into_std().await));
    #[cfg(unix)]
    command.process_group(0);
    for (key, value) in &spec.env {
        command.env(key, value);
    }
    command
}

#[cfg(windows)]
const WINDOWS_SYSTEM_VARIABLES: [&str; 4] = ["SystemRoot", "windir", "SystemDrive", "LOCALAPPDATA"];

pub fn clean_command(program: &std::ffi::OsStr) -> Command {
    let mut command = Command::new(program);
    command.env_clear();
    #[cfg(windows)]
    command.envs(windows_system_env());
    command
}

#[cfg(windows)]
#[must_use]
pub fn windows_system_env() -> Vec<(&'static str, std::ffi::OsString)> {
    WINDOWS_SYSTEM_VARIABLES
        .iter()
        .filter_map(|name| Some((*name, std::env::var_os(name)?)))
        .collect()
}

async fn open_for_append(app: &str, path: &str) -> Result<File, LaunchError> {
    crate::private_file::append_private(std::path::Path::new(path))
        .await
        .map_err(|e| LaunchError::LogFile {
            app: app.to_string(),
            path: path.to_string(),
            reason: e.to_string(),
        })
}

#[cfg(test)]
#[path = "../test_helpers/process_tokio_launcher_fixture_tests.rs"]
mod test_helpers;
#[cfg(test)]
#[path = "../tests/process_tokio_launcher_tests.rs"]
mod tests;
