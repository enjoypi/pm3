#![allow(
    clippy::tests_outside_test_module,
    reason = "integration tests in tests/ are inherently outside #[cfg(test)]"
)]

mod common;

use self::common::{
    PM3, captured, home,
    otlp::{
        collector::{Collector, closed_endpoint, text_of},
        export_to, wait_for_record,
    },
    shutdown_daemon, stderr_of,
};
#[cfg(unix)]
use self::common::{
    PROBE_INTERVAL, READY_BUDGET, daemon_log, daemon_pid, pm3, process_is_alive, sleeper_apps,
    start_ok, wait_for_log,
};

#[test]
fn the_daemon_log_reaches_the_collector_past_any_proxy() {
    let home = home();
    let collector = Collector::accepting();
    export_to(&home, &collector.endpoint);
    let listed = captured(
        std::process::Command::new(PM3)
            .arg("--config")
            .arg(&home.config)
            .arg("list")
            .env("HTTP_PROXY", closed_endpoint())
            .env("http_proxy", closed_endpoint())
            .env_remove("NO_PROXY")
            .env_remove("no_proxy"),
    );
    assert!(listed.status.success(), "{}", stderr_of(&listed));

    let started = wait_for_record(&collector, |body| body == "pm3 daemon is up");
    assert_eq!(
        text_of(&started.attributes, "feature").as_deref(),
        Some("lifecycle")
    );
    shutdown_daemon(&home);
}

#[cfg(unix)]
fn stop_and_wait(home: &common::Home) {
    let daemon = daemon_pid(home);
    shutdown_daemon(home);
    let deadline = std::time::Instant::now() + READY_BUDGET;
    while process_is_alive(daemon) {
        assert!(
            std::time::Instant::now() < deadline,
            "the daemon should exit inside the budget"
        );
        std::thread::sleep(PROBE_INTERVAL);
    }
}

#[cfg(unix)]
#[test]
fn the_last_line_the_daemon_logs_is_exported_before_it_exits() {
    let home = home();
    let collector = Collector::accepting();
    export_to(&home, &collector.endpoint);
    start_ok(&home, &sleeper_apps(&home, "web"));
    stop_and_wait(&home);

    let log = std::fs::read_to_string(daemon_log(&home)).expect("the daemon log");
    let last = log.lines().last().expect("a logged line");
    wait_for_record(&collector, |body| {
        last.contains(&format!("\"message\":\"{body}\""))
    });
}

#[cfg(unix)]
#[test]
fn an_unreachable_collector_neither_disturbs_the_daemon_nor_its_exit() {
    let home = home();
    export_to(&home, &closed_endpoint());
    start_ok(&home, &sleeper_apps(&home, "web"));
    let listed = pm3(&home, &["list"]);
    assert!(listed.status.success(), "{}", stderr_of(&listed));
    stop_and_wait(&home);

    let log = wait_for_log(&daemon_log(&home), "\"action\":\"flush\"");
    assert!(log.contains("they stay in pm3.log only"), "got: {log}");
}
