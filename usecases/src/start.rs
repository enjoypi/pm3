use std::collections::HashSet;

use entities::{AppSpec, DependencyNode, EnvValue, ProcessIdentity, topo_sort, validate_spec};

use crate::{
    FingerprintError, Ports, Result, UsecaseError, fingerprint::render_identity,
    log_paths::log_paths, persist::save_table, ports::LaunchSpec, record::ProcessRecord,
    selector::AppSelector, table::ProcessTable,
};

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum StartMode {
    Register,
    Fire,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum StartKind {
    Spawned,
    AlreadyRunning,
    Adopted,
    Scheduled,
    Deferred,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartOutcome {
    pub pm_id: u32,
    pub name: String,
    pub pid: Option<u32>,
    pub kind: StartKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeferredStart {
    pub name: String,
    pub waiting_on: Vec<String>,
    pub mode: StartMode,
}

#[derive(Debug, Default)]
pub struct StartReport {
    pub outcomes: Vec<StartOutcome>,
    pub failure: Option<UsecaseError>,
    pub unsaved: Option<UsecaseError>,
    pub pending: Vec<DeferredStart>,
}

impl StartReport {
    const fn refused(error: UsecaseError) -> Self {
        Self {
            outcomes: Vec::new(),
            failure: Some(error),
            unsaved: None,
            pending: Vec::new(),
        }
    }
}

impl StartKind {
    #[must_use]
    pub const fn needs_watching(self) -> bool {
        matches!(self, Self::Spawned | Self::Adopted)
    }
}

pub async fn start_apps(
    table: &mut ProcessTable,
    specs: &[AppSpec],
    logs_dir: &str,
    blocked: &[String],
    ports: &impl Ports,
) -> StartReport {
    let order = match accepted_order(table, specs) {
        Ok(order) => order,
        Err(error) => return StartReport::refused(error),
    };

    let now_ms = ports.now_ms();
    let mut previous = Vec::with_capacity(specs.len());
    for spec in specs {
        let prior = table
            .find_by_name(&spec.name)
            .map(|record| record.spec.clone());
        previous.push((spec.name.clone(), prior));
        table.upsert(spec.clone(), now_ms);
    }

    let mut report = StartReport {
        outcomes: Vec::with_capacity(order.len()),
        failure: None,
        unsaved: None,
        pending: Vec::new(),
    };
    let mut waiting: HashSet<String> = blocked.iter().cloned().collect();
    let by_name: std::collections::HashMap<&str, &AppSpec> = specs
        .iter()
        .map(|spec| (spec.name.as_str(), spec))
        .collect();
    for name in &order {
        let waiting_on = waiting_dependencies(by_name[name.as_str()], &waiting);
        if !waiting_on.is_empty() {
            defer_one(table, name, waiting_on, &mut report, &mut waiting);
            continue;
        }
        match launch(table, name, logs_dir, ports, StartMode::Register).await {
            Ok(outcome) => {
                if awaits_ready(table, name) {
                    waiting.insert(name.clone());
                }
                report.outcomes.push(outcome);
            }
            Err(error) => {
                log_abandoned_start(name, &error);
                report.failure = Some(error);
                break;
            }
        }
    }
    if report.failure.is_some() {
        forget_unlaunched(table, &previous, &report.outcomes, now_ms);
    }
    if let Err(error) = save_table(table, ports).await {
        log_unsaved_table(report.outcomes.len(), &error);
        report.unsaved = Some(error);
    }
    report
}

pub(crate) fn waiting_dependencies(spec: &AppSpec, waiting: &HashSet<String>) -> Vec<String> {
    spec.depends_on
        .iter()
        .filter(|dependency| waiting.contains(*dependency))
        .cloned()
        .collect()
}

fn defer_one(
    table: &ProcessTable,
    name: &str,
    waiting_on: Vec<String>,
    report: &mut StartReport,
    waiting: &mut HashSet<String>,
) {
    let pm_id = table
        .find_by_name(name)
        .expect("internal error: a declared service always has a record")
        .runtime
        .pm_id;
    report.outcomes.push(StartOutcome {
        pm_id,
        name: name.to_string(),
        pid: None,
        kind: StartKind::Deferred,
    });
    report.pending.push(DeferredStart {
        name: name.to_string(),
        waiting_on,
        mode: StartMode::Register,
    });
    waiting.insert(name.to_string());
}

fn awaits_ready(table: &ProcessTable, name: &str) -> bool {
    table
        .find_by_name(name)
        .is_some_and(ProcessRecord::awaits_ready)
}

fn forget_unlaunched(
    table: &mut ProcessTable,
    previous: &[(String, Option<AppSpec>)],
    outcomes: &[StartOutcome],
    now_ms: u64,
) {
    for (name, prior) in previous {
        if outcomes.iter().any(|outcome| &outcome.name == name) {
            continue;
        }
        match prior {
            Some(spec) => {
                table.upsert(spec.clone(), now_ms);
            }
            None => {
                table.remove(&AppSelector::Name(name.clone()));
            }
        }
    }
}

fn log_unsaved_table(started: usize, error: &UsecaseError) {
    tracing::warn!(
        name: "pm3.state.save_failed",
        {
            pm3.operation.name = "start",
            pm3.app.count = started,
            error.type = "usecases::UsecaseError",
            exception.message = %error,
        },
        "pm3 cannot persist the process table after starting, so a daemon restart may lose these services",
    );
}

fn accepted_order(table: &ProcessTable, specs: &[AppSpec]) -> Result<Vec<String>> {
    for spec in specs {
        validate_spec(spec)?;
    }
    start_order(table, specs)
}

fn log_abandoned_start(app: &str, error: &UsecaseError) {
    tracing::warn!(
        name: "pm3.app.start_failed",
        { pm3.app.name = app, error.type = "usecases::UsecaseError", exception.message = %error },
        "pm3 cannot start a service, so it leaves the rest of the batch alone",
    );
}

fn start_order(table: &ProcessTable, specs: &[AppSpec]) -> Result<Vec<String>> {
    let known = table.dependency_nodes();
    let mut nodes: Vec<DependencyNode<'_>> = specs.iter().map(AppSpec::dependency_node).collect();
    nodes.extend(
        known
            .into_iter()
            .filter(|node| !names_include(specs, node.name)),
    );
    Ok(topo_sort(&nodes)?
        .into_iter()
        .filter(|name| names_include(specs, name))
        .collect())
}

fn names_include(specs: &[AppSpec], candidate: &str) -> bool {
    specs.iter().any(|spec| spec.name == candidate)
}

pub(crate) async fn start_one(
    table: &mut ProcessTable,
    name: &str,
    logs_dir: &str,
    ports: &impl Ports,
) -> Result<StartOutcome> {
    launch(table, name, logs_dir, ports, StartMode::Fire).await
}

pub(crate) async fn launch_deferred(
    table: &mut ProcessTable,
    name: &str,
    logs_dir: &str,
    mode: StartMode,
    ports: &impl Ports,
) -> Result<StartOutcome> {
    launch(table, name, logs_dir, ports, mode).await
}

async fn launch(
    table: &mut ProcessTable,
    name: &str,
    logs_dir: &str,
    ports: &impl Ports,
    mode: StartMode,
) -> Result<StartOutcome> {
    let record = table
        .find_by_name_mut(name)
        .expect("internal error: the caller only launches records the table holds");

    if !record.runtime.status.is_settled() {
        record.runtime.arm_schedule();
        if record.runtime.status.is_shutting_down() {
            record.runtime.request_restart();
        }
        return Ok(StartOutcome {
            pm_id: record.runtime.pm_id,
            name: name.to_string(),
            pid: record.runtime.pid,
            kind: StartKind::AlreadyRunning,
        });
    }

    if mode == StartMode::Register && record.spec.is_scheduled_task() {
        record.runtime.arm_schedule();
        return Ok(StartOutcome {
            pm_id: record.runtime.pm_id,
            name: name.to_string(),
            pid: None,
            kind: StartKind::Scheduled,
        });
    }

    let launch = build_launch_spec(&record.spec, logs_dir, ports)?;
    let launched = ports.spawn(&launch).await?;
    let now_ms = ports.now_ms();
    let identity = capture_identity(&record.spec, launched.pid, ports).await;
    let has_probe = record.spec.ready_probe.is_some();

    record.runtime.arm_schedule();
    record.runtime.mark_launched(launched.pid, now_ms);
    if !has_probe {
        record.runtime.mark_online();
    }
    record.runtime.record_identity(identity);
    log_started(name, launched.pid);
    Ok(StartOutcome {
        pm_id: record.runtime.pm_id,
        name: name.to_string(),
        pid: Some(launched.pid),
        kind: StartKind::Spawned,
    })
}

fn log_started(app: &str, pid: u32) {
    tracing::info!(
        name: "pm3.app.started",
        { pm3.app.name = app, process.pid = pid },
        "pm3 started a service",
    );
}

pub(crate) async fn capture_identity(
    spec: &AppSpec,
    pid: u32,
    ports: &impl Ports,
) -> Option<ProcessIdentity> {
    let token = ports.identity(pid).await.into_token()?;
    let launch_digest = ports.digest(&render_identity(spec));
    let binary_digest = ports
        .file_digest(&spec.script)
        .await
        .inspect_err(|error| log_unusable_identity(&spec.name, error))
        .ok()?;
    Some(ProcessIdentity {
        token,
        launch_digest,
        binary_digest,
    })
}

fn log_unusable_identity(app: &str, error: &FingerprintError) {
    tracing::warn!(
        name: "pm3.app.fingerprint_failed",
        {
            pm3.app.name = app,
            error.type = "usecases::FingerprintError",
            exception.message = %error,
        },
        "pm3 cannot fingerprint a launched service, so a daemon restart will restart it",
    );
}

pub(crate) fn build_launch_spec(
    spec: &AppSpec,
    logs_dir: &str,
    ports: &impl Ports,
) -> Result<LaunchSpec> {
    let wrapped = ports.wrap(&spec.name, &spec.sandbox, &spec.script, &spec.args)?;
    let paths = log_paths(logs_dir, &spec.name);
    Ok(LaunchSpec {
        name: spec.name.clone(),
        program: wrapped.program,
        args: wrapped.args,
        cwd: spec.cwd.clone(),
        env: launch_environment(&spec.env),
        stdout_path: paths.stdout,
        stderr_path: paths.stderr,
        self_responsible: spec.self_responsible,
        priority: spec.priority,
    })
}

fn launch_environment(env: &[EnvValue]) -> Vec<(String, String)> {
    env.iter().map(EnvValue::pair).collect()
}

#[must_use]
pub fn refused_services(requested: &[String], outcomes: &[StartOutcome]) -> Vec<String> {
    requested
        .iter()
        .filter(|name| !outcomes.iter().any(|outcome| &outcome.name == *name))
        .cloned()
        .collect()
}

#[derive(Debug, Eq, PartialEq)]
pub enum StartSettlement {
    Committed,
    Partial { refused: Vec<String> },
    Unsaved,
}

#[must_use]
pub fn settle_start(refused: Vec<String>, unsaved: Option<&str>) -> StartSettlement {
    if !refused.is_empty() {
        return StartSettlement::Partial { refused };
    }
    if unsaved.is_some() {
        return StartSettlement::Unsaved;
    }
    StartSettlement::Committed
}

#[cfg(test)]
#[path = "tests/start_tests.rs"]
mod tests;
