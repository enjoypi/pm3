#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;

use adapters::{Pm3Roots, resolve_paths};

use super::*;

#[test]
fn the_first_daemon_holds_the_instance() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("pm3.daemon.lock");
    let held = claim_instance(&path).expect("lock the instance");
    assert!(held.is_some());
}

#[test]
fn a_second_daemon_cannot_hold_the_instance() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("pm3.daemon.lock");
    let _first = claim_instance(&path).expect("lock the instance");
    let second = claim_instance(&path).expect("ask for the instance");
    assert!(second.is_none(), "two supervisors would share one dump");
}

#[test]
fn a_released_instance_can_be_claimed_again() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("pm3.daemon.lock");
    drop(claim_instance(&path).expect("lock the instance"));
    let again = claim_instance(&path).expect("ask for the instance");
    assert!(again.is_some());
}

#[test]
fn a_missing_runtime_directory_cannot_hold_the_instance() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("absent").join("pm3.daemon.lock");
    let err = claim_instance(&path).expect_err("refuse the lock");
    assert!(err.to_string().contains("pm3.daemon.lock"), "got: {err}");
}

#[cfg(unix)]
#[test]
fn the_instance_lock_survives_runtime_directory_sweeps() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("pm3.daemon.lock");
    let _held = claim_instance(&path).expect("lock the instance");
    let mode = std::fs::metadata(&path)
        .expect("stat the lock")
        .permissions()
        .mode();
    assert_eq!(mode & 0o7777, adapters::SWEEP_PROOF_FILE);
}

#[tokio::test]
async fn runtime_files_another_daemon_wrote_are_left_in_place() {
    let dir = tempfile::tempdir().expect("temp dir");
    let paths = resolve_paths(Pm3Roots::single(dir.path()));
    std::fs::write(&paths.pid_file, "1").expect("write a foreign pid");
    std::fs::write(&paths.socket, "").expect("write a foreign socket");
    clear_own_runtime_files(&paths).await;
    assert!(paths.pid_file.exists() && paths.socket.exists());
}

#[tokio::test]
async fn runtime_files_this_daemon_wrote_are_removed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let paths = resolve_paths(Pm3Roots::single(dir.path()));
    std::fs::write(&paths.pid_file, std::process::id().to_string()).expect("write our pid");
    std::fs::write(&paths.socket, "").expect("write our socket");
    clear_own_runtime_files(&paths).await;
    assert!(!paths.pid_file.exists() && !paths.socket.exists());
}
