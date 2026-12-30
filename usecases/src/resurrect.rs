use std::collections::BTreeMap;

use entities::ProcessStatus;
use futures_util::future::join_all;
use judge::{Change, Verdict, judge_all, surviving_pid};
use respawn::revive_in_order;

use crate::{
    FingerprintError, Liveness, Ports, Result, StrandedProcess, UsecaseError,
    fingerprint::identity_confirmed,
    persist::save_table,
    record::ProcessRecord,
    start::{DeferredStart, StartKind, StartOutcome},
    table::{ProcessTable, dependency_order},
};

mod judge;
mod respawn;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum PidTrust {
    Kept,
    Lost,
    Unknown,
}

const INIT_PID: u32 = 1;

#[derive(Debug, Default)]
pub struct ResurrectReport {
    pub outcomes: Vec<StartOutcome>,
    pub pending: Vec<DeferredStart>,
    pub failed: Vec<String>,
}

pub async fn resurrect(
    table: &mut ProcessTable,
    logs_dir: &str,
    kill_timeout_ms: u64,
    ports: &impl Ports,
) -> Result<ResurrectReport> {
    let contents = ports.load().await?;
    let boot = ports.identity(INIT_PID).await.into_token();
    let trust = PidTrust::of(contents.boot.as_deref(), boot.as_deref());
    sweep_stranded(&contents.stranded, trust, kill_timeout_ms, ports).await;
    let stored = contents.records;
    let verdicts = judge_all(&stored, trust, ports).await;

    *table = ProcessTable::from_records(
        stored
            .into_iter()
            .map(|record| forget_unless_adopted(record, &verdicts))
            .collect(),
    );
    table.remember_boot(boot);

    let order = dependency_order(table, log_unordered_recovery);
    evict_all(&order, &verdicts, kill_timeout_ms, ports).await;
    let report = revive_in_order(table, &order, &verdicts, logs_dir, ports).await;
    if let Err(error) = save_table(table, ports).await {
        log_recovery_failure("persist", None, &error);
    }
    Ok(report)
}

struct Eviction<'a> {
    name: &'a str,
    stale: u32,
    expected: Option<&'a str>,
}

async fn evict_all(
    order: &[String],
    verdicts: &BTreeMap<String, (Verdict, Option<String>)>,
    kill_timeout_ms: u64,
    ports: &impl Ports,
) {
    let plans: Vec<Eviction<'_>> = order
        .iter()
        .filter_map(|name| eviction_plan(name, verdicts.get(name)?))
        .collect();
    join_all(
        plans
            .iter()
            .map(|plan| evict_pid(plan.name, plan.stale, plan.expected, kill_timeout_ms, ports)),
    )
    .await;
}

fn eviction_plan<'a>(name: &'a str, judged: &'a (Verdict, Option<String>)) -> Option<Eviction<'a>> {
    let (verdict, expected) = judged;
    match verdict {
        Verdict::Adopt => None,
        Verdict::Settle { stale } => {
            log_settle(name);
            Some(Eviction {
                name,
                stale: (*stale)?,
                expected: expected.as_deref(),
            })
        }
        Verdict::Respawn { change, stale } => {
            log_respawn(name, *change);
            Some(Eviction {
                name,
                stale: (*stale)?,
                expected: expected.as_deref(),
            })
        }
    }
}

fn log_unordered_recovery(error: &UsecaseError) {
    log_recovery_failure("order", None, error);
}

async fn sweep_stranded(
    stranded: &[StrandedProcess],
    trust: PidTrust,
    kill_timeout_ms: u64,
    ports: &impl Ports,
) {
    let pids: Vec<u32> = stranded.iter().filter_map(|orphan| orphan.pid).collect();
    let observed = ports.identities(&pids).await;
    for orphan in stranded {
        let Some(pid) = surviving_pid(
            &orphan.name,
            orphan.pid,
            orphan.token.as_deref(),
            trust,
            &observed,
        ) else {
            continue;
        };
        log_stranded(&orphan.name, pid);
        evict_pid(
            &orphan.name,
            pid,
            orphan.token.as_deref(),
            kill_timeout_ms,
            ports,
        )
        .await;
    }
}

async fn evict_pid(
    name: &str,
    pid: u32,
    expected: Option<&str>,
    kill_timeout_ms: u64,
    ports: &impl Ports,
) {
    let fresh = ports.identity(pid).await;
    if left_or_unconfirmed(name, pid, &fresh, expected, kill_timeout_ms, ports).await {
        return;
    }
    let refused = ports.terminate(pid).await.err().map(|e| e.to_string());
    log_evict(name, pid, refused.as_deref());
    let liveness = ports.wait_gone(pid, kill_timeout_ms).await;
    if left_or_unconfirmed(name, pid, &liveness, expected, kill_timeout_ms, ports).await {
        return;
    }
    let forced = ports.force_kill(pid).await.err().map(|e| e.to_string());
    log_force_evict(name, pid, forced.as_deref());
}

async fn left_or_unconfirmed(
    name: &str,
    pid: u32,
    liveness: &Liveness,
    expected: Option<&str>,
    kill_timeout_ms: u64,
    ports: &impl Ports,
) -> bool {
    if matches!(liveness, Liveness::Gone) {
        force_lingering_group(name, pid, kill_timeout_ms, ports).await;
        return true;
    }
    if !identity_confirmed(liveness, expected) {
        log_spared_evict(name, pid);
        return true;
    }
    false
}

async fn force_lingering_group(name: &str, pid: u32, kill_timeout_ms: u64, ports: &impl Ports) {
    if ports.wait_group_gone(pid, kill_timeout_ms).await {
        return;
    }
    let forced = ports.force_kill(pid).await.err().map(|e| e.to_string());
    log_lingering_group(name, pid, forced.as_deref());
}

async fn adopt(table: &mut ProcessTable, name: &str, ports: &impl Ports) -> StartOutcome {
    let (pm_id, pid) = {
        let record = table
            .find_by_name_mut(name)
            .expect("internal error: the topological order only names records the table holds");
        if !record.awaits_ready() {
            record.runtime.mark_online();
        }
        let pid = record
            .runtime
            .pid
            .expect("internal error: an adopted service was verified to hold a live pid");
        (record.runtime.pm_id, pid)
    };
    ports.adopt(pid).await;
    log_adopt(name, pid);
    StartOutcome {
        pm_id,
        name: name.to_string(),
        pid: Some(pid),
        kind: StartKind::Adopted,
    }
}

fn forget_unless_adopted(
    mut record: ProcessRecord,
    verdicts: &BTreeMap<String, (Verdict, Option<String>)>,
) -> ProcessRecord {
    let judged = verdicts
        .get(&record.runtime.name)
        .map(|(verdict, _)| verdict);
    if !record.runtime.status.is_settled() && judged != Some(&Verdict::Adopt) {
        record.runtime.mark_exited(ProcessStatus::Stopped);
    }
    record.runtime.pending_restart = false;
    record
}

fn log_settle(app: &str) {
    tracing::debug!(
        name: "pm3.resurrect.settled",
        { pm3.app.name = app },
        "pm3 finished the stop the previous daemon had started",
    );
}

fn log_adopt(app: &str, pid: u32) {
    tracing::debug!(
        name: "pm3.resurrect.adopted",
        { pm3.app.name = app, process.pid = pid },
        "pm3 reclaimed a service that outlived the previous daemon",
    );
}

fn log_stranded(app: &str, pid: u32) {
    tracing::warn!(
        name: "pm3.resurrect.stranded",
        { pm3.app.name = app, process.pid = pid },
        "pm3 can no longer read the declaration of a surviving service, so it stops the survivor instead of leaving it unmanaged",
    );
}

fn log_reboot(stored: &str, current: &str) {
    tracing::warn!(
        name: "pm3.resurrect.reboot_detected",
        { pm3.boot.stored = stored, pm3.boot.current = current },
        "the host booted since pm3 last saved its state, so every recorded pid belongs to someone else now",
    );
}

fn log_unknown_boot() {
    tracing::debug!(
        name: "pm3.resurrect.boot_unknown",
        "pm3 cannot tell whether the host rebooted, so it only signals pids whose identity it confirms",
    );
}

fn log_rebooted_pid(app: &str, pid: u32) {
    tracing::debug!(
        name: "pm3.resurrect.rebooted_pid_spared",
        { pm3.app.name = app, process.pid = pid },
        "pm3 leaves a pid from before the reboot alone instead of signalling whatever holds it now",
    );
}

fn log_spared_evict(app: &str, pid: u32) {
    tracing::warn!(
        name: "pm3.resurrect.unconfirmed_pid_spared",
        { pm3.app.name = app, process.pid = pid },
        "pm3 cannot confirm the pid still belongs to the service, so it never signals it",
    );
}

fn log_evict(app: &str, pid: u32, refused: Option<&str>) {
    let Some(reason) = refused else {
        tracing::debug!(
            name: "pm3.resurrect.survivor_stopped",
            { pm3.app.name = app, process.pid = pid },
            "pm3 stopped the stale survivor before starting its replacement",
        );
        return;
    };
    tracing::warn!(
        name: "pm3.resurrect.survivor_stop_failed",
        {
            pm3.app.name = app,
            process.pid = pid,
            error.type = "usecases::SignalError",
            exception.message = reason,
        },
        "pm3 cannot stop a stale survivor, so it may outlive its replacement",
    );
}

fn log_lingering_group(app: &str, pid: u32, refused: Option<&str>) {
    let Some(reason) = refused else {
        tracing::warn!(
            name: "pm3.resurrect.group_killed",
            { pm3.app.name = app, process.pid = pid },
            "a child outlived the service leader and still held its resources, so pm3 force killed the whole group before starting the replacement",
        );
        return;
    };
    tracing::warn!(
        name: "pm3.resurrect.group_kill_failed",
        {
            pm3.app.name = app,
            process.pid = pid,
            error.type = "usecases::SignalError",
            exception.message = reason,
        },
        "pm3 cannot force kill a group whose child outlived the leader, so the replacement may fail to claim the resources it needs",
    );
}

fn log_force_evict(app: &str, pid: u32, refused: Option<&str>) {
    let Some(reason) = refused else {
        tracing::debug!(
            name: "pm3.resurrect.survivor_killed",
            { pm3.app.name = app, process.pid = pid },
            "pm3 force killed the stale survivor that ignored the stop signal",
        );
        return;
    };
    tracing::warn!(
        name: "pm3.resurrect.survivor_kill_failed",
        {
            pm3.app.name = app,
            process.pid = pid,
            error.type = "usecases::SignalError",
            exception.message = reason,
        },
        "pm3 cannot force kill a stale survivor, so it outlives its replacement",
    );
}

fn log_unverifiable_binary(app: &str, error: &FingerprintError) {
    tracing::debug!(
        name: "pm3.resurrect.binary_unverified",
        {
            pm3.app.name = app,
            error.type = "usecases::FingerprintError",
            exception.message = %error,
        },
        "pm3 cannot read the program to verify it, so it keeps the confirmed survivor under watch",
    );
}

fn log_recovery_failure(action: &str, app: Option<&str>, error: &UsecaseError) {
    tracing::warn!(
        name: "pm3.resurrect.step_failed",
        {
            pm3.operation.name = action,
            pm3.app.name = app,
            error.type = "usecases::UsecaseError",
            exception.message = %error,
        },
        "pm3 cannot finish a recovery step, so it keeps the services it already reclaimed",
    );
}

fn log_respawn(app: &str, change: Change) {
    let reason = change.as_str();
    tracing::debug!(
        name: "pm3.resurrect.respawned",
        { pm3.app.name = app, pm3.reason = reason },
        "pm3 cannot reclaim a service, so it starts a fresh one",
    );
}

impl PidTrust {
    fn of(stored: Option<&str>, current: Option<&str>) -> Self {
        let (Some(stored), Some(current)) = (stored, current) else {
            log_unknown_boot();
            return Self::Unknown;
        };
        if stored == current {
            return Self::Kept;
        }
        log_reboot(stored, current);
        Self::Lost
    }
}

#[cfg(test)]
#[path = "tests/resurrect_tests.rs"]
mod tests;
