#![allow(
    dead_code,
    unused_imports,
    reason = "each integration test binary consumes a different subset of these helpers"
)]

#[cfg(target_os = "macos")]
pub mod darwin;
pub mod otlp;
mod platform;
#[cfg(unix)]
#[path = "../../../adapters/test_support/stand_in_fixture_tests.rs"]
pub mod stand_in;

use std::{
    io::{Seek as _, Write as _},
    path::{Path, PathBuf},
    process::Output,
    time::Duration,
};

#[cfg(unix)]
pub use self::platform::signal;
pub use self::platform::{
    EXEC_SLEEPER, NAP, SEARCH_PATH, SHELL, SHELL_FLAG, SLEEPER, abs, captured, chatty_command,
    flood_command, process_is_alive, record_then_sleep, report_variable,
};

pub const PM3: &str = env!("CARGO_BIN_EXE_pm3");
pub const SERVICE_LABEL: &str = "pm3-e2e-never-installed";
pub const READY_BUDGET: Duration = Duration::from_secs(15);
pub const PROBE_INTERVAL: Duration = Duration::from_millis(50);
pub const START_TIMEOUT_MS: u64 = 8000;
pub const NOTIFIER: &str = "notifier";

pub struct Home {
    pub dir: tempfile::TempDir,
    pub root: PathBuf,
    pub config: PathBuf,
}

impl Drop for Home {
    fn drop(&mut self) {
        if !self.root.join("pm3.pid").exists() {
            return;
        }
        for args in [
            ["list"].as_slice(),
            ["shutdown", "--with-services"].as_slice(),
        ] {
            captured(
                std::process::Command::new(PM3)
                    .arg("--config")
                    .arg(&self.config)
                    .args(args),
            );
        }
    }
}

const FULL_READ: &str = "full";
pub const MINIMAL_READ: &str = "minimal";

pub fn home_with_read_scope(mode: &str, network: bool, read: &str) -> Home {
    build_home(mode, read, network, START_TIMEOUT_MS)
}

pub fn home() -> Home {
    home_with("danger-full-access", true)
}

pub fn impatient_home() -> Home {
    home_with_timeout("danger-full-access", true, 200)
}

pub fn home_with(mode: &str, network: bool) -> Home {
    home_with_timeout(mode, network, START_TIMEOUT_MS)
}

pub fn home_with_timeout(mode: &str, network: bool, start_timeout_ms: u64) -> Home {
    build_home(mode, FULL_READ, network, start_timeout_ms)
}

#[derive(Copy, Clone)]
pub struct HomeTunables {
    pub memory_poll_interval_ms: u64,
    pub liveness_poll_interval_ms: u64,
    pub liveness_failure_threshold: u32,
    pub log_rotate_max_bytes: u64,
    pub log_rotate_interval_ms: u64,
}

impl Default for HomeTunables {
    fn default() -> Self {
        Self {
            memory_poll_interval_ms: 30000,
            liveness_poll_interval_ms: 30000,
            liveness_failure_threshold: 3,
            log_rotate_max_bytes: 0,
            log_rotate_interval_ms: 60000,
        }
    }
}

pub fn home_with_liveness_poll(liveness_poll_interval_ms: u64) -> Home {
    build_home_full(
        "danger-full-access",
        FULL_READ,
        true,
        START_TIMEOUT_MS,
        HomeTunables {
            liveness_poll_interval_ms,
            liveness_failure_threshold: 1,
            ..HomeTunables::default()
        },
    )
}

pub fn home_with_memory_poll(memory_poll_interval_ms: u64) -> Home {
    build_home_full(
        "danger-full-access",
        FULL_READ,
        true,
        START_TIMEOUT_MS,
        HomeTunables {
            memory_poll_interval_ms,
            ..HomeTunables::default()
        },
    )
}

pub fn home_with_log_rotate(max_bytes: u64, interval_ms: u64) -> Home {
    build_home_full(
        "danger-full-access",
        FULL_READ,
        true,
        START_TIMEOUT_MS,
        HomeTunables {
            log_rotate_max_bytes: max_bytes,
            log_rotate_interval_ms: interval_ms,
            ..HomeTunables::default()
        },
    )
}

fn build_home(mode: &str, read: &str, network: bool, start_timeout_ms: u64) -> Home {
    build_home_full(
        mode,
        read,
        network,
        start_timeout_ms,
        HomeTunables::default(),
    )
}

fn build_home_full(
    mode: &str,
    read: &str,
    network: bool,
    start_timeout_ms: u64,
    tunables: HomeTunables,
) -> Home {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path().join("home");
    std::fs::create_dir_all(root.join("logs")).expect("prepare the pm3 home");
    let config = dir.path().join("config.yaml");
    std::fs::write(
        &config,
        config_yaml(
            &root.to_string_lossy(),
            mode,
            read,
            network,
            start_timeout_ms,
            &tunables,
        ),
    )
    .expect("write the pm3 config");
    Home { dir, root, config }
}

pub fn config_yaml(
    home: &str,
    sandbox_mode: &str,
    sandbox_read: &str,
    network: bool,
    start_timeout_ms: u64,
    tunables: &HomeTunables,
) -> String {
    let memory_poll_interval_ms = tunables.memory_poll_interval_ms;
    let liveness_poll_interval_ms = tunables.liveness_poll_interval_ms;
    let liveness_failure_threshold = tunables.liveness_failure_threshold;
    let log_rotate_max_bytes = tunables.log_rotate_max_bytes;
    let log_rotate_interval_ms = tunables.log_rotate_interval_ms;
    let service = service_yaml();
    let notify = notify_yaml(home);
    format!(
        r#"pm3:
  home: '{home}'
  cfg_dir: '{home}/service'
  search_path: "{SEARCH_PATH}"
  stop_signal: "TERM"
  kill_timeout_ms: 400
  start_timeout_ms: {start_timeout_ms}
  drain_timeout_secs: 2
  request_timeout_ms: 30000
  command_timeout_ms: 5000
  daemon_poll_interval_ms: 40
  daemon_poll_max_interval_ms: 200
  memory_poll_interval_ms: {memory_poll_interval_ms}
  liveness_poll_interval_ms: {liveness_poll_interval_ms}
  liveness_failure_threshold: {liveness_failure_threshold}
  log_follow_interval_ms: 200
  log_tail_lines: 20
  log_read_max_bytes: 4194304
  log_rotate_max_bytes: {log_rotate_max_bytes}
  log_rotate_interval_ms: {log_rotate_interval_ms}
  ready_timeout_ms: 30000
  ready_poll_interval_ms: 200
  daemon_channel_depth: 32
  request_body_limit_bytes: 131072
  restart:
    autorestart: true
    min_uptime_ms: 1000
    max_restarts: 15
    restart_delay_ms: 0
    max_restart_delay_ms: 15000
  sandbox:
    mode: "{sandbox_mode}"
    read: "{sandbox_read}"
    network: {network}
    seatbelt_program: "/usr/bin/sandbox-exec"
    bwrap_program: "bwrap"
    minimal_read_roots:
      - "/bin"
      - "/sbin"
      - "/usr"
      - "/etc"
      - "/lib"
      - "/lib64"
      - "/opt/homebrew"
    forbidden_writable_roots:
      - "/"
      - "/etc"
      - "/usr"
{service}
{notify}

telemetry:
  service_name: "pm3"
  log_level: "trace"
  log_format: "json"
"#
    )
}

fn service_yaml() -> String {
    format!(
        r#"  service:
    label: "{SERVICE_LABEL}"
    restart_delay_secs: 2
    restart_condition: "always"
    max_tasks: 4096
    cpu_quota_percent: 0
    wait_for_network: false
    launchctl_path: "/bin/launchctl"
    systemctl_path: "/usr/bin/systemctl"
    loginctl_path: "/usr/bin/loginctl"
    schtasks_path: "schtasks"
    taskkill_path: "taskkill""#
    )
}

fn notify_yaml(home: &str) -> String {
    format!(
        r"  notify:
    osascript_program: '{home}/{NOTIFIER}'
    notify_send_program: '{home}/{NOTIFIER}'"
    )
}

#[cfg(unix)]
pub fn netcat() -> &'static str {
    ["/usr/bin/nc", "/bin/nc"]
        .into_iter()
        .find(|candidate| Path::new(candidate).exists())
        .expect("the host should provide nc for the network probe")
}

pub fn write_apps(home: &Home, body: &str) -> PathBuf {
    let path = home.dir.path().join("apps.yaml");
    std::fs::write(&path, body).expect("write the apps file");
    path
}

pub fn sleeper_apps(home: &Home, name: &str) -> PathBuf {
    let cwd = home.root.to_string_lossy();
    write_apps(
        home,
        &format!(
            "apps:\n  - name: {name}\n    script: {PM3}\n    cwd: '{cwd}'\n    args:\n      - \"__sleep\"\n      - \"30000\"\n"
        ),
    )
}

pub fn shell_app(home: &Home, name: &str, command: &str) -> String {
    let cwd = home.root.to_string_lossy();
    let invocation = shell_invocation(command);
    format!("  - name: {name}\n    cwd: '{cwd}'\n{invocation}")
}

pub fn shell_invocation(command: &str) -> String {
    let quoted = command.replace('\'', "''");
    format!("    script: '{SHELL}'\n    args:\n      - \"{SHELL_FLAG}\"\n      - '{quoted}'\n")
}

pub fn pm3(home: &Home, args: &[&str]) -> Output {
    captured(
        std::process::Command::new(PM3)
            .arg("--config")
            .arg(&home.config)
            .args(args),
    )
}

pub fn start_ok(home: &Home, apps: &Path) -> Output {
    let started = pm3(home, &["start", apps.to_str().expect("path")]);
    assert!(started.status.success(), "{}", stdout_of(&started));
    started
}

pub fn pm3_with_stdin(home: &Home, args: &[&str], input: &str) -> Output {
    let mut answer = tempfile::tempfile().expect("an answer file");
    answer
        .write_all(input.as_bytes())
        .expect("write the answer");
    answer.rewind().expect("rewind the answer");
    captured(
        std::process::Command::new(PM3)
            .arg("--config")
            .arg(&home.config)
            .args(args)
            .stdin(answer),
    )
}

pub fn stdout_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

pub fn daemon_pid(home: &Home) -> u32 {
    let raw = std::fs::read_to_string(home.root.join("pm3.pid")).expect("the daemon pid file");
    raw.trim().parse().expect("a numeric pid")
}

pub fn wait_for_file(path: &Path) {
    let deadline = std::time::Instant::now() + READY_BUDGET;
    while std::time::Instant::now() < deadline {
        if path.exists() {
            return;
        }
        std::thread::sleep(PROBE_INTERVAL);
    }
    panic!("{} should appear inside the budget", path.display())
}

pub fn wait_until_gone(path: &Path) {
    let deadline = std::time::Instant::now() + READY_BUDGET;
    while std::time::Instant::now() < deadline {
        if !path.exists() {
            return;
        }
        std::thread::sleep(PROBE_INTERVAL);
    }
    panic!("{} should disappear inside the budget", path.display())
}

pub fn wait_for_log(path: &Path, needle: &str) -> String {
    let deadline = std::time::Instant::now() + READY_BUDGET;
    while std::time::Instant::now() < deadline {
        let seen = std::fs::read_to_string(path).unwrap_or_default();
        if seen.contains(needle) {
            return seen;
        }
        std::thread::sleep(PROBE_INTERVAL);
    }
    panic!("{} should mention {needle}", path.display())
}

pub fn wait_for_listing(home: &Home, needle: &str) -> String {
    wait_for_report(home, &["list"], needle)
}

pub fn wait_for_report(home: &Home, args: &[&str], needle: &str) -> String {
    let deadline = std::time::Instant::now() + READY_BUDGET;
    let mut shown = String::new();
    while std::time::Instant::now() < deadline {
        shown = stdout_of(&pm3(home, args));
        if shown.contains(needle) {
            return shown;
        }
        std::thread::sleep(PROBE_INTERVAL);
    }
    panic!("{args:?} should mention {needle} inside the budget, saw:\n{shown}")
}

pub fn shutdown_daemon(home: &Home) {
    let listed = pm3(home, &["list"]);
    assert!(listed.status.success(), "{}", stderr_of(&listed));
    let killed = pm3(home, &["shutdown", "--with-services"]);
    assert!(killed.status.success(), "{}", stderr_of(&killed));
    wait_until_gone(&home.root.join("pm3.sock"));
}

#[cfg(unix)]
pub fn detach_daemon(home: &Home) {
    let socket = home.root.join("pm3.sock");
    signal(daemon_pid(home), "-TERM");
    wait_until_gone(&socket);
}

pub fn described_field(home: &Home, name: &str, label: &str) -> String {
    stdout_of(&pm3(home, &["describe", name]))
        .lines()
        .map(str::trim_start)
        .find(|line| line.starts_with(label))
        .map_or_default(|line| line.trim_start_matches(label).trim().to_string())
}

pub fn described_pid(home: &Home, name: &str) -> u32 {
    let pid = described_field(home, name, "pid");
    pid.parse()
        .unwrap_or_else(|_| panic!("describe should report a numeric pid, got: {pid:?}"))
}

#[cfg(unix)]
const REQUEST_SINK: usize = 1024;

#[cfg(unix)]
pub fn serve_canned(socket: &Path, replies: Vec<&'static [u8]>, vanish: bool) {
    use std::io::{Read as _, Write as _};
    let listener =
        std::os::unix::net::UnixListener::bind(socket).expect("bind the impostor socket");
    let socket = socket.to_path_buf();
    std::thread::spawn(move || {
        let mut served = 0;
        while let Ok((mut stream, _addr)) = listener.accept() {
            let mut sink = vec![0_u8; REQUEST_SINK];
            let read = stream.read(&mut sink).unwrap_or_default();
            sink.truncate(read);
            let reply = replies[served.min(replies.len() - 1)];
            stream.write_all(reply).ok();
            served += 1;
            if vanish && served == replies.len() {
                break;
            }
        }
        if vanish {
            drop(listener);
            std::fs::remove_file(&socket).ok();
        }
    });
}

#[cfg(unix)]
pub fn mode_of(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(path)
        .expect("stat the path")
        .permissions()
        .mode()
        & 0o777
}

pub fn service_dir(home: &Home) -> PathBuf {
    home.root.join("service")
}

pub fn service_file(home: &Home, name: &str) -> PathBuf {
    service_dir(home).join(format!("{name}.yaml"))
}

pub fn app_log(home: &Home, name: &str) -> PathBuf {
    home.root.join("logs").join(format!("{name}-out.log"))
}

pub fn app_error_log(home: &Home, name: &str) -> PathBuf {
    home.root.join("logs").join(format!("{name}-err.log"))
}

pub fn daemon_log(home: &Home) -> PathBuf {
    home.root.join("pm3.log")
}

pub fn workspace_of(home: &Home) -> String {
    let workspace = home.root.join("work");
    std::fs::create_dir_all(&workspace).expect("prepare the workspace");
    workspace.to_string_lossy().into_owned()
}
