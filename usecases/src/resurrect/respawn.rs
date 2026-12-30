use std::collections::{BTreeMap, HashSet};

use super::{ResurrectReport, adopt, judge::Verdict, log_recovery_failure};
use crate::{
    Ports,
    start::{DeferredStart, StartMode, start_one, waiting_dependencies},
    table::ProcessTable,
};

pub(super) async fn revive_in_order(
    table: &mut ProcessTable,
    order: &[String],
    verdicts: &BTreeMap<String, (Verdict, Option<String>)>,
    logs_dir: &str,
    ports: &impl Ports,
) -> ResurrectReport {
    let mut report = ResurrectReport::default();
    let mut waiting = HashSet::new();
    for name in order {
        let Some((verdict, _expected)) = verdicts.get(name) else {
            continue;
        };
        match verdict {
            Verdict::Adopt => {
                let outcome = adopt(table, name, ports).await;
                note_waiting(table, name, &mut waiting);
                report.outcomes.push(outcome);
            }
            Verdict::Settle { .. } => {}
            Verdict::Respawn { .. } => {
                respawn(table, name, logs_dir, ports, &mut waiting, &mut report).await;
            }
        }
    }
    report
}

async fn respawn(
    table: &mut ProcessTable,
    name: &str,
    logs_dir: &str,
    ports: &impl Ports,
    waiting: &mut HashSet<String>,
    report: &mut ResurrectReport,
) {
    let waiting_on = blocking_dependencies(table, name, waiting);
    if !waiting_on.is_empty() {
        waiting.insert(name.to_string());
        report.pending.push(DeferredStart {
            name: name.to_string(),
            waiting_on,
            mode: StartMode::Fire,
        });
        return;
    }
    match start_one(table, name, logs_dir, ports).await {
        Ok(outcome) => {
            note_waiting(table, name, waiting);
            report.outcomes.push(outcome);
        }
        Err(error) => {
            log_recovery_failure("respawn", Some(name), &error);
            report.failed.push(name.to_string());
        }
    }
}

fn blocking_dependencies(
    table: &ProcessTable,
    name: &str,
    waiting: &HashSet<String>,
) -> Vec<String> {
    let record = table
        .find_by_name(name)
        .expect("internal error: the topological order only names records the table holds");
    waiting_dependencies(&record.spec, waiting)
}

fn note_waiting(table: &ProcessTable, name: &str, waiting: &mut HashSet<String>) {
    let awaits = table
        .find_by_name(name)
        .is_some_and(crate::record::ProcessRecord::awaits_ready);
    if awaits {
        waiting.insert(name.to_string());
    }
}
