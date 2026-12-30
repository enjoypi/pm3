use entities::ProcessStatus;

use crate::{
    Ports, Result, UsecaseError,
    persist::save_table,
    record::ProcessRecord,
    selector::AppSelector,
    table::{ProcessTable, dependency_order},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StopOutcome {
    pub name: String,
    pub force_kill_pid: Option<u32>,
}

pub async fn stop_app(
    table: &mut ProcessTable,
    selector: &AppSelector,
    ports: &impl Ports,
) -> Result<StopOutcome> {
    let record = table.require_mut(selector)?;
    record.runtime.disarm_schedule();
    record.runtime.cancel_restart();
    let outcome = request_stop(record, ports).await?;
    save_table(table, ports).await?;
    Ok(outcome)
}

pub async fn stop_all_apps(table: &mut ProcessTable, ports: &impl Ports) -> Vec<StopOutcome> {
    let order = dependency_order(table, log_unordered_shutdown);
    let mut stopped = Vec::with_capacity(order.len());
    for name in order.iter().rev() {
        let record = table
            .find_by_name_mut(name)
            .expect("internal error: the topological order only names records the table holds");
        record.runtime.disarm_schedule();
        record.runtime.cancel_restart();
        if record.runtime.status.is_settled() {
            continue;
        }
        match request_stop(record, ports).await {
            Ok(outcome) => stopped.push(outcome),
            Err(error) => {
                record.runtime.mark_stopping();
                log_refused_stop(name, &error);
            }
        }
    }
    if let Err(error) = save_table(table, ports).await {
        log_unsaved_stop_all(stopped.len(), &error);
    }
    stopped
}

fn log_unsaved_stop_all(stopped: usize, error: &UsecaseError) {
    tracing::warn!(
        name: "pm3.state.save_failed",
        {
            pm3.operation.name = "stop_all",
            pm3.app.count = stopped,
            error.type = "usecases::UsecaseError",
            exception.message = %error,
        },
        "pm3 cannot persist the process table after stopping every service, so a daemon restart may revive them",
    );
}

fn log_unordered_shutdown(error: &UsecaseError) {
    tracing::warn!(
        name: "pm3.app.order_failed",
        {
            pm3.operation.name = "stop_all",
            error.type = "usecases::UsecaseError",
            exception.message = %error,
        },
        "pm3 cannot order the shutdown, so it stops every service in table order",
    );
}

pub async fn persist_for_handover(table: &ProcessTable, ports: &impl Ports) -> Result<Vec<String>> {
    let draining = table
        .records()
        .iter()
        .filter(|record| record.runtime.status.is_shutting_down())
        .map(|record| record.runtime.name.clone())
        .collect();
    save_table(table, ports).await?;
    Ok(draining)
}

fn log_refused_stop(app: &str, error: &UsecaseError) {
    tracing::warn!(
        name: "pm3.app.stop_failed",
        {
            pm3.operation.name = "stop_all",
            pm3.app.name = app,
            error.type = "usecases::UsecaseError",
            exception.message = %error,
        },
        "pm3 cannot stop a service while stopping every service",
    );
}

pub(crate) async fn request_stop(
    record: &mut ProcessRecord,
    ports: &impl Ports,
) -> Result<StopOutcome> {
    let name = record.runtime.name.clone();

    let live = record.runtime.live_pid();
    let Some(pid) = live else {
        record.runtime.mark_exited(ProcessStatus::Stopped);
        return Ok(StopOutcome {
            name,
            force_kill_pid: None,
        });
    };

    ports.terminate(pid).await?;
    record.runtime.mark_stopping();
    log_stopping(&name, pid);
    Ok(StopOutcome {
        name,
        force_kill_pid: Some(pid),
    })
}

fn log_stopping(app: &str, pid: u32) {
    tracing::info!(
        name: "pm3.app.stopping",
        { pm3.app.name = app, process.pid = pid },
        "pm3 asked a service to stop",
    );
}

#[cfg(test)]
#[path = "tests/stop_tests.rs"]
mod tests;
