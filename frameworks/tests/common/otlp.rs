#[path = "../../test_support/otlp_collector_fixture_tests.rs"]
pub mod collector;

use std::{fs::OpenOptions, io::Write as _};

use super::Home;

pub fn export_to(home: &Home, endpoint: &str) {
    export_with(home, &format!("endpoint: '{endpoint}'"));
}

pub fn export_with(home: &Home, settings: &str) {
    let mut config = OpenOptions::new()
        .append(true)
        .open(&home.config)
        .expect("open the pm3 config");
    let settings = settings.replace('\n', "\n    ");
    writeln!(config, "  otlp:\n    {settings}").expect("turn the export on");
}
