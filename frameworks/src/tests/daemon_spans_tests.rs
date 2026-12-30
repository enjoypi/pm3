use adapters::{ExitOutcome, Readiness};
use test_trace::SpanLog;
use tokio::sync::oneshot;
use tracing::Instrument as _;

use super::*;
use crate::daemon::actor::test_helpers::*;

fn web() -> String {
    "web".to_string()
}

fn app_events() -> Vec<(DaemonEvent, &'static str)> {
    vec![
        (
            DaemonEvent::Exited {
                name: web(),
                generation: 1,
                outcome: ExitOutcome::Code(0),
            },
            "pm3.app.exit",
        ),
        (DaemonEvent::Restart { name: web() }, "pm3.app.restart"),
        (
            DaemonEvent::Fire {
                name: web(),
                fire_at_ms: 1,
            },
            "pm3.app.fire",
        ),
        (
            DaemonEvent::ForceKill {
                name: web(),
                generation: 1,
                pid: 1,
                token: None,
            },
            "pm3.app.force_kill",
        ),
        (
            DaemonEvent::Ready {
                name: web(),
                generation: 1,
            },
            "pm3.app.settle_ready",
        ),
        (
            DaemonEvent::ReadyTimeout {
                name: web(),
                generation: 1,
                reason: String::new(),
            },
            "pm3.app.settle_unready",
        ),
    ]
}

#[test]
fn what_the_daemon_does_to_an_app_starts_a_trace() {
    for (event, name) in app_events() {
        let log = SpanLog::start();
        let _caller = tracing::info_span!("caller").entered();
        drop(span_of(&event));
        let span = log.named(name);
        assert_eq!(span.parent, None, "{name}");
        assert_eq!(span.field("pm3.app.name"), Some("web"), "{name}");
    }
}

#[test]
fn the_daemon_traces_its_own_start_and_end() {
    let log = SpanLog::start();
    drop(span_of(&DaemonEvent::Shutdown));
    drop(resurrect_span());
    assert_eq!(log.named("pm3.daemon.shutdown").parent, None);
    assert_eq!(log.named("pm3.daemon.resurrect").parent, None);
}

#[test]
fn a_beat_is_not_traced() {
    let log = SpanLog::start();
    let (survey, _answer) = oneshot::channel();
    for event in [
        DaemonEvent::SampleMemory,
        DaemonEvent::SampleLiveness,
        DaemonEvent::RotateLogs,
        DaemonEvent::LivenessChecked {
            name: web(),
            generation: 1,
            verdict: Readiness::Ready,
        },
        DaemonEvent::Survey(survey),
    ] {
        assert!(span_of(&event).is_none(), "got: {event:?}");
    }
    assert!(log.spans().is_empty(), "got: {:?}", log.spans());
}

async fn answered(harness: &mut Harness, request: SupervisionRequest) -> bool {
    let caller = tracing::info_span!("caller");
    let (asked, answer) = caller.in_scope(|| command(request));
    let mut next = Some(DaemonEvent::Command(asked));
    let mut answer = std::pin::pin!(answer);
    loop {
        if let Some(event) = next.take() {
            harness.daemon.apply(event).await;
        }
        tokio::select! {
            biased;
            outcome = &mut answer => return outcome.expect("should answer").is_ok(),
            event = next_event(&mut harness.events) => next = Some(event),
        }
    }
}

#[tokio::test]
async fn a_command_is_traced_under_the_request_that_sent_it() {
    let log = SpanLog::start();
    let mut harness = harness();
    apps_file(&harness, "web", SLEEPER);
    let start = SupervisionRequest::Start {
        services: vec![web()],
    };

    assert!(answered(&mut harness, start).await);

    let span = log.named("pm3.command");
    assert_eq!(span.parent, Some("caller"));
    assert_eq!(span.field("pm3.operation.name"), Some("start"));
    assert_eq!(span.field("pm3.request.target"), Some("web"));
    assert_eq!(span.field("otel.status_code"), None);
    harness
        .daemon
        .handle(SupervisionRequest::StopAll)
        .await
        .ok();
}

#[tokio::test]
async fn a_refused_command_fails_its_span() {
    let log = SpanLog::start();
    let mut harness = harness();

    let stop = SupervisionRequest::Stop(selector("ghost"));
    assert!(!answered(&mut harness, stop).await);

    let span = log.named("pm3.command");
    assert_eq!(span.field("otel.status_code"), Some("ERROR"));
    assert_eq!(span.field("error.type"), Some("usecases::UsecaseError"));
}

#[tokio::test]
async fn an_action_of_the_daemon_runs_inside_its_span() {
    let log = SpanLog::start();
    let mut harness = harness();
    let inside = tracing::info_span!("elsewhere");

    harness
        .daemon
        .apply(DaemonEvent::Restart { name: web() })
        .instrument(inside)
        .await;

    assert_eq!(log.named("pm3.app.restart").parent, None);
}
