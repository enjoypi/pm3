#![allow(
    clippy::tests_outside_test_module,
    reason = "integration tests in tests/ are inherently outside #[cfg(test)]"
)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use self::common::{rust_sources, workspace_root};

const CRATES: [&str; 4] = ["entities", "usecases", "adapters", "frameworks"];
const CONVENTIONS: &str = "docs/telemetry.md";
const LOG_MACROS: [(&str, &str); 5] = [
    ("trace!(", "TRACE"),
    ("debug!(", "DEBUG"),
    ("info!(", "INFO"),
    ("warn!(", "WARN"),
    ("error!(", "ERROR"),
];
const SPAN_MACROS: [&str; 3] = ["info_span!(", "app_span!(", "daemon_span!("];
const INSTRUMENTS: [&str; 3] = ["_histogram(", "_counter(", "_gauge("];
const FATAL_EVENTS: [&str; 2] = ["exception", "pm3.daemon.exception"];
const RETIRED_FIELDS: [&str; 3] = ["feature", "action", "result"];
const OWN_PREFIX: &str = "pm3.";

struct LogCall {
    file: String,
    level: &'static str,
    body: String,
}

impl LogCall {
    fn event(&self) -> &str {
        self.body
            .split_once("name: \"")
            .and_then(|(_before, rest)| rest.split_once('"'))
            .unwrap_or_else(|| panic!("{}: a log has no event name: {}", self.file, self.body))
            .0
    }
}

fn sources() -> Vec<(String, String)> {
    let root = workspace_root();
    CRATES
        .iter()
        .flat_map(|name| rust_sources(&root.join(name).join("src")))
        .map(|path| (path.to_string_lossy().into_owned(), path))
        .filter(|(name, _path)| !name.ends_with("_tests.rs"))
        .map(|(name, path)| {
            let text = std::fs::read_to_string(path).expect("source is readable");
            (name, text)
        })
        .collect()
}

fn calls_of<'a>(text: &'a str, opening: &str) -> Vec<&'a str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(opening) {
        let ends_a_longer_name =
            before.ends_with(|last: char| last.is_alphanumeric() || last == '_');
        if opening.starts_with('_') || !ends_a_longer_name {
            found.push(arguments(after));
        }
        rest = after;
    }
    found
}

fn arguments(text: &str) -> &str {
    let mut depth = 1_u32;
    let mut quoted = false;
    let mut escaped = false;
    for (at, character) in text.char_indices() {
        match character {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return text.split_at(at).0;
        }
    }
    panic!("a call never ends: {text}")
}

fn log_calls() -> Vec<LogCall> {
    let mut calls = Vec::new();
    for (file, text) in sources() {
        for (opening, level) in LOG_MACROS {
            calls.extend(calls_of(&text, opening).into_iter().map(|body| LogCall {
                file: file.clone(),
                level,
                body: body.to_string(),
            }));
        }
    }
    calls
}

fn quoted_names(text: &str) -> impl Iterator<Item = &str> {
    text.split('"')
        .skip(1)
        .step_by(2)
        .filter(|name| is_name(name))
}

fn is_name(text: &str) -> bool {
    text.contains('.')
        && text.split('.').all(|part| {
            part.starts_with(|first: char| first.is_ascii_lowercase())
                && part
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        })
}

fn field_names(body: &str) -> impl Iterator<Item = &str> {
    body.split([',', '{', '\n'])
        .filter_map(|part| part.split_once('='))
        .map(|(name, _value)| name.trim())
}

fn documented(section: &str) -> BTreeMap<String, String> {
    let text = std::fs::read_to_string(workspace_root().join(CONVENTIONS))
        .unwrap_or_else(|error| panic!("cannot read {CONVENTIONS}: {error}"));
    let (_before, rest) = text
        .split_once(&format!("\n## {section}\n"))
        .unwrap_or_else(|| panic!("{CONVENTIONS} has no section {section}"));
    let body = rest.split_once("\n## ").map_or(rest, |(body, _after)| body);
    body.lines()
        .filter_map(|line| line.strip_prefix("| `"))
        .filter_map(|row| row.split_once("` | "))
        .map(|(name, cells)| {
            let first = cells.split(" | ").next().unwrap_or_default();
            (name.to_string(), first.to_string())
        })
        .collect()
}

fn documented_names(section: &str) -> BTreeSet<String> {
    documented(section).into_keys().collect()
}

#[test]
fn every_log_is_a_named_event_without_retired_fields() {
    for call in log_calls() {
        let event = call.event();
        assert!(
            event == "exception" || (event.starts_with(OWN_PREFIX) && is_name(event)),
            "{}: '{event}' is no pm3 event name",
            call.file
        );
        for field in field_names(&call.body) {
            assert!(
                !RETIRED_FIELDS.contains(&field),
                "{}: '{event}' still carries '{field}', which the event name replaced",
                call.file
            );
        }
    }
}

#[test]
fn the_conventions_list_every_event_with_its_level() {
    let used: BTreeMap<String, String> = log_calls()
        .iter()
        .map(|call| {
            let event = call.event();
            let level = if FATAL_EVENTS.contains(&event) {
                "FATAL"
            } else {
                call.level
            };
            (event.to_string(), level.to_string())
        })
        .collect();
    assert_eq!(used, documented("事件"));
}

#[test]
fn the_conventions_list_every_span() {
    let used: BTreeSet<String> = sources()
        .iter()
        .flat_map(|(_file, text)| SPAN_MACROS.map(|opening| calls_of(text, opening)))
        .flatten()
        .filter_map(|body| quoted_names(body).find(|name| name.starts_with(OWN_PREFIX)))
        .map(str::to_string)
        .collect();
    assert_eq!(used, documented_names("Span"));
}

#[test]
fn the_conventions_list_every_metric() {
    let used: BTreeSet<String> = sources()
        .iter()
        .flat_map(|(_file, text)| INSTRUMENTS.map(|opening| calls_of(text, opening)))
        .flatten()
        .flat_map(quoted_names)
        .map(str::to_string)
        .collect();
    assert_eq!(used, documented_names("指标"));
}

#[test]
fn the_conventions_list_every_attribute_of_pm3() {
    let spans = sources()
        .iter()
        .flat_map(|(_file, text)| SPAN_MACROS.map(|opening| calls_of(text, opening)))
        .flatten()
        .map(str::to_string)
        .collect::<Vec<_>>();
    let used: BTreeSet<String> = log_calls()
        .into_iter()
        .map(|call| call.body)
        .chain(spans)
        .flat_map(|body| {
            field_names(&body)
                .filter(|name| name.starts_with(OWN_PREFIX) && is_name(name))
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(used, documented_names("属性"));
}

#[test]
fn a_call_ends_at_its_own_parenthesis() {
    let text = r#"warn!(name: "pm3.a.b", { pm3.c = f(")") }, "text \" (") ; other()"#;
    let calls = calls_of(text, "warn!(");
    assert_eq!(
        calls,
        [r#"name: "pm3.a.b", { pm3.c = f(")") }, "text \" (""#]
    );
}
