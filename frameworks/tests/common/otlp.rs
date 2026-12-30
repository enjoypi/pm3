#[path = "../../test_support/otlp_collector_fixture_tests.rs"]
pub mod collector;

use std::{fs::OpenOptions, io::Write as _};

use opentelemetry_proto::tonic::logs::v1::LogRecord;

use self::collector::{Collector, string_of};
use super::Home;

pub fn export_to(home: &Home, endpoint: &str) {
    let mut config = OpenOptions::new()
        .append(true)
        .open(&home.config)
        .expect("open the pm3 config");
    writeln!(config, "  otlp:\n    endpoint: '{endpoint}'").expect("turn the export on");
}

pub fn wait_for_record(collector: &Collector, wanted: impl Fn(&str) -> bool) -> LogRecord {
    loop {
        let found = collector
            .next_delivery()
            .records()
            .into_iter()
            .find(|record| string_of(record.body.as_ref()).is_some_and(|body| wanted(&body)));
        if let Some(record) = found {
            return record;
        }
    }
}
