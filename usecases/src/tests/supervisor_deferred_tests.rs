use entities::{AppSpec, ProcessStatus};

use super::*;
use crate::{
    SupervisionRequest,
    fingerprint::render_identity,
    ports::Fingerprinter,
    ports_test_helpers::{
        DeclaredResolver, FILE_DIGEST_PREFIX, FakePorts, live_token, spec_probed, spec_with_deps,
        status_of, supervisor,
    },
    record::ProcessRecord,
};

fn declared() -> DeclaredResolver {
    DeclaredResolver(vec![spec_probed("db"), spec_with_deps("web", &["db"])])
}

async fn start(
    supervisor: &mut Supervisor,
    ports: &FakePorts,
    names: &[&str],
) -> Vec<SupervisionEffect> {
    let (outcome, effects) = supervisor
        .handle(
            SupervisionRequest::Start {
                services: names.iter().map(|name| (*name).to_string()).collect(),
            },
            &declared(),
            ports,
        )
        .await;
    assert!(outcome.is_ok(), "got: {outcome:?}");
    effects
}

fn ready_generation(effects: &[SupervisionEffect], name: &str) -> u64 {
    effects
        .iter()
        .find_map(|candidate| {
            let SupervisionEffect::AwaitReady {
                name: probed,
                generation,
                ..
            } = candidate
            else {
                return None;
            };
            (probed == name).then_some(*generation)
        })
        .expect("the service should await readiness")
}

#[tokio::test]
async fn a_later_batch_waits_for_a_dependency_still_probing() {
    let ports = FakePorts::new(0);
    let mut supervisor = supervisor();
    let generation = ready_generation(&start(&mut supervisor, &ports, &["db"]).await, "db");

    start(&mut supervisor, &ports, &["web"]).await;

    assert_eq!(status_of(&supervisor, "web"), ProcessStatus::Stopped);
    supervisor.on_ready("db", generation, &ports).await;
    assert_eq!(status_of(&supervisor, "web"), ProcessStatus::Online);
}

#[tokio::test]
async fn starting_a_deferred_service_again_launches_it_once() {
    let ports = FakePorts::new(0);
    let mut supervisor = supervisor();
    let generation = ready_generation(&start(&mut supervisor, &ports, &["db"]).await, "db");
    start(&mut supervisor, &ports, &["web"]).await;

    start(&mut supervisor, &ports, &["web"]).await;

    assert_eq!(supervisor.waiters.get("db"), Some(&vec!["web".to_string()]));
    supervisor.on_ready("db", generation, &ports).await;
    let web_spawns = ports
        .spawned_names()
        .iter()
        .filter(|name| *name == "web")
        .count();
    assert_eq!(web_spawns, 1);
}

fn survivor(ports: &FakePorts, spec: AppSpec, pid: u32, status: ProcessStatus) -> ProcessRecord {
    let mut runtime = entities::ProcessRuntime::new(0, spec.name.clone(), 0);
    runtime.mark_launched(pid, 0);
    runtime.status = status;
    runtime.identity = Some(entities::ProcessIdentity {
        token: live_token(pid),
        launch_digest: ports.digest(&render_identity(&spec)),
        binary_digest: format!("{FILE_DIGEST_PREFIX}{}", spec.script),
    });
    ports.seed_live(pid, &live_token(pid));
    ProcessRecord { spec, runtime }
}

#[tokio::test]
async fn a_takeover_respawns_a_dependent_only_after_its_dependency_is_ready() {
    let ports = FakePorts::new(0);
    let task = AppSpec {
        autorestart: false,
        schedule: Some("0 * * * *".to_string()),
        ..spec_with_deps("job", &["db"])
    };
    let mut stale_task = ProcessRecord {
        spec: task,
        runtime: entities::ProcessRuntime::new(0, "job".to_string(), 0),
    };
    stale_task.runtime.mark_launched(8, 0);
    stale_task.runtime.mark_online();
    ports.seed_stored(vec![
        survivor(&ports, spec_probed("db"), 7, ProcessStatus::Launching),
        stale_task,
    ]);
    let mut supervisor = supervisor();

    let effects = supervisor
        .resurrect_saved(&ports)
        .await
        .expect("the takeover should hold");

    assert!(!ports.spawned_names().iter().any(|name| name == "job"));
    supervisor
        .on_ready("db", ready_generation(&effects, "db"), &ports)
        .await;
    assert!(
        ports.spawned_names().iter().any(|name| name == "job"),
        "a task that was running when the daemon left must run again, not just be armed"
    );
}

#[tokio::test]
async fn a_cancelled_takeover_waiter_forgets_how_it_was_to_be_launched() {
    let ports = FakePorts::new(0);
    let mut stale = ProcessRecord {
        spec: spec_with_deps("web", &["db"]),
        runtime: entities::ProcessRuntime::new(0, "web".to_string(), 0),
    };
    stale.runtime.mark_launched(8, 0);
    stale.runtime.mark_online();
    ports.seed_stored(vec![
        survivor(&ports, spec_probed("db"), 7, ProcessStatus::Launching),
        stale,
    ]);
    let mut supervisor = supervisor();
    supervisor
        .resurrect_saved(&ports)
        .await
        .expect("the takeover should hold");
    assert!(supervisor.fire_on_release.contains("web"));

    let mut effects = Vec::new();
    supervisor.cancel_ready("web", &mut effects);

    assert!(!supervisor.fire_on_release.contains("web"));
    assert_eq!(status_of(&supervisor, "web"), ProcessStatus::Stopped);
}
