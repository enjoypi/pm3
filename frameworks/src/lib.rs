pub mod cli;
mod client;
mod commands;
mod daemon;
#[cfg(target_os = "macos")]
mod disclaim;
#[cfg(unix)]
mod fd_limit;
mod install;
mod layout;
mod logs;
mod notifier;
mod prompt;
mod report;
mod runtime;
mod sandbox_probe;
mod server;
mod service;
mod signal;
mod start_command;
mod telemetry;

use thiserror::Error;

pub use self::runtime::runtime_for;

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Adapter(#[from] adapters::AdapterError),

    #[error(transparent)]
    Path(#[from] adapters::PathError),

    #[error(transparent)]
    Log(#[from] adapters::LogReadError),

    #[error(transparent)]
    LogClear(#[from] adapters::LogClearError),

    #[error(transparent)]
    Server(#[from] server::ServerError),

    #[error(transparent)]
    Socket(#[from] daemon::SocketError),

    #[error(transparent)]
    Client(#[from] client::ClientError),

    #[error(transparent)]
    Service(#[from] adapters::UnitCommandError),

    #[error(transparent)]
    ServiceFile(#[from] adapters::ServiceError),

    #[error(transparent)]
    Install(#[from] adapters::InstallError),

    #[error(transparent)]
    Dump(#[from] adapters::DumpError),

    #[error(
        "the pm3 service did not come under the service manager's supervision within {timeout_ms} ms; the previous install is backed up in '{backup}' — restore the binary, unit and config from there, then run `pm3 startup --force`"
    )]
    InstallTakeover { timeout_ms: u64, backup: String },

    #[error("not every managed service came back after the install:\n{report}")]
    InstallLost { report: String },

    #[error(transparent)]
    Signal(#[from] adapters::SignalError),

    #[error(transparent)]
    SignalRegister(#[from] signal::SignalRegisterError),

    #[error(transparent)]
    Cron(#[from] adapters::CronError),

    #[error(transparent)]
    Spec(#[from] adapters::SpecError),

    #[error(
        "cannot take over the apps the previous daemon left running: {reason}; the daemon refuses to start rather than evict them"
    )]
    Takeover { reason: String },

    #[error(
        "cannot read the shared environment every app inherits: {reason}; the daemon refuses to start rather than run every service without it"
    )]
    GlobalEnvironment { reason: String },

    #[error("cannot lock the pm3 daemon instance '{path}': {reason}")]
    InstanceLock { path: String, reason: String },

    #[error("cannot find {field} '{program}' on this host; the daemon refuses to start without it")]
    MissingHostTool {
        field: &'static str,
        program: String,
    },

    #[error("cannot determine the pm3 binary path: {reason}")]
    ServiceProgram { reason: String },

    #[error("cannot resolve the config path '{path}': {reason}")]
    ServiceConfig { path: String, reason: String },

    #[error("cannot locate the service directory: no HOME in the environment")]
    ServiceHome,

    #[error("cannot start: {reason}")]
    InlineUsage { reason: String },

    #[error("cannot prepare the pm3 home '{path}': {reason}")]
    Layout { path: String, reason: String },

    #[error("cannot resolve the apps file '{path}': {reason}")]
    AppsFile { path: String, reason: String },

    #[error("cannot spawn the pm3 daemon: {reason}")]
    DaemonSpawn { reason: String },

    #[error("cannot reach the pm3 daemon on '{path}' within {timeout_ms} ms")]
    DaemonUnready { path: String, timeout_ms: u64 },

    #[error("cannot complete the request: the pm3 daemon answered status {status}: {body}")]
    Refused { status: u16, body: String },

    #[error("cannot start {refused}:\n{report}")]
    PartialStart { refused: String, report: String },

    #[error("cannot record what pm3 just started:\n{report}")]
    UnsavedStart { report: String },

    #[error("cannot read the pm3 daemon pid from '{path}'")]
    DaemonPidUnknown { path: String },

    #[error(transparent)]
    Undecodable(#[from] adapters::ReplyDecodeError),

    #[cfg(target_os = "macos")]
    #[error("cannot launch '{}' with its macOS spawn attributes: {source}", program.display())]
    Disclaim {
        program: std::ffi::OsString,
        source: std::io::Error,
    },

    #[cfg(windows)]
    #[error(transparent)]
    Sandbox(#[from] adapters::MxcLaunchError),

    #[error(
        "cannot confirm the pm3 daemon (pid {pid}) stopped: '{path}' is still there after {timeout_ms} ms"
    )]
    DaemonLingering {
        pid: u32,
        path: String,
        timeout_ms: u64,
    },
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
#[path = "../test_support/daemon_fixture_tests.rs"]
pub(crate) mod daemon_fixture;
#[cfg(test)]
#[path = "../test_support/otlp_collector_fixture_tests.rs"]
pub(crate) mod otlp_collector;
#[cfg(all(test, unix))]
#[path = "../test_support/otlp_tls_fixture_tests.rs"]
pub(crate) mod otlp_tls;
#[cfg(test)]
#[path = "../test_support/platform_fixture_tests.rs"]
pub(crate) mod platform;
#[cfg(all(test, unix))]
#[path = "../../adapters/test_support/stand_in_fixture_tests.rs"]
pub(crate) mod stand_in;
#[cfg(test)]
#[path = "../test_support/config_fixture_tests.rs"]
pub(crate) mod test_support;
#[cfg(test)]
#[path = "tests/lib_tests.rs"]
mod tests;

#[cfg(test)]
#[ctor::ctor(unsafe)]
fn trace_every_callsite() {
    test_trace::install();
}
