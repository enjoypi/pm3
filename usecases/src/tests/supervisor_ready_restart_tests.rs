use super::*;
use crate::{
    SupervisionRequest, ports::ExitOutcome, ports_test_helpers::StaticResolver,
    selector::AppSelector,
};

async fn timed_out(supervisor: &mut Supervisor, ports: &FakePorts) -> u64 {
    let effect = start_probed(supervisor, ports, "web").await;
    let generation = generation_of(&effect);
    supervisor
        .on_ready_timeout("web", generation, "not ready", ports)
        .await;
    generation
}

fn schedules_restart(effects: &[SupervisionEffect]) -> bool {
    effects
        .iter()
        .any(|candidate| matches!(candidate, SupervisionEffect::ScheduleRestart { .. }))
}

#[tokio::test]
async fn a_restart_requested_after_a_probe_failure_survives_the_exit() {
    let mut supervisor = supervisor();
    let ports = FakePorts::new(0);
    let generation = timed_out(&mut supervisor, &ports).await;
    let mut effects = Vec::new();
    supervisor.restart_now("web", &ports, &mut effects).await;

    let after_exit = supervisor
        .on_exit("web", generation, ExitOutcome::Code(143), &ports)
        .await;

    assert!(schedules_restart(&after_exit), "got: {after_exit:?}");
    assert_ne!(status_of(&supervisor, "web"), ProcessStatus::Errored);
}

#[tokio::test]
async fn an_operator_restart_forgives_the_probe_failure() {
    let mut supervisor = supervisor();
    let ports = FakePorts::new(0);
    let generation = timed_out(&mut supervisor, &ports).await;
    let (outcome, _effects) = supervisor
        .handle(
            SupervisionRequest::Restart(AppSelector::Name("web".to_string())),
            &StaticResolver::always(),
            &ports,
        )
        .await;
    assert!(outcome.is_ok(), "got: {outcome:?}");

    assert!(!supervisor.ready_failed.contains("web"));
    let after_exit = supervisor
        .on_exit("web", generation, ExitOutcome::Code(143), &ports)
        .await;
    assert!(schedules_restart(&after_exit), "got: {after_exit:?}");
}

#[tokio::test]
async fn an_operator_start_forgives_the_probe_failure() {
    let mut supervisor = supervisor();
    let ports = FakePorts::new(0);
    let generation = timed_out(&mut supervisor, &ports).await;
    let (outcome, _effects) = supervisor
        .handle(
            SupervisionRequest::Start {
                services: vec!["web".to_string()],
            },
            &StaticResolver::always(),
            &ports,
        )
        .await;
    assert!(outcome.is_ok(), "got: {outcome:?}");

    assert!(!supervisor.ready_failed.contains("web"));
    let after_exit = supervisor
        .on_exit("web", generation, ExitOutcome::Code(143), &ports)
        .await;
    assert!(schedules_restart(&after_exit), "got: {after_exit:?}");
}

#[tokio::test]
async fn a_settled_probe_failure_drops_any_restart_request() {
    let mut supervisor = supervisor();
    let ports = FakePorts::new(0);
    timed_out(&mut supervisor, &ports).await;
    supervisor
        .table
        .find_by_name_mut("web")
        .expect("web should exist")
        .runtime
        .request_supervised_restart();

    crate::supervise::settle_failed_probe(&mut supervisor.table, "web", &ports)
        .await
        .expect("the save should hold");

    let runtime = &supervisor.table.find_by_name("web").expect("web").runtime;
    assert!(!runtime.pending_restart);
    assert!(!runtime.supervised_restart);
}
