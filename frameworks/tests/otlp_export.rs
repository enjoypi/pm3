#![allow(
    clippy::tests_outside_test_module,
    reason = "integration tests in tests/ are inherently outside #[cfg(test)]"
)]

mod common;
#[cfg(unix)]
#[path = "../test_support/otlp_tls_fixture_tests.rs"]
#[expect(dead_code, reason = "only the unit tests need a key nobody trusts")]
mod otlp_tls;

use self::common::{
    PM3, captured, home,
    otlp::{
        collector::{Collector, closed_endpoint, string_of, text_of},
        export_to,
    },
    shutdown_daemon, stderr_of,
};
#[cfg(unix)]
use self::{
    common::{
        PROBE_INTERVAL, READY_BUDGET, daemon_log, daemon_pid,
        otlp::{
            collector::{self as otlp_collector, hex},
            export_with,
        },
        pm3, process_is_alive, sleeper_apps, start_ok, wait_for_log,
    },
    otlp_tls::{credentials_in, mutual_tls_collector},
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

    let started = collector.find_log(|record| record.event_name == "pm3.daemon.started");
    assert_eq!(
        string_of(started.body.as_ref()).as_deref(),
        Some("pm3 daemon is up")
    );
    assert!(text_of(&started.attributes, "pm3.home").is_some());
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
    collector.find_log(|record| {
        string_of(record.body.as_ref())
            .is_some_and(|body| last.contains(&format!("\"body\":\"{body}\"")))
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

    wait_for_log(
        &daemon_log(&home),
        "\"event_name\":\"pm3.telemetry.flush_failed\"",
    );
}

#[cfg(unix)]
#[test]
fn a_request_its_command_and_their_logs_share_one_trace() {
    let home = home();
    let collector = Collector::accepting();
    export_to(&home, &collector.endpoint);
    start_ok(&home, &sleeper_apps(&home, "web"));
    stop_and_wait(&home);

    let request = collector.find_span(|span| span.name == "POST /apps");
    let command = collector
        .find_span(|span| span.name == "pm3.command" && span.parent_span_id == request.span_id);
    assert_eq!(command.trace_id, request.trace_id);
    let started = collector.find_log(|record| record.event_name == "pm3.app.started");
    assert_eq!(started.trace_id, command.trace_id);
    assert_eq!(started.span_id, command.span_id);
    let trace_id = hex(&started.trace_id);
    let log = std::fs::read_to_string(daemon_log(&home)).expect("the daemon log");
    let line = log
        .lines()
        .find(|line| line.contains("\"event_name\":\"pm3.app.started\""))
        .expect("the start is logged");
    assert!(
        line.contains(&format!("\"trace_id\":\"{trace_id}\"")),
        "got: {line}"
    );
}

#[cfg(unix)]
#[test]
fn the_daemon_reports_its_apps_and_its_requests_as_metrics() {
    let home = home();
    let collector = Collector::accepting();
    let settings = format!(
        "endpoint: '{}'\nmetric_interval_ms: 200",
        collector.endpoint
    );
    export_with(&home, &settings);
    start_ok(&home, &sleeper_apps(&home, "web"));

    for name in [
        "http.server.request.duration",
        "pm3.app.status",
        "pm3.app.restart.count",
        "pm3.app.memory.usage",
        "pm3.app.cpu.usage",
        "pm3.app.uptime",
    ] {
        collector.find_metric(|metric| metric.name == name);
    }
    shutdown_daemon(&home);
}

#[cfg(unix)]
#[test]
fn a_secured_collector_gets_compressed_telemetry_with_its_own_headers() {
    let home = home();
    let credentials = credentials_in(home.dir.path());
    let collector = mutual_tls_collector(&credentials);
    let settings = format!(
        "endpoint: '{}'\ncompression: gzip\ncertificate: '{}'\nclient_certificate: '{}'\nclient_key: '{}'",
        collector.endpoint,
        credentials.authority,
        credentials.client_certificate,
        credentials.client_key,
    );
    export_with(&home, &settings);
    std::fs::write(
        home.root.join("pm3-otlp.env"),
        "OTEL_EXPORTER_OTLP_HEADERS=x-tenant=pm3%20tests\n",
    )
    .expect("write the otlp headers");
    start_ok(&home, &sleeper_apps(&home, "web"));
    stop_and_wait(&home);

    collector.find_log(|record| record.event_name == "pm3.daemon.started");
    for sent in collector.deliveries() {
        assert_eq!(sent.header("x-tenant").as_deref(), Some("pm3 tests"));
        assert_eq!(sent.header("content-encoding").as_deref(), Some("gzip"));
    }
}
