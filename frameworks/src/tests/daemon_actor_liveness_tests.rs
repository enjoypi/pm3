use super::*;
use crate::platform::{SHELL, SHELL_FLAG};

#[tokio::test]
async fn a_liveness_sample_arms_the_following_one() {
    let mut harness = harness();
    start_one(&mut harness, "web", SLEEPER).await;

    harness.daemon.on_liveness_sample().await;

    let event = next_event(&mut harness.events).await;
    assert!(
        matches!(event, DaemonEvent::SampleLiveness),
        "the liveness sampler must keep itself running, got: {event:?}"
    );
    harness.daemon.apply(event).await;
}

#[tokio::test]
async fn a_liveness_probe_runs_off_the_actor_and_reports_back() {
    let mut harness = harness();
    let cwd = workspace_of(&harness);
    let fields = format!(
        "script: '{SHELL}'\ncwd: '{cwd}'\nliveness_tcp: \"127.0.0.1:1\"\nargs:\n  - \"{SHELL_FLAG}\"\n  - '{SLEEPER}'\n"
    );
    write_both(&harness, "web", &fields);
    harness
        .daemon
        .handle(adapters::SupervisionRequest::Start {
            services: vec!["web".to_string()],
        })
        .await
        .expect("should start");

    harness.daemon.on_liveness_sample().await;

    let checked = loop {
        let event = next_event(&mut harness.events).await;
        if matches!(event, DaemonEvent::LivenessChecked { .. }) {
            break event;
        }
    };
    harness.daemon.apply(checked).await;
    harness
        .daemon
        .handle(adapters::SupervisionRequest::StopAll)
        .await
        .ok();
}
