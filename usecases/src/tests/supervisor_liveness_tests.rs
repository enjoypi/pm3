use entities::{ProcessStatus, ReadyProbe};

use super::*;
use crate::{
    SupervisionEffect,
    ports::Readiness,
    ports_test_helpers::{FakePorts, LOGS_DIR, sample_liveness, spec, status_of, supervisor},
    start::start_apps,
};

const INTERVAL_MS: u64 = 30000;
const THRESHOLD: u32 = 2;

async fn start_watched(supervisor: &mut Supervisor, ports: &FakePorts, name: &str) {
    let mut candidate = spec(name);
    candidate.liveness_probe = Some(ReadyProbe::Tcp {
        host: "127.0.0.1".to_string(),
        port: 8080,
    });
    start_apps(&mut supervisor.table, &[candidate], LOGS_DIR, &[], ports).await;
    let record = supervisor
        .table
        .find_by_name_mut(name)
        .expect("record present");
    record.runtime.mark_online();
}

fn failures_of(supervisor: &Supervisor, name: &str) -> u32 {
    supervisor
        .table
        .find_by_name(name)
        .expect("record present")
        .runtime
        .liveness_failures
}

#[tokio::test]
async fn a_sample_arms_the_following_one() {
    let ports = FakePorts::new(1000);
    let mut supervisor = supervisor();

    let effects = sample_liveness(&mut supervisor, INTERVAL_MS, THRESHOLD, &ports).await;

    assert_eq!(
        effects,
        vec![SupervisionEffect::ScheduleLivenessSample {
            delay_ms: INTERVAL_MS,
        }],
        "an empty table must still keep the beat"
    );
}

#[tokio::test]
async fn a_passing_probe_leaves_the_service_alone() {
    let ports = FakePorts::new(1000);
    let mut supervisor = supervisor();
    start_watched(&mut supervisor, &ports, "api").await;

    sample_liveness(&mut supervisor, INTERVAL_MS, THRESHOLD, &ports).await;

    assert_eq!(status_of(&supervisor, "api"), ProcessStatus::Online);
    assert_eq!(failures_of(&supervisor, "api"), 0);
}

#[tokio::test]
async fn a_single_failure_only_counts() {
    let ports = FakePorts::new(1000);
    let mut supervisor = supervisor();
    start_watched(&mut supervisor, &ports, "api").await;
    ports.break_liveness();

    sample_liveness(&mut supervisor, INTERVAL_MS, THRESHOLD, &ports).await;

    assert_eq!(status_of(&supervisor, "api"), ProcessStatus::Online);
    assert_eq!(failures_of(&supervisor, "api"), 1);
}

#[tokio::test]
async fn the_threshold_takes_the_service_down() {
    let ports = FakePorts::new(1000);
    let mut supervisor = supervisor();
    start_watched(&mut supervisor, &ports, "api").await;
    ports.break_liveness();

    sample_liveness(&mut supervisor, INTERVAL_MS, THRESHOLD, &ports).await;
    sample_liveness(&mut supervisor, INTERVAL_MS, THRESHOLD, &ports).await;

    assert_eq!(status_of(&supervisor, "api"), ProcessStatus::Stopping);
    assert_eq!(ports.terminated(), vec![100]);
}

#[tokio::test]
async fn a_liveness_restart_answers_to_the_breaker() {
    let ports = FakePorts::new(1000);
    let mut supervisor = supervisor();
    start_watched(&mut supervisor, &ports, "api").await;
    ports.break_liveness();

    sample_liveness(&mut supervisor, INTERVAL_MS, 1, &ports).await;

    let record = supervisor
        .table
        .find_by_name("api")
        .expect("record present");
    assert!(
        record.runtime.supervised_restart,
        "the breaker must judge a probe-driven restart"
    );
}

#[tokio::test]
async fn a_recovering_probe_clears_the_tally() {
    let ports = FakePorts::new(1000);
    let mut supervisor = supervisor();
    start_watched(&mut supervisor, &ports, "api").await;
    ports.break_liveness();
    sample_liveness(&mut supervisor, INTERVAL_MS, THRESHOLD, &ports).await;
    assert_eq!(failures_of(&supervisor, "api"), 1);

    let healthy = FakePorts::new(1000);
    sample_liveness(&mut supervisor, INTERVAL_MS, THRESHOLD, &healthy).await;

    assert_eq!(failures_of(&supervisor, "api"), 0);
    assert_eq!(status_of(&supervisor, "api"), ProcessStatus::Online);
}

#[tokio::test]
async fn a_service_without_a_probe_is_never_sampled() {
    let ports = FakePorts::new(1000);
    let mut supervisor = supervisor();
    start_apps(
        &mut supervisor.table,
        &[spec("plain")],
        LOGS_DIR,
        &[],
        &ports,
    )
    .await;
    let record = supervisor
        .table
        .find_by_name_mut("plain")
        .expect("record present");
    record.runtime.mark_online();
    ports.break_liveness();

    sample_liveness(&mut supervisor, INTERVAL_MS, THRESHOLD, &ports).await;

    assert_eq!(status_of(&supervisor, "plain"), ProcessStatus::Online);
}

#[tokio::test]
async fn a_sample_clears_the_unstable_tally_of_a_service_that_has_stayed_up() {
    let ports = FakePorts::new(1000);
    let mut supervisor = supervisor();
    start_watched(&mut supervisor, &ports, "api").await;
    supervisor
        .table
        .find_by_name_mut("api")
        .expect("record present")
        .runtime
        .unstable_restarts = 17;

    let settled = FakePorts::new(1000 + 5000);
    sample_liveness(&mut supervisor, INTERVAL_MS, THRESHOLD, &settled).await;

    let record = supervisor
        .table
        .find_by_name("api")
        .expect("record present");
    assert_eq!(
        record.runtime.unstable_restarts, 0,
        "a service healthy past its min uptime is no longer flapping"
    );
    assert_eq!(
        settled.save_count(),
        1,
        "the cleared tally must reach the dump"
    );
}

#[tokio::test]
async fn a_sample_that_settles_nothing_writes_no_dump() {
    let ports = FakePorts::new(1000);
    let mut supervisor = supervisor();
    start_watched(&mut supervisor, &ports, "api").await;
    let quiet = FakePorts::new(1000 + 5000);

    sample_liveness(&mut supervisor, INTERVAL_MS, THRESHOLD, &quiet).await;

    assert_eq!(
        quiet.save_count(),
        0,
        "an idle tick must not churn the dump"
    );
}

#[tokio::test]
async fn a_failure_to_persist_a_cleared_tally_still_leaves_it_cleared() {
    let ports = FakePorts::new(1000);
    let mut supervisor = supervisor();
    start_watched(&mut supervisor, &ports, "api").await;
    supervisor
        .table
        .find_by_name_mut("api")
        .expect("record present")
        .runtime
        .unstable_restarts = 17;

    let stuck = FakePorts::new(1000 + 5000);
    stuck.fail_save();
    sample_liveness(&mut supervisor, INTERVAL_MS, THRESHOLD, &stuck).await;

    let record = supervisor
        .table
        .find_by_name("api")
        .expect("record present");
    assert_eq!(record.runtime.unstable_restarts, 0);
}

fn probe_of(effects: &[SupervisionEffect]) -> (String, u64) {
    effects
        .iter()
        .find_map(|effect| {
            if let SupervisionEffect::ProbeLiveness {
                name, generation, ..
            } = effect
            {
                Some((name.clone(), *generation))
            } else {
                None
            }
        })
        .expect("a watched service should be probed")
}

#[tokio::test]
async fn a_sample_only_asks_for_probes_instead_of_running_them() {
    let ports = FakePorts::new(1000);
    let mut supervisor = supervisor();
    start_watched(&mut supervisor, &ports, "api").await;
    ports.break_liveness();

    let effects = supervisor.on_liveness_sample(INTERVAL_MS, &ports).await;

    assert_eq!(probe_of(&effects).0, "api");
    assert_eq!(failures_of(&supervisor, "api"), 0);
}

#[tokio::test]
async fn a_verdict_for_an_older_launch_is_dropped() {
    let ports = FakePorts::new(1000);
    let mut supervisor = supervisor();
    start_watched(&mut supervisor, &ports, "api").await;
    let effects = supervisor.on_liveness_sample(INTERVAL_MS, &ports).await;
    let (name, generation) = probe_of(&effects);
    supervisor.timers.bump(&name);

    let dropped = supervisor
        .on_liveness_checked(&name, generation, &Readiness::Pending, 1, &ports)
        .await;

    assert_eq!(dropped, []);
    assert_eq!(status_of(&supervisor, "api"), ProcessStatus::Online);
}

#[tokio::test]
async fn a_verdict_for_a_service_no_longer_online_is_dropped() {
    let ports = FakePorts::new(1000);
    let mut supervisor = supervisor();
    start_watched(&mut supervisor, &ports, "api").await;
    let effects = supervisor.on_liveness_sample(INTERVAL_MS, &ports).await;
    let (name, generation) = probe_of(&effects);
    supervisor
        .table
        .find_by_name_mut("api")
        .expect("record present")
        .runtime
        .mark_stopping();

    let dropped = supervisor
        .on_liveness_checked(&name, generation, &Readiness::Pending, 1, &ports)
        .await;

    assert_eq!(dropped, []);
    assert_eq!(failures_of(&supervisor, "api"), 0);
}

#[tokio::test]
async fn a_liveness_restart_is_a_trace_of_its_own() {
    let log = test_trace::SpanLog::start();
    let ports = FakePorts::new(1000);
    let mut supervisor = supervisor();
    start_watched(&mut supervisor, &ports, "api").await;
    ports.break_liveness();

    sample_liveness(&mut supervisor, INTERVAL_MS, 1, &ports).await;

    let span = log.named("pm3.app.liveness_restart");
    assert_eq!(span.field("pm3.app.name"), Some("api"));
}
