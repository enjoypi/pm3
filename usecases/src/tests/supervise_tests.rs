use entities::AppSpec;

use super::*;
use crate::{
    AppSelector,
    ports_test_helpers::{FakePorts, LOGS_DIR, spec},
    start::start_apps,
};

const CRASH: ExitOutcome = ExitOutcome::Code(1);
const CLEAN: ExitOutcome = ExitOutcome::Code(0);
const UNOBSERVED: ExitOutcome = ExitOutcome::Unobserved;

async fn running_table(ports: &FakePorts, candidate: AppSpec) -> ProcessTable {
    let mut table = ProcessTable::new();
    start_apps(&mut table, &[candidate], LOGS_DIR, &[], ports).await;
    table
}

#[tokio::test]
async fn a_stable_crash_schedules_a_restart_after_the_configured_delay() {
    let ports = FakePorts::new(1000);
    let mut table = running_table(&ports, spec("api")).await;
    ports.advance_to(9000);
    let action = handle_child_exit(&mut table, "api", CRASH, &ports).await;
    assert_eq!(action, ExitAction::RestartAfter { delay_ms: 250 });
    let record = table.find(&AppSelector::Id(1)).expect("record present");
    assert_eq!(record.runtime.restart_time, 1);
    assert_eq!(record.runtime.unstable_restarts, 0);
}

#[tokio::test]
async fn repeated_fast_crashes_trip_the_breaker_into_errored() {
    let ports = FakePorts::new(1000);
    let candidate = AppSpec {
        max_restarts: 2,
        ..spec("api")
    };
    let mut table = running_table(&ports, candidate).await;

    let first = handle_child_exit(&mut table, "api", CRASH, &ports).await;
    assert_eq!(first, ExitAction::RestartAfter { delay_ms: 250 });

    let relaunched = table.find_mut(&AppSelector::Id(1)).expect("record present");
    relaunched.runtime.mark_launched(101, 1000);
    relaunched.runtime.mark_online();

    let second = handle_child_exit(&mut table, "api", CRASH, &ports).await;
    assert_eq!(
        second,
        ExitAction::Settled {
            status: ProcessStatus::Errored,
            alarming: true,
        }
    );
    let record = table.find(&AppSelector::Id(1)).expect("record present");
    assert_eq!(record.runtime.status, ProcessStatus::Errored);
    assert_eq!(record.runtime.unstable_restarts, 2);
}

#[tokio::test]
async fn a_clean_exit_without_autorestart_settles_as_stopped() {
    let ports = FakePorts::new(1000);
    let candidate = AppSpec {
        autorestart: false,
        ..spec("api")
    };
    let mut table = running_table(&ports, candidate).await;
    let action = handle_child_exit(&mut table, "api", CLEAN, &ports).await;
    assert_eq!(
        action,
        ExitAction::Settled {
            status: ProcessStatus::Stopped,
            alarming: false,
        }
    );
}

#[tokio::test]
async fn a_crash_without_autorestart_settles_as_errored() {
    let ports = FakePorts::new(1000);
    let candidate = AppSpec {
        autorestart: false,
        ..spec("api")
    };
    let mut table = running_table(&ports, candidate).await;
    let action = handle_child_exit(&mut table, "api", CRASH, &ports).await;
    assert_eq!(
        action,
        ExitAction::Settled {
            status: ProcessStatus::Errored,
            alarming: true,
        }
    );
}

#[tokio::test]
async fn an_exit_pm3_could_not_observe_settles_as_stopped_not_errored() {
    let ports = FakePorts::new(1000);
    let candidate = AppSpec {
        autorestart: false,
        ..spec("api")
    };
    let mut table = running_table(&ports, candidate).await;
    let action = handle_child_exit(&mut table, "api", UNOBSERVED, &ports).await;
    assert_eq!(
        action,
        ExitAction::Settled {
            status: ProcessStatus::Stopped,
            alarming: true,
        }
    );
}

#[tokio::test]
async fn a_signalled_child_without_autorestart_settles_as_errored() {
    let ports = FakePorts::new(1000);
    let candidate = AppSpec {
        autorestart: false,
        ..spec("api")
    };
    let mut table = running_table(&ports, candidate).await;
    let action = handle_child_exit(&mut table, "api", ExitOutcome::Signalled, &ports).await;
    assert_eq!(
        action,
        ExitAction::Settled {
            status: ProcessStatus::Errored,
            alarming: true,
        }
    );
}

#[tokio::test]
async fn an_operator_stop_settles_without_restarting() {
    let ports = FakePorts::new(1000);
    let mut table = running_table(&ports, spec("api")).await;
    let stopping = table.find_mut(&AppSelector::Id(1)).expect("record present");
    stopping.runtime.mark_stopping();
    let action = handle_child_exit(&mut table, "api", CRASH, &ports).await;
    assert_eq!(
        action,
        ExitAction::Settled {
            status: ProcessStatus::Stopped,
            alarming: false,
        }
    );
    let record = table.find(&AppSelector::Id(1)).expect("record present");
    assert_eq!(record.runtime.restart_time, 0);
}

#[tokio::test]
async fn an_operator_restart_reschedules_without_delay() {
    let ports = FakePorts::new(1000);
    let mut table = running_table(&ports, spec("api")).await;
    let restarting = table.find_mut(&AppSelector::Id(1)).expect("record present");
    restarting.runtime.mark_stopping();
    restarting.runtime.request_restart();
    let action = handle_child_exit(&mut table, "api", CRASH, &ports).await;
    assert_eq!(action, ExitAction::RestartAfter { delay_ms: 0 });
    let record = table.find(&AppSelector::Id(1)).expect("record present");
    assert!(!record.runtime.pending_restart);
}

#[tokio::test]
async fn an_exit_after_a_clock_rollback_does_not_count_as_unstable() {
    let ports = FakePorts::new(1000);
    let candidate = AppSpec {
        max_restarts: 1,
        ..spec("api")
    };
    let mut table = running_table(&ports, candidate).await;
    ports.advance_to(500);
    let action = handle_child_exit(&mut table, "api", CRASH, &ports).await;
    assert_eq!(action, ExitAction::RestartAfter { delay_ms: 250 });
    let record = table.find(&AppSelector::Id(1)).expect("record present");
    assert_eq!(record.runtime.unstable_restarts, 0);
}

#[tokio::test]
async fn a_persistence_failure_still_reports_the_decided_action() {
    let ports = FakePorts::new(1000);
    let mut table = running_table(&ports, spec("api")).await;
    ports.fail_save();
    let action = handle_child_exit(&mut table, "api", CRASH, &ports).await;
    assert!(
        matches!(action, ExitAction::RestartAfter { .. }),
        "got: {action:?}"
    );
}

#[tokio::test]
async fn handling_an_exit_persists_the_table() {
    let ports = FakePorts::new(1000);
    let mut table = running_table(&ports, spec("api")).await;
    handle_child_exit(&mut table, "api", CRASH, &ports).await;
    assert_eq!(ports.save_count(), 2);
}

#[tokio::test]
async fn a_listed_exit_code_settles_as_a_clean_stop() {
    let ports = FakePorts::new(1000);
    let candidate = AppSpec {
        stop_exit_codes: vec![3],
        ..spec("api")
    };
    let mut table = running_table(&ports, candidate).await;
    let action = handle_child_exit(&mut table, "api", ExitOutcome::Code(3), &ports).await;
    assert_eq!(
        action,
        ExitAction::Settled {
            status: ProcessStatus::Stopped,
            alarming: false,
        }
    );
    let record = table.find(&AppSelector::Id(1)).expect("record present");
    assert_eq!(record.runtime.restart_time, 0);
}

#[tokio::test]
async fn an_unlisted_exit_code_still_restarts() {
    let ports = FakePorts::new(1000);
    let candidate = AppSpec {
        stop_exit_codes: vec![3],
        ..spec("api")
    };
    let mut table = running_table(&ports, candidate).await;
    let action = handle_child_exit(&mut table, "api", ExitOutcome::Code(7), &ports).await;
    assert!(
        matches!(action, ExitAction::RestartAfter { .. }),
        "got: {action:?}"
    );
}

#[tokio::test]
async fn a_signal_death_is_never_a_clean_stop() {
    let ports = FakePorts::new(1000);
    let candidate = AppSpec {
        stop_exit_codes: vec![3],
        ..spec("api")
    };
    let mut table = running_table(&ports, candidate).await;
    let action = handle_child_exit(&mut table, "api", ExitOutcome::Signalled, &ports).await;
    assert!(
        matches!(action, ExitAction::RestartAfter { .. }),
        "got: {action:?}"
    );
}

#[tokio::test]
async fn a_supervised_restart_answers_to_the_breaker() {
    let ports = FakePorts::new(1000);
    let candidate = AppSpec {
        max_restarts: 1,
        ..spec("api")
    };
    let mut table = running_table(&ports, candidate).await;
    let record = table.find_mut(&AppSelector::Id(1)).expect("record present");
    record.runtime.request_supervised_restart();

    let action = handle_child_exit(&mut table, "api", CRASH, &ports).await;

    assert_eq!(
        action,
        ExitAction::Settled {
            status: ProcessStatus::Errored,
            alarming: true,
        },
        "a breached breaker must not be bypassed by a supervised restart"
    );
}

#[tokio::test]
async fn a_supervised_restart_backs_off_like_a_crash() {
    let ports = FakePorts::new(1000);
    let mut table = running_table(&ports, spec("api")).await;
    let queued = table.find_mut(&AppSelector::Id(1)).expect("record present");
    queued.runtime.request_supervised_restart();

    let action = handle_child_exit(&mut table, "api", UNOBSERVED, &ports).await;

    assert_eq!(action, ExitAction::RestartAfter { delay_ms: 250 });
    let settled = table.find(&AppSelector::Id(1)).expect("record present");
    assert_eq!(settled.runtime.restart_time, 1, "the tally must move");
}

#[tokio::test]
async fn a_user_restart_still_bypasses_the_breaker() {
    let ports = FakePorts::new(1000);
    let candidate = AppSpec {
        max_restarts: 1,
        ..spec("api")
    };
    let mut table = running_table(&ports, candidate).await;
    let record = table.find_mut(&AppSelector::Id(1)).expect("record present");
    record.runtime.request_restart();

    let action = handle_child_exit(&mut table, "api", UNOBSERVED, &ports).await;

    assert_eq!(
        action,
        ExitAction::RestartAfter { delay_ms: 0 },
        "an operator asked for this restart"
    );
}

#[tokio::test]
async fn a_backoff_remembers_when_the_restart_is_due() {
    let ports = FakePorts::new(1000);
    let mut table = running_table(&ports, spec("api")).await;
    ports.advance_to(9000);

    handle_child_exit(&mut table, "api", CRASH, &ports).await;

    let record = table.find(&AppSelector::Id(1)).expect("record present");
    assert_eq!(record.runtime.restart_due_at_ms, Some(9250));
}

#[tokio::test]
async fn a_settled_exit_leaves_no_restart_due() {
    let ports = FakePorts::new(1000);
    let mut table = running_table(&ports, spec("api")).await;
    table
        .find_mut(&AppSelector::Id(1))
        .expect("record present")
        .runtime
        .restart_due_at_ms = Some(7);
    table
        .find_mut(&AppSelector::Id(1))
        .expect("record present")
        .runtime
        .mark_stopping();

    handle_child_exit(&mut table, "api", CLEAN, &ports).await;

    let record = table.find(&AppSelector::Id(1)).expect("record present");
    assert_eq!(record.runtime.restart_due_at_ms, None);
}
