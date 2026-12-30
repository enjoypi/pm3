use std::{io, path::PathBuf, time::Duration};

use adapters::{
    APPS_PATH, AppConfig, DAEMON_NOT_RUNNING, InlineStart, KillSignaler, Pm3Paths, Reconciled,
    ReplyDto, SERVICES_STOP_ALL_PATH, SIGNAL_ACTION, STOP_SIGNAL_TERM, ServiceContext, ServiceUndo,
    Signaler as _, StartSettlement, app_action_path, app_path, decode_reply, encode_signal_request,
    encode_start_request, forget, load_and_parse_config, prepare_inline, render_daemon_gone,
    render_daemon_stopped, settle_start, split_apps_file,
};

use crate::{
    Error, Result,
    client::{ClientError, OK_STATUS, UdsClient},
    daemon::{DaemonLaunch, ensure_daemon_running},
    layout::{Pm3Places, canonicalize, ensure_layout, host_home, read_pid_file, resolve_places},
    telemetry::init_cli_telemetry,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartReport {
    pub response: String,
    pub changed: Vec<String>,
    pub already_running: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub config: AppConfig,
    pub config_path: String,
    pub paths: Pm3Paths,
    pub cfg_dir: PathBuf,
}

impl Session {
    #[must_use]
    pub fn service_context<'s>(&'s self, home: Option<&'s str>) -> ServiceContext<'s> {
        ServiceContext {
            cfg_dir: &self.cfg_dir,
            search_path: &self.config.pm3.search_path,
            home,
        }
    }
}

pub async fn prepared_session(config_path: &str) -> Result<Session> {
    let session = open_session(config_path)?;
    ensure_layout(&session.paths, &session.cfg_dir).await?;
    Ok(session)
}

pub fn open_session(config_path: &str) -> Result<Session> {
    let config = load_and_parse_config(config_path)?;
    init_cli_telemetry(&config.telemetry);
    let home = host_home();
    let Pm3Places { paths, cfg_dir } = resolve_places(&config.pm3, home.as_deref())?;
    Ok(Session {
        config,
        config_path: config_path.to_string(),
        paths,
        cfg_dir,
    })
}

pub async fn start_apps(config_path: &str, apps_file: &str, force: bool) -> Result<StartReport> {
    let session = prepared_session(config_path).await?;
    let resolved = canonical_apps_file(apps_file)?;
    let home = host_home();
    let split =
        split_apps_file(&session.service_context(home.as_deref()), &resolved, force).await?;
    let asked = ask(
        &session,
        "POST",
        APPS_PATH,
        Some(&encode_start_request(&split.names)),
    )
    .await;
    finish_start(asked, split.changed, &split.undo).await
}

pub async fn start_inline(
    config_path: &str,
    request: &InlineStart<'_>,
    force: bool,
) -> Result<StartReport> {
    let session = prepared_session(config_path).await?;
    let home = host_home();
    let prepared =
        prepare_inline(&session.service_context(home.as_deref()), request, force).await?;
    let body = encode_start_request(std::slice::from_ref(&request.name.to_string()));
    let changed = if prepared.reconciled == Reconciled::Stale {
        vec![request.name.to_string()]
    } else {
        Vec::new()
    };
    let asked = ask(&session, "POST", APPS_PATH, Some(&body)).await;
    finish_start(asked, changed, &prepared.undo).await
}

async fn finish_start(
    asked: Result<ReplyDto>,
    changed: Vec<String>,
    undo: &ServiceUndo,
) -> Result<StartReport> {
    let reply = match asked {
        Ok(reply) => reply,
        Err(error) => {
            if request_never_landed(&error) {
                undo.run().await;
            } else {
                log_undecided_start(&error);
            }
            return Err(error);
        }
    };
    let ReplyDto {
        report,
        service: _,
        already_running,
        refused,
        unsaved,
        deleted: _,
        views: _,
    } = reply;
    match settle_start(refused, unsaved.as_deref()) {
        StartSettlement::Partial { refused } => {
            undo.run_for(&refused).await;
            Err(Error::PartialStart {
                refused: refused.join(", "),
                report,
            })
        }
        StartSettlement::Unsaved => Err(Error::UnsavedStart { report }),
        StartSettlement::Committed => Ok(StartReport {
            response: report,
            changed,
            already_running,
        }),
    }
}

const fn request_never_landed(error: &Error) -> bool {
    matches!(
        error,
        Error::Client(ClientError::Connect { .. })
            | Error::ServiceProgram { .. }
            | Error::DaemonSpawn { .. }
            | Error::DaemonUnready { .. }
            | Error::Refused { .. }
    )
}

fn log_undecided_start(error: &Error) {
    tracing::warn!(
        name: "pm3.client.start_undecided",
        { error.type = "frameworks::Error", exception.message = %error },
        "pm3 cannot tell whether the daemon started these services, so it keeps their service files",
    );
}

pub async fn list_apps(config_path: &str, json: bool, full: bool) -> Result<String> {
    let session = prepared_session(config_path).await?;
    let reply = ask(&session, "GET", APPS_PATH, None).await?;
    if json {
        return Ok(adapters::render_json_list(&reply.views));
    }
    let listing = if full {
        adapters::Listing::Full
    } else {
        adapters::Listing::Compact
    };
    Ok(adapters::render_table(&reply.views, listing))
}

pub async fn describe_app(config_path: &str, selector: &str, json: bool) -> Result<String> {
    let path = app_path(selector)?;
    let session = prepared_session(config_path).await?;
    let reply = ask(&session, "GET", &path, None).await?;
    if json {
        return Ok(adapters::render_json_one(reply.views.first()));
    }
    let described: Vec<String> = reply.views.iter().map(adapters::render_describe).collect();
    Ok(described.join("\n"))
}

pub async fn act_on_app(config_path: &str, selector: &str, action: &str) -> Result<String> {
    let path = app_action_path(selector, action)?;
    let session = prepared_session(config_path).await?;
    ask_report(&session, "POST", &path, None).await
}

pub async fn signal_app(config_path: &str, selector: &str, signal: &str) -> Result<String> {
    let path = app_action_path(selector, SIGNAL_ACTION)?;
    let session = prepared_session(config_path).await?;
    let body = encode_signal_request(signal);
    ask_report(&session, "POST", &path, Some(&body)).await
}

pub async fn delete_app(config_path: &str, selector: &str) -> Result<String> {
    let path = app_path(selector)?;
    let session = prepared_session(config_path).await?;
    let deleted = ask(&session, "DELETE", &path, None).await?;
    match deleted.service.as_deref() {
        Some(name) => forget(&session.cfg_dir, name).await,
        None => {
            for name in &deleted.deleted {
                forget(&session.cfg_dir, name).await;
            }
        }
    }
    Ok(deleted.report)
}

pub async fn shutdown_daemon(config_path: &str, with_services: bool) -> Result<String> {
    let session = prepared_session(config_path).await?;
    let pm3 = &session.config.pm3;
    let client = UdsClient::new(session.paths.socket.clone(), pm3.request_timeout_ms);
    if !client.daemon_is_healthy().await {
        return Ok(DAEMON_NOT_RUNNING.to_string());
    }
    let stopped = if with_services {
        Some(ask_report(&session, "POST", SERVICES_STOP_ALL_PATH, None).await?)
    } else {
        None
    };
    let Some(pid) = read_pid_file(&session.paths).await else {
        return report_gone_daemon(&client, &session.paths, stopped.as_deref()).await;
    };
    KillSignaler::with_stop_signal(
        STOP_SIGNAL_TERM.to_string(),
        pm3.command_timeout_ms,
        &pm3.kill_path,
        &pm3.service.taskkill_path,
    )
    .terminate(pid)
    .await?;
    let budget_ms = pm3.start_timeout_ms;
    if !daemon_released(
        &client,
        &session.paths,
        budget_ms,
        pm3.daemon_poll_interval_ms,
    )
    .await
    {
        return Err(Error::DaemonLingering {
            pid,
            path: session.paths.socket.to_string_lossy().into_owned(),
            timeout_ms: budget_ms,
        });
    }
    Ok(render_daemon_stopped(stopped.as_deref(), pid))
}

#[cfg(unix)]
async fn daemon_released(
    _client: &UdsClient,
    paths: &Pm3Paths,
    budget_ms: u64,
    poll_interval_ms: u64,
) -> bool {
    adapters::wait_until_released(&paths.socket, budget_ms, poll_interval_ms).await
}

#[cfg(windows)]
async fn daemon_released(
    client: &UdsClient,
    paths: &Pm3Paths,
    budget_ms: u64,
    poll_interval_ms: u64,
) -> bool {
    let step_ms = poll_interval_ms.max(1);
    let mut waited_ms = 0;
    while client.daemon_is_healthy().await {
        if waited_ms >= budget_ms {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(step_ms)).await;
        waited_ms = waited_ms.saturating_add(step_ms);
    }
    if let Ok(Some(_instance)) = crate::daemon::instance_lock::claim_instance(&paths.instance_lock)
    {
        crate::layout::clear_runtime_files(paths).await;
    }
    true
}

async fn report_gone_daemon(
    client: &UdsClient,
    paths: &Pm3Paths,
    stopped: Option<&str>,
) -> Result<String> {
    if client.daemon_is_healthy().await {
        return Err(Error::DaemonPidUnknown {
            path: paths.pid_file.to_string_lossy().into_owned(),
        });
    }
    Ok(render_daemon_gone(stopped))
}

pub fn check_config(config_path: &str) -> Result<String> {
    Ok(adapters::check_config(config_path)?)
}

pub fn show_config(config_path: &str) -> Result<String> {
    Ok(adapters::show_config(config_path)?)
}

pub async fn sleep_for(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

pub fn canonical_apps_file(apps_file: &str) -> Result<String> {
    let resolved = canonicalize(apps_file, |reason| Error::AppsFile {
        path: apps_file.to_string(),
        reason,
    })?;
    Ok(adapters::portable_real_path(&resolved))
}

async fn ask_report(
    session: &Session,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Result<String> {
    ask(session, method, path, body)
        .await
        .map(|reply| reply.report)
}

async fn ask(session: &Session, method: &str, path: &str, body: Option<&str>) -> Result<ReplyDto> {
    ask_with(session, method, path, body, &std::env::current_exe()).await
}

async fn ask_with(
    session: &Session,
    method: &str,
    path: &str,
    body: Option<&str>,
    program: &io::Result<PathBuf>,
) -> Result<ReplyDto> {
    let program = program
        .as_ref()
        .map_err(|e| Error::ServiceProgram {
            reason: e.to_string(),
        })?
        .clone();
    let launch = DaemonLaunch::from_config(
        &session.paths,
        &session.config_path,
        program,
        &session.config.pm3,
    );
    ensure_daemon_running(&launch).await?;
    let reply = UdsClient::new(
        session.paths.socket.clone(),
        session.config.pm3.request_timeout_ms,
    )
    .request(method, path, body)
    .await?;
    if reply.status != OK_STATUS {
        return Err(Error::Refused {
            status: reply.status,
            body: reply.body,
        });
    }
    decode_reply(&reply.body).map_err(Error::Undecodable)
}

#[cfg(test)]
#[path = "tests/commands_tests.rs"]
mod tests;
