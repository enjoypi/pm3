use adapters::{SupervisionReply, SupervisionRequest};

use super::{test_helpers::*, *};

fn start_request(name: &str) -> SupervisionRequest {
    SupervisionRequest::Start {
        services: vec![name.to_string()],
    }
}

async fn apply_until_resolved(harness: &mut Harness) {
    loop {
        let event = next_event(&mut harness.events).await;
        let resolved = matches!(event, DaemonEvent::Resolved { .. });
        harness.daemon.apply(event).await;
        if resolved {
            return;
        }
    }
}

#[tokio::test]
async fn a_start_is_answered_once_its_declarations_are_resolved() {
    let mut harness = harness();
    apps_file(&harness, "web", SLEEPER);
    let (start, mut started) = command(start_request("web"));

    harness.daemon.apply(DaemonEvent::Command(start)).await;

    assert!(
        started.try_recv().is_err(),
        "the reply must wait for the resolution"
    );
    let resolved = next_event(&mut harness.events).await;
    assert!(
        matches!(resolved, DaemonEvent::Resolved { .. }),
        "got: {resolved:?}"
    );
    harness.daemon.apply(resolved).await;
    let reply = started.await.expect("should answer").expect("should start");
    assert!(
        matches!(reply, SupervisionReply::Started { .. }),
        "got: {reply:?}"
    );
    harness
        .daemon
        .handle(SupervisionRequest::StopAll)
        .await
        .ok();
}

#[tokio::test]
async fn a_later_command_for_the_same_service_waits_its_turn() {
    let mut harness = harness();
    apps_file(&harness, "web", SLEEPER);
    let (start, mut started) = command(start_request("web"));
    let (stop, mut stopped) = command(SupervisionRequest::Stop(selector("web")));
    let (again, mut restarted) = command(start_request("web"));

    harness.daemon.apply(DaemonEvent::Command(start)).await;
    harness.daemon.apply(DaemonEvent::Command(stop)).await;
    harness.daemon.apply(DaemonEvent::Command(again)).await;

    assert!(
        stopped.try_recv().is_err(),
        "the stop must not overtake the start"
    );
    let resolved = next_event(&mut harness.events).await;
    harness.daemon.apply(resolved).await;
    assert!(started.try_recv().is_ok_and(|outcome| outcome.is_ok()));
    let stop_reply = stopped
        .try_recv()
        .expect("the stop runs right after the start");
    assert!(stop_reply.is_ok(), "got: {stop_reply:?}");
    assert!(
        restarted.try_recv().is_err(),
        "the second start resolves on its own"
    );
    apply_until_resolved(&mut harness).await;
    assert!(restarted.try_recv().is_ok_and(|outcome| outcome.is_ok()));
    harness
        .daemon
        .handle(SupervisionRequest::StopAll)
        .await
        .ok();
}

#[tokio::test]
async fn an_unrelated_command_is_not_held_up_by_a_resolution() {
    let mut harness = harness();
    apps_file(&harness, "web", SLEEPER);
    let (start, _started) = command(start_request("web"));
    let (list, mut listed) = command(SupervisionRequest::List);

    harness.daemon.apply(DaemonEvent::Command(start)).await;
    harness.daemon.apply(DaemonEvent::Command(list)).await;

    assert!(listed.try_recv().is_ok_and(|outcome| outcome.is_ok()));
    let resolved = next_event(&mut harness.events).await;
    harness.daemon.apply(resolved).await;
    harness
        .daemon
        .handle(SupervisionRequest::StopAll)
        .await
        .ok();
}

#[tokio::test]
async fn a_command_queued_behind_a_parked_one_keeps_its_place() {
    let mut harness = harness();
    apps_file(&harness, "web", SLEEPER);
    apps_file(&harness, "api", SLEEPER);
    harness
        .daemon
        .handle(start_request("api"))
        .await
        .expect("api should start");
    let (start, _started) = command(start_request("web"));
    let (both, mut started_both) = command(SupervisionRequest::Start {
        services: vec!["web".to_string(), "api".to_string()],
    });
    let (stop, mut stopped) = command(SupervisionRequest::Stop(selector("api")));
    let (describe, mut described) = command(SupervisionRequest::Describe(selector("db")));

    for queued in [start, both, stop, describe] {
        harness.daemon.apply(DaemonEvent::Command(queued)).await;
    }

    assert!(
        stopped.try_recv().is_err(),
        "the stop must wait behind the parked start"
    );
    assert!(described.try_recv().is_ok_and(|outcome| outcome.is_err()));
    apply_until_resolved(&mut harness).await;
    assert!(
        started_both.try_recv().is_err(),
        "the parked start resolves on its own"
    );
    apply_until_resolved(&mut harness).await;
    assert!(started_both.try_recv().is_ok_and(|outcome| outcome.is_ok()));
    assert!(stopped.try_recv().is_ok_and(|outcome| outcome.is_ok()));
    harness
        .daemon
        .handle(SupervisionRequest::StopAll)
        .await
        .ok();
}
