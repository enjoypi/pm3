use entities::ProcessStatus;

use super::*;
use crate::{
    SupervisionEffect,
    ports_test_helpers::{FakePorts, spec, status_of, supervisor},
    record::ProcessRecord,
};

fn backing_off(name: &str, due_ms: u64) -> ProcessRecord {
    let mut runtime = entities::ProcessRuntime::new(1, name.to_string(), 0);
    runtime.restart_due_at_ms = Some(due_ms);
    ProcessRecord {
        spec: spec(name),
        runtime,
    }
}

#[tokio::test]
async fn a_restart_backing_off_across_a_takeover_is_queued_for_the_time_left() {
    let ports = FakePorts::new(1000);
    ports.seed_stored(vec![backing_off("api", 1600)]);
    let mut supervisor = supervisor();

    let effects = supervisor
        .resurrect_saved(&ports)
        .await
        .expect("the takeover should hold");

    assert!(
        effects.contains(&SupervisionEffect::ScheduleRestart {
            name: "api".to_string(),
            delay_ms: 600,
        }),
        "got: {effects:?}"
    );
    supervisor.on_restart("api", &ports).await;
    assert_eq!(status_of(&supervisor, "api"), ProcessStatus::Online);
}

fn queued_restart(effects: &[SupervisionEffect], name: &str) -> Option<u64> {
    effects.iter().find_map(|candidate| {
        let SupervisionEffect::ScheduleRestart {
            name: queued,
            delay_ms,
        } = candidate
        else {
            return None;
        };
        (queued == name).then_some(*delay_ms)
    })
}

fn alerts_launch_failure(effects: &[SupervisionEffect], name: &str) -> bool {
    effects.iter().any(|candidate| {
        matches!(
            candidate,
            SupervisionEffect::Notify(crate::alert::Alert {
                name: alerted,
                kind: crate::alert::AlertKind::LaunchFailed,
            }) if alerted == name
        )
    })
}

async fn started(ports: &FakePorts, specs: &[entities::AppSpec]) -> Supervisor {
    let mut supervisor = supervisor();
    crate::start::start_apps(
        &mut supervisor.table,
        specs,
        crate::ports_test_helpers::LOGS_DIR,
        &[],
        ports,
    )
    .await;
    supervisor
}

#[tokio::test]
async fn a_restart_that_cannot_launch_backs_off_like_an_instant_crash() {
    let ports = FakePorts::new(1000);
    let mut supervisor = started(&ports, &[spec("api")]).await;
    ports.fail_spawn_for("api");
    let mut effects = Vec::new();
    supervisor
        .table
        .find_by_name_mut("api")
        .expect("api")
        .runtime
        .mark_exited(ProcessStatus::Stopped);

    supervisor.restart_now("api", &ports, &mut effects).await;

    assert_eq!(
        queued_restart(&effects, "api"),
        Some(250),
        "got: {effects:?}"
    );
    assert!(alerts_launch_failure(&effects, "api"), "got: {effects:?}");
    let runtime = &supervisor.table.find_by_name("api").expect("api").runtime;
    assert_eq!(runtime.unstable_restarts, 1);
    assert_eq!(runtime.restart_due_at_ms, Some(1250));
}

#[tokio::test]
async fn launch_failures_trip_the_breaker_into_errored() {
    let ports = FakePorts::new(1000);
    let mut supervisor = started(&ports, &[spec("api")]).await;
    ports.fail_spawn_for("api");
    let record = supervisor.table.find_by_name_mut("api").expect("api");
    record.runtime.mark_exited(ProcessStatus::Stopped);
    record.runtime.unstable_restarts = 1;
    let mut effects = Vec::new();

    supervisor.restart_now("api", &ports, &mut effects).await;

    assert_eq!(queued_restart(&effects, "api"), None, "got: {effects:?}");
    assert_eq!(status_of(&supervisor, "api"), ProcessStatus::Errored);
}

#[tokio::test]
async fn a_restart_refused_before_any_launch_leaves_the_running_service_alone() {
    let ports = FakePorts::new(1000);
    let mut supervisor = started(&ports, &[spec("api")]).await;
    ports.fail_signal_for(100);
    let mut effects = Vec::new();

    supervisor.restart_now("api", &ports, &mut effects).await;

    assert_eq!(queued_restart(&effects, "api"), None, "got: {effects:?}");
    assert!(alerts_launch_failure(&effects, "api"), "got: {effects:?}");
    assert_eq!(status_of(&supervisor, "api"), ProcessStatus::Online);
}

#[tokio::test]
async fn a_waiter_that_cannot_launch_retries_and_then_releases_its_own_waiters() {
    let ports = FakePorts::new(1000);
    let specs = [
        crate::ports_test_helpers::spec_probed("db"),
        crate::ports_test_helpers::spec_with_deps("web", &["db"]),
        crate::ports_test_helpers::spec_with_deps("api", &["web"]),
    ];
    let mut supervisor = supervisor();
    let report = crate::start::start_apps(
        &mut supervisor.table,
        &specs,
        crate::ports_test_helpers::LOGS_DIR,
        &[],
        &ports,
    )
    .await;
    let mut effects = Vec::new();
    supervisor.watch_all(&report.outcomes, &mut effects);
    supervisor.register_waiters(report.pending);
    let generation = effects
        .iter()
        .find_map(|candidate| {
            if let SupervisionEffect::AwaitReady { generation, .. } = candidate {
                Some(*generation)
            } else {
                None
            }
        })
        .expect("db should await readiness");
    ports.fail_spawn_for("web");

    let after_ready = supervisor.on_ready("db", generation, &ports).await;

    assert_eq!(
        queued_restart(&after_ready, "web"),
        Some(250),
        "got: {after_ready:?}"
    );
    assert_eq!(status_of(&supervisor, "api"), ProcessStatus::Stopped);
    ports.heal_spawn_for("web");
    supervisor.on_restart("web", &ports).await;
    assert_eq!(status_of(&supervisor, "web"), ProcessStatus::Online);
    assert_eq!(status_of(&supervisor, "api"), ProcessStatus::Online);
}

#[tokio::test]
async fn a_service_that_cannot_respawn_after_a_takeover_backs_off() {
    let ports = FakePorts::new(1000);
    let mut runtime = entities::ProcessRuntime::new(1, "api".to_string(), 0);
    runtime.mark_launched(77, 500);
    runtime.mark_online();
    ports.seed_stored(vec![ProcessRecord {
        spec: spec("api"),
        runtime,
    }]);
    ports.fail_spawn_for("api");
    let mut supervisor = supervisor();

    let effects = supervisor
        .resurrect_saved(&ports)
        .await
        .expect("the takeover should hold");

    assert_eq!(
        queued_restart(&effects, "api"),
        Some(250),
        "got: {effects:?}"
    );
    assert!(alerts_launch_failure(&effects, "api"), "got: {effects:?}");
}

#[tokio::test]
async fn a_takeover_rearms_every_schedule_that_was_armed() {
    let ports = FakePorts::new(1000);
    let mut runtime = entities::ProcessRuntime::new(1, "job".to_string(), 0);
    runtime.arm_schedule();
    ports.seed_stored(vec![ProcessRecord {
        spec: entities::AppSpec {
            autorestart: false,
            schedule: Some("0 * * * *".to_string()),
            ..spec("job")
        },
        runtime,
    }]);
    let mut supervisor = supervisor();

    let effects = supervisor
        .resurrect_saved(&ports)
        .await
        .expect("the takeover should hold");

    assert!(
        effects.iter().any(
            |effect| matches!(effect, SupervisionEffect::ArmTimer { name, .. } if name == "job")
        ),
        "got: {effects:?}"
    );
}

fn armed_at(effects: &[SupervisionEffect], app: &str) -> Option<u64> {
    effects.iter().find_map(|effect| {
        let SupervisionEffect::ArmTimer { name, fire_at_ms } = effect else {
            return None;
        };
        (name == app).then_some(*fire_at_ms)
    })
}

#[tokio::test]
async fn a_clock_turned_back_after_a_fire_never_arms_an_earlier_cycle() {
    let ports = FakePorts::new(1000);
    let mut runtime = entities::ProcessRuntime::new(1, "job".to_string(), 0);
    runtime.arm_schedule();
    ports.seed_stored(vec![ProcessRecord {
        spec: entities::AppSpec {
            autorestart: false,
            schedule: Some("0 * * * *".to_string()),
            ..spec("job")
        },
        runtime,
    }]);
    let mut supervisor = supervisor();
    let taken_over = supervisor.resurrect_saved(&ports).await.expect("takeover");
    let first = armed_at(&taken_over, "job").expect("armed after the takeover");
    ports.advance_to(1000);
    let fired = supervisor.on_fire("job", first, &ports).await;
    let next = armed_at(&fired, "job").expect("re-armed after the fire");
    assert!(next > first, "armed {next}, already fired {first}");
}
