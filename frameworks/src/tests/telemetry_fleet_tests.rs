use adapters::EnvOrigin;
use opentelemetry_proto::tonic::metrics::v1::{
    AggregationTemporality, Metric, NumberDataPoint, metric::Data, number_data_point::Value,
};

use super::*;
use crate::{
    otlp_collector::{Collector, Delivery, text_of},
    telemetry::test_helpers::Recording,
};

const PERIOD: Duration = Duration::from_secs(60);

fn app(name: &str, status: ProcessStatus) -> ProcessView {
    ProcessView {
        pm_id: 0,
        name: name.to_string(),
        pid: None,
        status,
        restart_time: 0,
        unstable_restarts: 0,
        max_restarts: 0,
        autorestart: true,
        uptime_ms: None,
        next_fire_ms: None,
        schedule: None,
        sandbox_mode: String::new(),
        sandbox_read: String::new(),
        sandbox_network: false,
        sandbox_listen: Vec::new(),
        env_origin: EnvOrigin::default(),
        env_declared: 0,
        env: Vec::new(),
        script: String::new(),
        args: Vec::new(),
        cwd: String::new(),
        depends_on: Vec::new(),
        writable_roots: Vec::new(),
        rss_kib: None,
        cpu_tenths: None,
    }
}

fn busy(name: &str) -> ProcessView {
    ProcessView {
        restart_time: 3,
        uptime_ms: Some(1500),
        rss_kib: Some(2),
        cpu_tenths: Some(250),
        ..app(name, ProcessStatus::Online)
    }
}

fn collected(period: Duration, surveys: Vec<Vec<ProcessView>>) -> Collector {
    let recording = Recording::start();
    let fleet = Fleet::observed_every(period);
    for survey in surveys {
        fleet.store(survey);
    }
    recording.finish()
}

fn metric(collector: &Collector, name: &str) -> Metric {
    collector.find_metric(|metric| metric.name == name)
}

fn points(metric: &Metric) -> Vec<NumberDataPoint> {
    match metric.data.clone() {
        Some(Data::Sum(sum)) => {
            assert!(!sum.is_monotonic, "{} may fall", metric.name);
            assert_eq!(
                sum.aggregation_temporality(),
                AggregationTemporality::Cumulative
            );
            sum.data_points
        }
        Some(Data::Gauge(gauge)) => gauge.data_points,
        other => panic!("{} is a number: {other:?}", metric.name),
    }
}

fn of_app(points: &[NumberDataPoint], name: &str) -> Vec<Value> {
    points
        .iter()
        .filter(|point| text_of(&point.attributes, APP_NAME).as_deref() == Some(name))
        .filter_map(|point| point.value)
        .collect()
}

#[test]
fn every_app_reports_what_it_uses() {
    let collector = collected(PERIOD, vec![vec![busy("web")]]);
    for (name, unit, value) in [
        ("pm3.app.restart.count", "{restart}", Value::AsInt(3)),
        ("pm3.app.memory.usage", "By", Value::AsInt(2048)),
        ("pm3.app.cpu.usage", "{cpu}", Value::AsDouble(0.25)),
        ("pm3.app.uptime", "s", Value::AsDouble(1.5)),
    ] {
        let metric = metric(&collector, name);
        assert_eq!(metric.unit, unit, "{name}");
        assert_eq!(of_app(&points(&metric), "web"), [value], "{name}");
    }
}

#[test]
fn an_app_is_in_one_state_out_of_all() {
    let collector = collected(PERIOD, vec![vec![app("web", ProcessStatus::Errored)]]);
    let status = metric(&collector, "pm3.app.status");
    assert_eq!(status.unit, "{app}");
    let points = points(&status);
    assert_eq!(points.len(), ProcessStatus::ALL.len());
    for point in points {
        let state = text_of(&point.attributes, APP_STATE).expect("a state");
        let expected = i64::from(state == ProcessStatus::Errored.as_str());
        assert_eq!(point.value, Some(Value::AsInt(expected)), "{state}");
    }
}

#[test]
fn an_app_that_is_down_uses_nothing() {
    let survey = vec![app("web", ProcessStatus::Stopped), busy("api")];
    let collector = collected(PERIOD, vec![survey]);
    for name in [
        "pm3.app.memory.usage",
        "pm3.app.cpu.usage",
        "pm3.app.uptime",
    ] {
        let points = points(&metric(&collector, name));
        assert_eq!(of_app(&points, "web"), [], "{name}");
        assert_eq!(of_app(&points, "api").len(), 1, "{name}");
    }
}

#[test]
fn a_deleted_app_is_not_reported_again() {
    let collector = collected(PERIOD, vec![vec![busy("old")], vec![busy("web")]]);
    let points = points(&metric(&collector, "pm3.app.restart.count"));
    assert_eq!(of_app(&points, "old"), []);
    assert_eq!(of_app(&points, "web").len(), 1);
}

#[test]
fn a_stale_survey_is_not_reported() {
    let collector = collected(Duration::ZERO, vec![vec![busy("web")]]);
    let reported: Vec<_> = collector
        .deliveries()
        .iter()
        .flat_map(Delivery::metrics)
        .filter(|metric| !points(metric).is_empty())
        .collect();
    assert!(reported.is_empty(), "got: {reported:?}");
}
