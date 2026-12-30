use super::{test_helpers::*, *};
use crate::otlp_collector::{Collector, string_of};

#[test]
fn both_log_formats_install() {
    init_cli_telemetry(&telemetry_config("info", "pretty"));
    init_cli_telemetry(&telemetry_config("debug", "json"));
}

#[test]
fn a_daemon_without_an_endpoint_exports_nothing() {
    assert!(init_daemon_telemetry(&telemetry_config("info", "json")).is_none());
}

#[test]
fn a_daemon_with_an_endpoint_exports_only_what_passes_the_log_level() {
    let collector = Collector::accepting();
    let cfg = exporting_config(&collector.endpoint);
    let export = init_daemon_telemetry(&cfg).expect("the export is on");
    tracing::dispatcher::with_default(&dispatch(&cfg, LogSink::Stdout, Some(&export)), || {
        tracing::debug!("below the level");
        tracing::info!("at the level");
    });
    drop(export);
    let bodies: Vec<_> = collector
        .next_delivery()
        .records()
        .iter()
        .map(|record| string_of(record.body.as_ref()))
        .collect();
    assert_eq!(bodies, [Some("at the level".to_string())]);
}
