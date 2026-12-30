use entities::{ProcessStatus, RestartDecision, decide_restart};

use crate::{
    Ports, Result, UsecaseError, persist::save_table, ports::ExitOutcome, record::ProcessRecord,
    table::ProcessTable,
};

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ExitAction {
    RestartAfter {
        delay_ms: u64,
    },
    Settled {
        status: ProcessStatus,
        alarming: bool,
    },
}

pub async fn handle_child_exit(
    table: &mut ProcessTable,
    name: &str,
    outcome: ExitOutcome,
    ports: &impl Ports,
) -> ExitAction {
    let now_ms = ports.now_ms();
    let action = classify_exit(table, name, outcome, now_ms);
    if let Err(error) = save_table(table, ports).await {
        log_unsaved_exit(name, &error);
    }
    action
}

fn log_unsaved_exit(app: &str, error: &UsecaseError) {
    tracing::warn!(
        name: "pm3.state.save_failed",
        {
            pm3.operation.name = "exit",
            pm3.app.name = app,
            error.type = "usecases::UsecaseError",
            exception.message = %error,
        },
        "pm3 cannot persist the process table after a child exited, so a daemon restart may misjudge this service",
    );
}

pub async fn settle_failed_probe(
    table: &mut ProcessTable,
    name: &str,
    ports: &impl Ports,
) -> Result<()> {
    let record = table
        .find_by_name_mut(name)
        .expect("internal error: the exit guard checked the record");
    record.runtime.mark_exited(ProcessStatus::Errored);
    record.runtime.cancel_restart();
    save_table(table, ports).await?;
    Ok(())
}

fn settle_without_the_breaker(
    record: &mut ProcessRecord,
    outcome: ExitOutcome,
) -> Option<ExitAction> {
    let was_stopping = record.runtime.status.is_shutting_down();
    let supervised = record.runtime.takes_the_breaker();
    let requested = record.runtime.take_restart_request();

    if requested {
        if supervised {
            return None;
        }
        return Some(ExitAction::RestartAfter { delay_ms: 0 });
    }
    if was_stopping || stops_on_this_code(record, outcome) {
        return Some(ExitAction::Settled {
            status: ProcessStatus::Stopped,
            alarming: false,
        });
    }
    None
}

fn stops_on_this_code(record: &ProcessRecord, outcome: ExitOutcome) -> bool {
    if let ExitOutcome::Code(code) = outcome {
        record.spec.stops_on(code)
    } else {
        false
    }
}

fn classify_exit(
    table: &mut ProcessTable,
    name: &str,
    outcome: ExitOutcome,
    now_ms: u64,
) -> ExitAction {
    let record = table
        .find_by_name_mut(name)
        .expect("internal error: the exit guard checked the record");
    let action = decide_exit(record, outcome, now_ms);
    remember_due(record, action, now_ms)
}

fn decide_exit(record: &mut ProcessRecord, outcome: ExitOutcome, now_ms: u64) -> ExitAction {
    if let Some(settled) = settle_without_the_breaker(record, outcome) {
        record.runtime.mark_exited(ProcessStatus::Stopped);
        return settled;
    }

    let decision = decide_restart(
        record.spec.restart_policy(),
        record.runtime.elapsed_since_launch_ms(now_ms),
        record.runtime.unstable_restarts,
    );
    apply_decision(
        record,
        decision,
        settled_status(outcome),
        outcome != ExitOutcome::Code(0),
    )
}

pub fn classify_launch_failure(table: &mut ProcessTable, name: &str, now_ms: u64) -> ExitAction {
    let record = table
        .find_by_name_mut(name)
        .expect("internal error: only a service the table holds can fail to launch");
    let decision = decide_restart(
        record.spec.restart_policy(),
        Some(0),
        record.runtime.unstable_restarts,
    );
    let action = apply_decision(record, decision, ProcessStatus::Errored, true);
    remember_due(record, action, now_ms)
}

const fn remember_due(record: &mut ProcessRecord, action: ExitAction, now_ms: u64) -> ExitAction {
    if let ExitAction::RestartAfter { delay_ms } = action {
        record.runtime.restart_due_at_ms = Some(now_ms.saturating_add(delay_ms));
    }
    action
}

fn apply_decision(
    record: &mut ProcessRecord,
    decision: RestartDecision,
    status: ProcessStatus,
    alarming: bool,
) -> ExitAction {
    match decision {
        RestartDecision::Restart {
            delay_ms,
            unstable_restarts,
        } => {
            record.runtime.mark_exited(ProcessStatus::Stopped);
            record.runtime.count_restart(unstable_restarts);
            ExitAction::RestartAfter { delay_ms }
        }
        RestartDecision::GiveUp { unstable_restarts } => {
            record.runtime.mark_exited(status);
            record.runtime.unstable_restarts = unstable_restarts;
            ExitAction::Settled { status, alarming }
        }
    }
}

const fn settled_status(outcome: ExitOutcome) -> ProcessStatus {
    if outcome.failed() {
        ProcessStatus::Errored
    } else {
        ProcessStatus::Stopped
    }
}

#[cfg(test)]
#[path = "tests/supervise_tests.rs"]
mod tests;
