use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

use adapters::{
    DaemonHandle, Pm3Paths, SandboxProgramSet, SpecSource, decryptor_env, load_and_parse_config,
    load_global_env, log_startup_banner, portable_path, router, warn_misplaced_global_env,
};
use tokio::sync::mpsc;

use super::{
    actor::Daemon,
    events::DaemonEvent,
    instance_lock::{claim_instance, clear_own_runtime_files},
    ports::DaemonPorts,
    runner::run,
    socket::{BindOutcome, Pm3Listener, bind_uds},
};
use crate::{
    Error, Result,
    layout::{Pm3Places, ensure_layout, host_home, resolve_places, write_pid_file},
    sandbox_probe::detect_host_backend,
    server::serve_listener,
    signal::{ShutdownSignals, SignalRegisterError},
    telemetry::{LogSink, init_telemetry},
};

type ShutdownFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

const TMPDIR_VARIABLE: &str = "TMPDIR";

pub async fn run_daemon(config_path: &str) -> Result<()> {
    run_daemon_with_signals(config_path, ShutdownSignals::register()).await
}

async fn run_daemon_with_signals(
    config_path: &str,
    signals: std::result::Result<ShutdownSignals, SignalRegisterError>,
) -> Result<()> {
    let signals = signals?;
    run_daemon_with_shutdown(config_path, Box::pin(signals.wait())).await
}

pub async fn run_daemon_with_shutdown(config_path: &str, shutdown: ShutdownFuture) -> Result<()> {
    let config = load_and_parse_config(config_path)?;
    init_telemetry(&config.telemetry, LogSink::Stdout);
    #[cfg(unix)]
    require_host_tools(&config.pm3)?;
    #[cfg(unix)]
    crate::fd_limit::lift_open_file_limit();
    let home = host_home();
    let Pm3Places { paths, cfg_dir } = resolve_places(&config.pm3, home.as_deref())?;
    ensure_layout(&paths, &cfg_dir).await?;
    warn_misplaced_global_env(&paths.roots.config, &cfg_dir).await;
    let global_env = load_global_env(&config.pm3, &paths.roots.config, home.as_deref())
        .await
        .map_err(|error| unreadable_global_env(&error))?;
    let Some(_instance) = claim_instance(&paths.instance_lock)? else {
        return Ok(());
    };
    let BindOutcome::Bound(listener) =
        bind_uds(&paths.socket, config.pm3.daemon_poll_interval_ms).await?
    else {
        return Ok(());
    };
    write_pid_file(&paths).await?;
    log_startup_banner(
        &config,
        env!("CARGO_PKG_VERSION"),
        &paths.socket.to_string_lossy(),
    );
    let specs = SpecSource {
        cfg_dir,
        config: config.pm3.clone(),
        home_dir: paths.root.to_string_lossy().into_owned(),
        apps_dir: paths.apps_dir.to_string_lossy().into_owned(),
        state_dir: paths.roots.state.to_string_lossy().into_owned(),
        runtime_dir: paths.roots.runtime.to_string_lossy().into_owned(),
        data_dir: paths.roots.data.to_string_lossy().into_owned(),
        host_home: home,
        logs_dir: paths.logs_dir.to_string_lossy().into_owned(),
        tmp_dir: std::env::var(TMPDIR_VARIABLE).ok(),
        decryptor_env: decryptor_env(&global_env),
        global_env,
    }
    .with_portable_roots();
    let served = serve_supervised(specs, &paths, listener, shutdown).await;
    clear_own_runtime_files(&paths).await;
    served
}

#[cfg(unix)]
fn require_host_tools(pm3: &adapters::Pm3Config) -> Result<()> {
    for (field, program) in [
        ("pm3.kill_path", &pm3.kill_path),
        ("pm3.ps_path", &pm3.ps_path),
    ] {
        if adapters::resolve_executable(program, Some(&pm3.search_path)).is_none() {
            return Err(Error::MissingHostTool {
                field,
                program: program.clone(),
            });
        }
    }
    Ok(())
}

fn unreadable_global_env(error: &adapters::AppsFileError) -> Error {
    Error::GlobalEnvironment {
        reason: error.to_string(),
    }
}

fn own_program() -> String {
    portable_path(
        &std::env::current_exe()
            .unwrap_or_default()
            .to_string_lossy(),
    )
}

async fn serve_supervised(
    specs: SpecSource,
    paths: &Pm3Paths,
    listener: Pm3Listener,
    shutdown: ShutdownFuture,
) -> Result<()> {
    let sandbox_programs = SandboxProgramSet::from_config(&specs.config.sandbox, own_program());
    let backend = detect_host_backend(&sandbox_programs, &specs.config.search_path);
    let ports = Arc::new(DaemonPorts::new(
        paths.dump_file.clone(),
        specs.clone(),
        backend,
    ));
    let channel_depth = specs.config.daemon_channel_depth;
    let (commands, command_queue) = mpsc::channel(channel_depth);
    let (events, event_queue) = mpsc::channel(channel_depth);
    let drain_timeout = Duration::from_secs(specs.config.drain_timeout_secs);
    let body_limit_bytes = specs.config.request_body_limit_bytes;
    let mut daemon = Daemon::new(specs, ports, events.clone());
    daemon.resurrect_saved_apps().await?;

    let supervisor = tokio::spawn(run(daemon, command_queue, event_queue));
    events.send(DaemonEvent::SampleMemory).await.ok();
    events.send(DaemonEvent::SampleLiveness).await.ok();
    events.send(DaemonEvent::RotateLogs).await.ok();
    let served = serve_listener(
        listener,
        router(DaemonHandle::new(commands.clone()), body_limit_bytes),
        shutdown,
        drain_timeout,
    )
    .await;
    events.send(DaemonEvent::Shutdown).await.ok();
    supervisor.await.ok();
    served.map_err(Error::from)
}

#[cfg(test)]
#[path = "../tests/daemon_service_tests.rs"]
mod tests;
