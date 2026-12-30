#![allow(
    clippy::tests_outside_test_module,
    reason = "integration tests in tests/ are inherently outside #[cfg(test)]"
)]

mod common;

#[cfg(unix)]
use std::path::{Path, PathBuf};

use self::common::{
    EXEC_SLEEPER, Home, SHELL, SHELL_FLAG, described_pid, home, pm3, process_is_alive,
    shutdown_daemon, stdout_of, wait_for_file,
};
#[cfg(unix)]
use self::common::{daemon_log, detach_daemon, stderr_of, wait_for_log, write_apps};

const SERVICE: &str = "keeper";

fn start_sleeper(home: &Home) -> u32 {
    common::start_ok(home, &common::sleeper_apps(home, SERVICE));
    wait_for_file(&home.root.join("pm3.pid"));
    described_pid(home, SERVICE)
}

#[cfg(unix)]
fn secrets(home: &Home) -> PathBuf {
    common::service_dir(home).join(format!("{SERVICE}.env"))
}

#[cfg(unix)]
fn retune(home: &Home) {
    std::fs::write(secrets(home), "TUNED=1\n").expect("write the service environment");
}

#[cfg(unix)]
fn revive_daemon(home: &Home) {
    let listed = pm3(home, &["list"]);
    assert!(listed.status.success(), "{}", stdout_of(&listed));
    wait_for_file(&home.root.join("pm3.pid"));
}

#[cfg(unix)]
fn script_at(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("service.sh");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write the service script");
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(&path, mode).expect("make the service script executable");
    path
}

#[cfg(unix)]
#[test]
fn an_unchanged_service_outlives_its_daemon_and_is_reclaimed_by_the_next() {
    let home = home();
    let pid = start_sleeper(&home);

    detach_daemon(&home);
    assert!(
        process_is_alive(pid),
        "the service should still run after the daemon left"
    );
    revive_daemon(&home);

    assert_eq!(
        described_pid(&home, SERVICE),
        pid,
        "the new daemon should reclaim the very same process"
    );
    let log = wait_for_log(
        &daemon_log(&home),
        "\"event_name\":\"pm3.resurrect.adopted\"",
    );
    assert!(
        log.contains(&format!("\"pm3.app.name\":\"{SERVICE}\"")),
        "got: {log}"
    );
    let listed = pm3(&home, &["list"]);
    assert!(
        stdout_of(&listed).contains("online"),
        "{}",
        stdout_of(&listed)
    );
    shutdown_daemon(&home);
}

#[cfg(unix)]
#[test]
fn a_service_whose_config_changed_is_replaced_by_the_new_daemon() {
    let home = home();
    let pid = start_sleeper(&home);

    detach_daemon(&home);
    retune(&home);
    revive_daemon(&home);

    assert_ne!(
        described_pid(&home, SERVICE),
        pid,
        "a retuned service must not be reclaimed"
    );
    let log = wait_for_log(
        &daemon_log(&home),
        "\"event_name\":\"pm3.resurrect.respawned\"",
    );
    assert!(log.contains("\"pm3.reason\":\"launch\""), "got: {log}");
    wait_for_log(
        &daemon_log(&home),
        "\"event_name\":\"pm3.resurrect.survivor_stopped\"",
    );
    assert!(
        !process_is_alive(pid),
        "the stale survivor must not outlive its replacement"
    );
    shutdown_daemon(&home);
}

#[cfg(unix)]
#[test]
fn a_survivor_the_new_daemon_cannot_read_is_stopped_instead_of_orphaned() {
    let home = home();
    let pid = start_sleeper(&home);

    detach_daemon(&home);
    std::fs::write(secrets(&home), "TUNED\n").expect("break the service environment");
    revive_daemon(&home);
    wait_for_log(
        &daemon_log(&home),
        "\"event_name\":\"pm3.resurrect.stranded\"",
    );

    assert!(
        !process_is_alive(pid),
        "an unmanageable survivor must not be left running behind pm3's back"
    );
    shutdown_daemon(&home);
}

#[cfg(unix)]
#[test]
fn a_service_whose_program_changed_is_restarted_by_the_new_daemon() {
    let home = home();
    let script = script_at(home.dir.path(), "while true; do sleep 1; done");
    let cwd = home.root.to_string_lossy();
    let apps = write_apps(
        &home,
        &format!(
            "apps:\n  - name: {SERVICE}\n    script: {}\n    cwd: '{cwd}'\n",
            script.display()
        ),
    );
    common::start_ok(&home, &apps);
    let pid = described_pid(&home, SERVICE);

    detach_daemon(&home);
    script_at(home.dir.path(), "while true; do sleep 2; done");
    revive_daemon(&home);

    assert_ne!(
        described_pid(&home, SERVICE),
        pid,
        "a replaced program must not be reclaimed"
    );
    let log = wait_for_log(&daemon_log(&home), "\"pm3.reason\":\"binary\"");
    assert!(
        log.contains("\"event_name\":\"pm3.resurrect.respawned\""),
        "got: {log}"
    );
    shutdown_daemon(&home);
}

#[test]
fn killing_the_daemon_with_its_services_leaves_nothing_running() {
    let home = home();
    let pid = start_sleeper(&home);

    let killed = pm3(&home, &["shutdown", "--with-services"]);
    assert!(killed.status.success(), "{}", stdout_of(&killed));
    assert!(
        stdout_of(&killed).contains(SERVICE),
        "{}",
        stdout_of(&killed)
    );

    common::wait_until_gone(&home.root.join("pm3.sock"));
    assert!(
        !process_is_alive(pid),
        "--with-services should take the managed service down too"
    );
}

#[cfg(unix)]
const IMPOSTOR_REFUSAL: &[u8] =
    b"HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/plain\r\nContent-Length: 4\r\n\r\noops";

#[cfg(unix)]
#[test]
fn killing_with_services_reports_a_daemon_that_refuses_the_stop() {
    let home = home();
    common::serve_canned(
        &home.root.join("pm3.sock"),
        vec![HEALTH_REPLY, HEALTH_REPLY, IMPOSTOR_REFUSAL],
        false,
    );

    let killed = pm3(&home, &["shutdown", "--with-services"]);

    assert!(!killed.status.success(), "{}", stdout_of(&killed));
    assert!(
        stderr_of(&killed).contains("status 500"),
        "got: {}",
        stderr_of(&killed)
    );
}

#[cfg(unix)]
#[test]
fn killing_the_daemon_alone_leaves_the_service_running() {
    let home = home();
    let pid = start_sleeper(&home);

    let killed = pm3(&home, &["shutdown"]);
    assert!(killed.status.success(), "{}", stdout_of(&killed));
    assert!(
        stdout_of(&killed).contains("keep running"),
        "{}",
        stdout_of(&killed)
    );

    assert!(
        process_is_alive(pid),
        "a plain kill should leave the service alone"
    );
    shutdown_daemon(&home);
}

#[cfg(unix)]
const HEALTH_REPLY: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";

#[cfg(unix)]
#[test]
fn killing_a_daemon_that_already_left_is_treated_as_stopped() {
    let home = home();
    common::serve_canned(&home.root.join("pm3.sock"), vec![HEALTH_REPLY], true);

    let killed = pm3(&home, &["shutdown"]);
    assert!(killed.status.success(), "{}", common::stderr_of(&killed));
    assert!(
        stdout_of(&killed).contains("not running"),
        "{}",
        stdout_of(&killed)
    );
}

#[test]
fn killing_a_daemon_that_is_not_running_says_so() {
    let home = home();
    let killed = pm3(&home, &["shutdown"]);
    assert!(killed.status.success(), "{}", stdout_of(&killed));
    assert!(
        stdout_of(&killed).contains("not running"),
        "{}",
        stdout_of(&killed)
    );
}

#[test]
fn killing_a_daemon_whose_pid_file_vanished_says_what_it_cannot_read() {
    let home = home();
    start_sleeper(&home);
    let pid_file = home.root.join("pm3.pid");
    let recorded = std::fs::read_to_string(&pid_file).expect("the daemon pid file");
    std::fs::remove_file(&pid_file).expect("drop the pid file");

    let killed = pm3(&home, &["shutdown"]);
    assert!(!killed.status.success(), "{}", stdout_of(&killed));
    assert!(
        common::stderr_of(&killed).contains("cannot read the pm3 daemon pid"),
        "{}",
        common::stderr_of(&killed)
    );

    std::fs::write(&pid_file, recorded).expect("restore the pid file");
    shutdown_daemon(&home);
}

#[test]
fn killing_a_daemon_whose_pid_file_is_bogus_reports_the_refused_signal() {
    let home = home();
    start_sleeper(&home);
    let pid_file = home.root.join("pm3.pid");
    let recorded = std::fs::read_to_string(&pid_file).expect("the daemon pid file");
    std::fs::write(&pid_file, u32::MAX.to_string()).expect("plant a bogus pid");

    let killed = pm3(&home, &["shutdown"]);
    assert!(!killed.status.success(), "{}", stdout_of(&killed));
    assert!(
        common::stderr_of(&killed).contains("cannot signal pid"),
        "{}",
        common::stderr_of(&killed)
    );

    std::fs::write(&pid_file, recorded).expect("restore the pid file");
    shutdown_daemon(&home);
}

#[test]
fn killing_with_services_needs_a_usable_service_directory() {
    let home = home();
    start_sleeper(&home);
    let cfg_dir = common::service_dir(&home);
    std::fs::remove_dir_all(&cfg_dir).expect("clear the service directory");
    std::fs::write(&cfg_dir, "not a directory").expect("occupy the service directory");

    let killed = pm3(&home, &["shutdown", "--with-services"]);
    assert!(!killed.status.success(), "{}", stdout_of(&killed));
    assert!(
        common::stderr_of(&killed).contains("cannot prepare the pm3 home"),
        "{}",
        common::stderr_of(&killed)
    );

    std::fs::remove_file(&cfg_dir).expect("free the service directory");
    shutdown_daemon(&home);
}

#[test]
fn killing_a_daemon_that_will_not_leave_reports_a_failure() {
    let home = common::impatient_home();
    start_sleeper(&home);
    let pid_file = home.root.join("pm3.pid");
    let recorded = std::fs::read_to_string(&pid_file).expect("the daemon pid file");

    let mut decoy = std::process::Command::new(SHELL)
        .args([SHELL_FLAG, EXEC_SLEEPER])
        .spawn()
        .expect("should spawn a decoy");
    std::fs::write(&pid_file, decoy.id().to_string()).expect("point the pid file at the decoy");

    let killed = pm3(&home, &["shutdown"]);
    assert!(
        !killed.status.success(),
        "pm3 must not claim success while the daemon is still listening: {}",
        stdout_of(&killed)
    );
    let complaint = common::stderr_of(&killed);
    assert!(
        complaint.contains("is still there after"),
        "got: {complaint}"
    );
    assert!(
        home.root.join("pm3.sock").exists(),
        "the real daemon should still be listening"
    );

    decoy.wait().expect("should reap the decoy");
    std::fs::write(&pid_file, recorded).expect("restore the pid file");
    shutdown_daemon(&home);
}

#[test]
fn killing_without_a_usable_config_cannot_open_a_session() {
    let killed = std::process::Command::new(common::PM3)
        .args(["--config", "/nonexistent/pm3.yaml", "shutdown"])
        .output()
        .expect("pm3 should run");
    assert!(!killed.status.success(), "{}", stdout_of(&killed));
    assert!(
        common::stderr_of(&killed).contains("/nonexistent/pm3.yaml"),
        "{}",
        common::stderr_of(&killed)
    );
}
