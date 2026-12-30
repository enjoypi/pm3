use opentelemetry::{
    metrics::MeterProvider as _,
    trace::{Tracer as _, TracerProvider as _},
};
use opentelemetry_appender_tracing::layer::OpenTelemetryTracingBridge;
use opentelemetry_proto::tonic::{
    metrics::v1::{AggregationTemporality, metric::Data},
    resource::v1::Resource as SentResource,
};
use opentelemetry_sdk::metrics::Temporality;
use tracing_subscriber::{Registry, layer::SubscriberExt as _};

use super::*;
use crate::{
    otlp_collector::{
        Collector, Delivery, LOGS_PATH, METRICS_PATH, TRACES_PATH, closed_endpoint, string_of,
        text_of,
    },
    telemetry::test_helpers::{events_during, exporting_config, telemetry_config},
};

const NOT_A_URL: &str = "http://[broken";

fn started(cfg: &TelemetryConfig) -> TelemetryExport {
    TelemetryExport::start(cfg, &OtlpHeaders::default())
        .expect("a usable config")
        .expect("the export is on")
}

fn refused(cfg: &TelemetryConfig) -> ExportError {
    TelemetryExport::start(cfg, &OtlpHeaders::default()).unwrap_err()
}

fn log(export: &TelemetryExport, work: impl FnOnce()) {
    let provider = export.logs.as_ref().expect("logs are exported");
    let bridge = OpenTelemetryTracingBridge::new(provider);
    tracing::subscriber::with_default(Registry::default().with(bridge), work);
}

fn use_every_signal(export: &TelemetryExport) {
    log(export, || {
        tracing::warn!(name: "pm3.daemon.stopped", { pm3.count = 1 }, "the daemon stopped");
    });
    let traces = export.traces.as_ref().expect("traces are exported");
    drop(traces.tracer_with_scope(scope()).start("pm3.command"));
    let metrics = export.metrics.as_ref().expect("metrics are exported");
    let meter = metrics.meter_with_scope(scope());
    meter.u64_counter("pm3.count").build().add(1, &[]);
    meter.f64_histogram("pm3.duration").build().record(0.5, &[]);
}

fn delivered(cfg: &TelemetryConfig, collector: &Collector) -> Vec<Delivery> {
    let export = started(cfg);
    use_every_signal(&export);
    drop(export);
    collector.first(3)
}

fn resources(deliveries: &[Delivery]) -> Vec<(SentResource, String)> {
    let mut found = Vec::new();
    for delivery in deliveries {
        for entry in delivery.resource_logs() {
            found.push((entry.resource, entry.schema_url));
        }
        for entry in delivery.resource_spans() {
            found.push((entry.resource, entry.schema_url));
        }
        for entry in delivery.resource_metrics() {
            found.push((entry.resource, entry.schema_url));
        }
    }
    found
        .into_iter()
        .map(|(resource, schema)| (resource.expect("a resource"), schema))
        .collect()
}

#[test]
fn an_empty_endpoint_starts_nothing() {
    let export = TelemetryExport::start(&telemetry_config("info", "json"), &OtlpHeaders::default());
    assert!(export.expect("a usable config").is_none());
}

#[test]
fn every_signal_leaves_for_its_own_path_before_the_export_is_gone() {
    let collector = Collector::accepting();
    let deliveries = delivered(&exporting_config(&collector.endpoint), &collector);
    let mut paths: Vec<_> = deliveries.iter().map(Delivery::path).collect();
    paths.sort_unstable();
    assert_eq!(paths, [LOGS_PATH, METRICS_PATH, TRACES_PATH]);
    let record = collector.find_log(|_record| true);
    assert_eq!(
        string_of(record.body.as_ref()).as_deref(),
        Some("the daemon stopped")
    );
    assert_eq!(record.event_name, "pm3.daemon.stopped");
    assert!(record.time_unix_nano > 0);
    collector.find_span(|span| span.name == "pm3.command");
}

#[test]
fn every_signal_names_the_same_instance_of_pm3() {
    let collector = Collector::accepting();
    let resources = resources(&delivered(
        &exporting_config(&collector.endpoint),
        &collector,
    ));
    assert_eq!(resources.len(), 3);
    let mut instances: Vec<_> = resources
        .iter()
        .map(|(resource, schema)| {
            let text = |key| text_of(&resource.attributes, key);
            assert_eq!(schema, SCHEMA_URL);
            assert_eq!(text("service.name").as_deref(), Some("pm3"));
            assert_eq!(
                text("service.version").as_deref(),
                Some(env!("CARGO_PKG_VERSION"))
            );
            assert_eq!(text("telemetry.sdk.language").as_deref(), Some("rust"));
            text("service.instance.id").expect("an instance id")
        })
        .collect();
    instances.dedup();
    assert_eq!(instances.len(), 1, "got: {instances:?}");
}

#[test]
fn a_compressed_export_says_so() {
    let collector = Collector::accepting();
    let mut cfg = exporting_config(&collector.endpoint);
    cfg.otlp.compression = OTLP_COMPRESSION_GZIP.to_string();
    for delivery in delivered(&cfg, &collector) {
        assert_eq!(
            delivery.header("content-encoding").as_deref(),
            Some("gzip"),
            "{}",
            delivery.path()
        );
    }
    collector.find_span(|span| span.name == "pm3.command");
}

#[test]
fn an_exponential_delta_export_takes_effect() {
    let collector = Collector::accepting();
    let mut cfg = exporting_config(&collector.endpoint);
    cfg.otlp.histogram_aggregation = OTLP_HISTOGRAM_EXPONENTIAL.to_string();
    cfg.otlp.temporality = adapters::OTLP_TEMPORALITY_DELTA.to_string();
    delivered(&cfg, &collector);
    let duration = collector.find_metric(|metric| metric.name == "pm3.duration");
    let Some(Data::ExponentialHistogram(histogram)) = duration.data else {
        panic!("an exponential histogram: {duration:?}");
    };
    assert_eq!(
        histogram.aggregation_temporality(),
        AggregationTemporality::Delta
    );
    let count = collector.find_metric(|metric| metric.name == "pm3.count");
    assert!(matches!(count.data, Some(Data::Sum(_))), "got: {count:?}");
}

#[test]
fn a_signal_without_an_endpoint_is_not_exported() {
    let collector = Collector::accepting();
    let only = |choose: fn(&mut TelemetryConfig) -> &mut adapters::OtlpOverrides| {
        let mut cfg = telemetry_config("info", "json");
        choose(&mut cfg).endpoint = Some(collector.endpoint.clone());
        let export = started(&cfg);
        (
            export.logs.is_some(),
            export.traces.is_some(),
            export.metrics.is_some(),
        )
    };
    assert_eq!(only(|cfg| &mut cfg.otlp.logs), (true, false, false));
    assert_eq!(only(|cfg| &mut cfg.otlp.traces), (false, true, false));
    assert_eq!(only(|cfg| &mut cfg.otlp.metrics), (false, false, true));
}

#[test]
fn an_unusable_option_of_any_signal_is_refused() {
    let mut in_base = exporting_config("http://127.0.0.1:4318/v1/logs/");
    let error = refused(&in_base);
    assert_eq!(error.kind(), "signal_in_base_endpoint");
    assert!(error.to_string().contains("/v1/logs/"), "got: {error}");
    in_base.otlp.endpoint = closed_endpoint();
    for choose in [
        (|cfg| &mut cfg.otlp.logs) as fn(&mut TelemetryConfig) -> &mut adapters::OtlpOverrides,
        |cfg| &mut cfg.otlp.traces,
        |cfg| &mut cfg.otlp.metrics,
    ] {
        let mut cfg = in_base.clone();
        choose(&mut cfg).certificate = Some("/nonexistent/ca.pem".to_string());
        assert_eq!(refused(&cfg).kind(), "frameworks::telemetry::TlsError");
        let mut lost = in_base.clone();
        choose(&mut lost).endpoint = Some(NOT_A_URL.to_string());
        assert_eq!(
            refused(&lost).kind(),
            "opentelemetry_otlp::ExporterBuildError"
        );
    }
}

#[test]
fn an_unreachable_collector_holds_the_exit_for_the_flush_budget_only() {
    let mut cfg = exporting_config(&closed_endpoint());
    cfg.otlp.flush_timeout_ms = 200;
    let export = started(&cfg);
    use_every_signal(&export);
    let started = Instant::now();
    let events = events_during(|| drop(export));
    assert!(started.elapsed() < Duration::from_millis(cfg.otlp.timeout_ms));
    assert!(
        events
            .iter()
            .any(|event| event.contains(r#""event_name":"pm3.telemetry.flush_failed""#)),
        "the loss is reported: {events:?}"
    );
}

#[test]
fn a_signal_that_never_closes_is_abandoned() {
    let budget = Duration::from_millis(50);
    let failures = close_all(
        vec![
            (OtlpSignal::Logs, Box::new(|_budget| Ok(()))),
            (
                OtlpSignal::Traces,
                Box::new(|_budget| Err(OTelSdkError::AlreadyShutdown)),
            ),
            (
                OtlpSignal::Metrics,
                Box::new(|_budget| {
                    std::thread::sleep(Duration::from_secs(5));
                    Ok(())
                }),
            ),
        ],
        budget,
    );
    let shown: Vec<_> = events_during(|| {
        for (signal, error) in &failures {
            log_unflushed(*signal, error);
        }
    });
    let [refused, late] = shown.as_slice() else {
        panic!("two signals failed: {shown:?}");
    };
    assert!(refused.contains(r#""pm3.telemetry.signal":"traces""#));
    assert!(refused.contains("OTelSdkError"), "got: {refused}");
    assert!(late.contains(r#""pm3.telemetry.signal":"metrics""#));
    assert!(late.contains(r#""error.type":"timeout""#), "got: {late}");
}

#[test]
fn every_temporality_the_config_allows_is_known() {
    for (name, expected) in [
        (adapters::OTLP_TEMPORALITY_DELTA, Temporality::Delta),
        (
            adapters::OTLP_TEMPORALITY_LOW_MEMORY,
            Temporality::LowMemory,
        ),
        ("cumulative", Temporality::Cumulative),
    ] {
        assert_eq!(temporality_named(name), expected, "{name}");
    }
}
