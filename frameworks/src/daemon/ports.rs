use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use adapters::{
    AdoptedWatch, Alert, Clock, CommandWrapper, CopyTruncateRotator, CronScheduler,
    DesktopNotifier, DumpContents, DumpError, DumpStore, ExitOutcome, FingerprintError,
    Fingerprinter, HostProcessProbe, HostReadyProber, HostSandbox, KillSignaler, LaunchError,
    LaunchSpec, LaunchedProcess, Liveness, LogRotateError, LogRotator, PollCadence, Ports,
    ProcessLauncher, ProcessProbe, ProcessRecord, Readiness, ReadyProbe, ReadyProber,
    ResourceSample, RotatedLog, SandboxCommandWrapper, SandboxError, SandboxPolicy, Scheduler,
    Sha256Fingerprinter, SignalError, Signaler, SpecSource, SystemClock, TokioProcessLauncher,
    WrappedCommand, YamlDumpStore, wait_for_exit,
};

#[cfg(all(target_os = "macos", test))]
use crate::platform::trampoline_program;

#[cfg(all(target_os = "macos", not(test)))]
fn trampoline_program() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}

#[derive(Debug)]
pub struct DaemonPorts {
    launcher: TokioProcessLauncher,
    signaler: KillSignaler,
    wrapper: SandboxCommandWrapper,
    store: YamlDumpStore,
    clock: SystemClock,
    probe: Arc<HostProcessProbe>,
    watch: Arc<AdoptedWatch>,
    fingerprinter: Sha256Fingerprinter,
    scheduler: CronScheduler,
    cadence: PollCadence,
    rotator: CopyTruncateRotator,
    prober: HostReadyProber,
    notifier: DesktopNotifier,
    #[cfg(target_os = "macos")]
    executable: PathBuf,
}

impl DaemonPorts {
    #[must_use]
    pub fn new(dump_file: PathBuf, specs: SpecSource, backend: Option<HostSandbox>) -> Self {
        let stop_signal = specs.config.stop_signal.clone();
        let command_timeout_ms = specs.config.command_timeout_ms;
        let taskkill_path = specs.config.service.taskkill_path.clone();
        let kill_path = specs.config.kill_path.clone();
        let ps_path = specs.config.ps_path.clone();
        let poll_interval_ms = specs.config.daemon_poll_interval_ms;
        let minimal_read_roots = specs.config.sandbox.minimal_read_roots.clone();
        let search_path = specs.config.search_path.clone();
        let notifier = crate::notifier::desktop_notifier(&specs.config);
        let cadence = PollCadence {
            interval_ms: specs.config.daemon_poll_interval_ms,
            max_interval_ms: specs.config.daemon_poll_max_interval_ms,
        };
        Self {
            launcher: TokioProcessLauncher::default(),
            signaler: KillSignaler::with_stop_signal(
                stop_signal,
                command_timeout_ms,
                &kill_path,
                &taskkill_path,
            ),
            wrapper: SandboxCommandWrapper::new(backend, minimal_read_roots),
            store: YamlDumpStore::new(dump_file, specs),
            clock: SystemClock,
            probe: Arc::new(HostProcessProbe::with_timeout(
                &ps_path,
                command_timeout_ms,
                poll_interval_ms,
            )),
            watch: Arc::new(AdoptedWatch::default()),
            fingerprinter: Sha256Fingerprinter,
            scheduler: CronScheduler,
            cadence,
            rotator: CopyTruncateRotator,
            prober: HostReadyProber::new(command_timeout_ms, search_path),
            notifier,
            #[cfg(target_os = "macos")]
            executable: trampoline_program(),
        }
    }

    pub async fn wait(&self, pid: u32, token: Option<String>) -> Option<ExitOutcome> {
        wait_for_exit(
            &self.launcher,
            &self.watch,
            Arc::clone(&self.probe),
            pid,
            token,
            self.cadence,
        )
        .await
    }

    pub async fn notify(&self, alert: &Alert) {
        self.notifier.notify(alert).await;
    }
}

impl Clock for DaemonPorts {
    fn now_ms(&self) -> u64 {
        self.clock.now_ms()
    }
}

impl Scheduler for DaemonPorts {
    fn next_fire_ms(&self, app: &str, cron: &str, after_ms: u64) -> Option<u64> {
        self.scheduler.next_fire_ms(app, cron, after_ms)
    }
}

impl CommandWrapper for DaemonPorts {
    fn wrap(
        &self,
        app: &str,
        policy: &SandboxPolicy,
        program: &str,
        args: &[String],
    ) -> Result<WrappedCommand, SandboxError> {
        self.wrapper.wrap(app, policy, program, args)
    }
}

impl DumpStore for DaemonPorts {
    async fn load(&self) -> Result<DumpContents, DumpError> {
        self.store.load().await
    }

    async fn save(&self, records: &[ProcessRecord], boot: Option<&str>) -> Result<(), DumpError> {
        self.store.save(records, boot).await
    }
}

impl Fingerprinter for DaemonPorts {
    fn digest(&self, text: &str) -> String {
        self.fingerprinter.digest(text)
    }

    async fn file_digest(&self, path: &str) -> Result<String, FingerprintError> {
        self.fingerprinter.file_digest(path).await
    }
}

impl ProcessLauncher for DaemonPorts {
    async fn spawn(&self, spec: &LaunchSpec) -> Result<LaunchedProcess, LaunchError> {
        #[cfg(target_os = "macos")]
        let spec = &crate::disclaim::wrap(&self.executable, spec)?;
        self.launcher.spawn(spec).await
    }

    async fn adopt(&self, pid: u32) {
        self.launcher.adopt(pid).await;
    }

    async fn tracked_pids(&self) -> Vec<u32> {
        self.launcher.tracked_pids().await
    }
}

impl ProcessProbe for DaemonPorts {
    async fn identity(&self, pid: u32) -> Liveness {
        self.probe.identity(pid).await
    }

    async fn identities(&self, pids: &[u32]) -> std::collections::HashMap<u32, Liveness> {
        self.probe.identities(pids).await
    }

    async fn wait_gone(&self, pid: u32, timeout_ms: u64) -> Liveness {
        self.probe.wait_gone(pid, timeout_ms).await
    }

    async fn wait_group_gone(&self, pgid: u32, timeout_ms: u64) -> bool {
        self.probe.wait_group_gone(pgid, timeout_ms).await
    }

    async fn resident_memory(&self, pids: &[u32]) -> BTreeMap<u32, u64> {
        self.probe.resident_memory(pids).await
    }

    async fn resource_usage(&self, pids: &[u32]) -> BTreeMap<u32, ResourceSample> {
        self.probe.resource_usage(pids).await
    }
}

impl Ports for DaemonPorts {}

impl LogRotator for DaemonPorts {
    async fn rotate_logs(
        &self,
        logs_dir: &str,
        max_bytes: u64,
    ) -> Result<Vec<RotatedLog>, LogRotateError> {
        self.rotator.rotate_logs(logs_dir, max_bytes).await
    }
}

impl ReadyProber for DaemonPorts {
    async fn check_ready(&self, probe: &ReadyProbe) -> Readiness {
        self.prober.check_ready(probe).await
    }
}

impl Signaler for DaemonPorts {
    async fn terminate(&self, pid: u32) -> Result<(), SignalError> {
        self.signaler.terminate(pid).await
    }

    async fn force_kill(&self, pid: u32) -> Result<(), SignalError> {
        self.signaler.force_kill(pid).await
    }

    async fn deliver(&self, signal: &str, pid: u32) -> Result<(), SignalError> {
        self.signaler.deliver(signal, pid).await
    }
}

#[cfg(test)]
#[path = "../tests/daemon_ports_tests.rs"]
mod tests;
