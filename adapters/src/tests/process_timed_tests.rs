#![cfg(unix)]

use test_trace::{SeenSpan, SpanLog};
use tokio::process::Command;

use super::*;

#[tokio::test]
async fn a_finished_command_reports_its_output() {
    let outcome = capture_timed(Command::new("/usr/bin/true"), 5000)
        .await
        .outcome;
    let CommandOutcome::Finished(output) = outcome else {
        panic!("true should finish: {outcome:?}")
    };
    assert!(output.status.success());
}

#[tokio::test]
async fn a_missing_program_reports_a_spawn_failure() {
    let outcome = capture_timed(Command::new("/nonexistent/pm3-timed"), 5000)
        .await
        .outcome;
    assert!(
        matches!(outcome, CommandOutcome::SpawnFailed(_)),
        "got: {outcome:?}"
    );
}

#[tokio::test]
async fn a_command_past_its_budget_reports_a_stall() {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", "exec sleep 30"]);
    let outcome = capture_timed(command, 50).await.outcome;
    assert!(
        matches!(outcome, CommandOutcome::Stalled),
        "got: {outcome:?}"
    );
}

fn still_running(pid: &str) -> bool {
    std::process::Command::new("/bin/kill")
        .args(["-0", pid])
        .status()
        .expect("run kill")
        .success()
}

#[tokio::test]
async fn a_stalled_command_takes_its_whole_process_group_down() {
    let dir = tempfile::tempdir().expect("temp dir");
    let pid_file = dir.path().join("grandchild.pid");
    let mut command = Command::new("/bin/sh");
    command.args([
        "-c",
        &format!("sleep 30 & echo $! > '{}'; wait", pid_file.display()),
    ]);
    let outcome = capture_timed(command, 300).await.outcome;
    assert!(
        matches!(outcome, CommandOutcome::Stalled),
        "got: {outcome:?}"
    );
    let pid = std::fs::read_to_string(&pid_file).expect("read the grandchild pid");
    let pid = pid.trim();
    let gone = poll_until(5000, Duration::from_millis(20), || async {
        if still_running(pid) {
            ControlFlow::Continue(false)
        } else {
            ControlFlow::Break(true)
        }
    })
    .await;
    assert!(gone, "the grandchild {pid} outlived the stalled command");
}

const CLIENT: &str = "pm3.command_line";

async fn traced(command: Command, timeout_ms: u64) -> SeenSpan {
    let log = SpanLog::start();
    let caller = tracing::info_span!("caller");
    capture_traced(command, timeout_ms).instrument(caller).await;
    log.named(CLIENT)
}

fn shell(script: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", script]);
    command
}

#[tokio::test]
async fn a_traced_command_is_a_client_span_under_its_caller() {
    let span = traced(shell("exit 0"), 5000).await;
    assert_eq!(span.parent, Some("caller"));
    assert_eq!(span.field("otel.kind"), Some("client"));
    assert_eq!(span.field("otel.name"), Some("sh"));
    assert_eq!(span.field("process.executable.name"), Some("sh"));
    assert_eq!(span.field("process.executable.path"), Some("/bin/sh"));
    assert_eq!(span.field("process.exit.code"), Some("0"));
    assert!(span.field("process.pid").is_some(), "got: {span:?}");
    assert_eq!(span.field("otel.status_code"), None);
    assert!(
        !format!("{span:?}").contains("exit 0"),
        "the arguments may hold secrets: {span:?}"
    );
}

#[tokio::test]
async fn a_traced_command_that_fails_names_its_exit_code() {
    let span = traced(shell("exit 3"), 5000).await;
    assert_eq!(span.field("process.exit.code"), Some("3"));
    assert_eq!(span.field("otel.status_code"), Some("ERROR"));
    assert_eq!(span.field("error.type"), Some("3"));
}

#[tokio::test]
async fn a_traced_command_without_an_exit_code_says_what_ended_it() {
    let killed = traced(shell("kill -9 $$"), 5000).await;
    assert_eq!(killed.field("process.exit.code"), None);
    assert_eq!(killed.field("error.type"), Some("signal"));
    let stalled = traced(shell("exec sleep 30"), 50).await;
    assert_eq!(stalled.field("process.exit.code"), None);
    assert_eq!(stalled.field("error.type"), Some("timeout"));
    let missing = traced(Command::new("pm3-is-not-installed"), 5000).await;
    assert_eq!(missing.field("process.pid"), None);
    assert_eq!(missing.field("process.executable.path"), None);
    assert_eq!(missing.field("error.type"), Some("std::io::Error"));
}

#[tokio::test]
async fn a_command_nobody_traces_gets_no_span() {
    let log = SpanLog::start();
    capture_traced(shell("exit 0"), 5000).await;
    assert!(log.spans().is_empty(), "got: {:?}", log.spans());
}
