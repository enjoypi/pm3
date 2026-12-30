use adapters::{SupervisionReply, SupervisionRequest};

use super::*;
use crate::{
    daemon::actor::{shared::*, test_helpers::*},
    telemetry::test_helpers::Recording,
};

const PERIOD: Duration = Duration::from_millis(20);
const SURVEYS: usize = 2;

async fn listed(harness: &mut Harness) -> Vec<ProcessView> {
    let reply = harness.daemon.handle(SupervisionRequest::List).await;
    let Ok(SupervisionReply::Listed(views)) = reply else {
        panic!("should list: {reply:?}");
    };
    views
}

#[tokio::test]
async fn the_actor_answers_a_survey_without_sampling() {
    let mut harness = harness();
    start_one(&mut harness, "web", SLEEPER).await;
    let (reply, answer) = oneshot::channel();

    harness.daemon.apply(DaemonEvent::Survey(reply)).await;

    let views = answer.await.expect("should answer");
    let [view] = views.as_slice() else {
        panic!("one app is listed: {views:?}");
    };
    assert_eq!(view.name, "web");
    assert_eq!(
        view.rss_kib, None,
        "ps may hang, so the actor never waits for it"
    );
}

#[tokio::test]
async fn a_survey_nobody_waits_for_is_dropped() {
    let mut harness = harness();
    let (reply, answer) = oneshot::channel();
    drop(answer);

    harness.daemon.apply(DaemonEvent::Survey(reply)).await;

    assert_eq!(listed(&mut harness).await, []);
}

#[tokio::test]
async fn surveys_go_on_until_the_daemon_is_gone() {
    let recording = Recording::start();
    let mut harness = harness();
    start_one(&mut harness, "web", SLEEPER).await;
    let (events, mut asked) = mpsc::channel(CHANNEL_DEPTH);
    let survey = tokio::spawn(survey_every(PERIOD, events, Arc::clone(&harness.ports)));

    for _turn in 0..SURVEYS {
        let event = next_event(&mut asked).await;
        assert!(matches!(event, DaemonEvent::Survey(_)), "got: {event:?}");
        harness.daemon.apply(event).await;
    }
    drop(next_event(&mut asked).await);

    tokio::time::timeout(EVENT_BUDGET, survey)
        .await
        .expect("the survey should end")
        .expect("the survey should not panic");
    let collector = recording.finish();
    let memory = collector.find_metric(|metric| metric.name == "pm3.app.memory.usage");
    assert!(
        format!("{memory:?}").contains("web"),
        "a running app is sampled: {memory:?}"
    );
}
