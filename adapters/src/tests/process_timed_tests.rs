#![cfg(unix)]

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
