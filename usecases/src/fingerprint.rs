use entities::{AppSpec, EnvScope, EnvValue};

use crate::ports::Liveness;

const NAME_LABEL: &str = "name";
const PROGRAM_LABEL: &str = "program";
const CWD_LABEL: &str = "cwd";
const ARG_LABEL: &str = "arg";
const ENV_LABEL: &str = "env";
const SANDBOX_LABEL: &str = "sandbox";
const READ_LABEL: &str = "read";
const NETWORK_LABEL: &str = "network";
const ROOT_LABEL: &str = "root";
const READABLE_ROOT_LABEL: &str = "readable_root";
const LISTEN_LABEL: &str = "listen";
const NETWORK_ALLOWED: &str = "allowed";
const NETWORK_DENIED: &str = "denied";

#[must_use]
pub fn render_identity(spec: &AppSpec) -> String {
    let AppSpec {
        name,
        script,
        args,
        cwd,
        env,
        env_origin: _,
        autorestart: _,
        min_uptime_ms: _,
        max_restarts: _,
        restart_delay_ms: _,
        max_restart_delay_ms: _,
        schedule: _,
        depends_on: _,
        max_memory_kib: _,
        ready_probe: _,
        liveness_probe: _,
        listen_timeout_ms: _,
        stop_exit_codes: _,
        self_responsible: _,
        priority: _,
        sandbox,
    } = spec;

    let head = [
        field(NAME_LABEL, name),
        field(PROGRAM_LABEL, script),
        field(CWD_LABEL, cwd),
        field(SANDBOX_LABEL, sandbox.mode.as_str()),
        field(READ_LABEL, sandbox.read.as_str()),
        field(NETWORK_LABEL, network_label(sandbox.network)),
    ]
    .concat();
    let ordered_env = sorted_env(env);
    let tail: String = args
        .iter()
        .map(|arg| field(ARG_LABEL, arg))
        .chain(
            sandbox
                .writable_roots
                .iter()
                .map(|root| field(ROOT_LABEL, root)),
        )
        .chain(
            sandbox
                .readable_roots
                .iter()
                .map(|root| field(READABLE_ROOT_LABEL, root)),
        )
        .chain(
            sandbox
                .listen_ports
                .iter()
                .map(|port| field(LISTEN_LABEL, &port.to_string())),
        )
        .chain(
            ordered_env
                .iter()
                .map(|entry| field(ENV_LABEL, &entry_line(entry))),
        )
        .collect();
    head + &tail
}

#[must_use]
pub fn pid_was_recycled(observed: &Liveness, expected: Option<&str>) -> bool {
    let (Liveness::Alive(current), Some(expected)) = (observed, expected) else {
        return false;
    };
    current != expected
}

#[must_use]
pub fn identity_confirmed(observed: &Liveness, expected: Option<&str>) -> bool {
    matches!((observed, expected), (Liveness::Alive(current), Some(expected)) if current == expected)
}

const fn network_label(allowed: bool) -> &'static str {
    if allowed {
        NETWORK_ALLOWED
    } else {
        NETWORK_DENIED
    }
}

fn identifies_the_process(entry: &EnvValue) -> bool {
    entry.scope != EnvScope::Global
}

fn sorted_env(env: &[EnvValue]) -> Vec<&EnvValue> {
    let mut entries: Vec<&EnvValue> = Vec::with_capacity(env.len());
    for entry in env {
        if identifies_the_process(entry) {
            entries.push(entry);
        }
    }
    entries.sort_by(|left, right| {
        left.key
            .cmp(&right.key)
            .then_with(|| left.value.cmp(&right.value))
    });
    entries
}

fn entry_line(entry: &EnvValue) -> String {
    let key = &entry.key;
    let value = &entry.value;
    format!("{key}={value}")
}

fn field(label: &str, value: &str) -> String {
    let length = value.len();
    format!("{label} {length} {value}\n")
}

#[cfg(test)]
#[path = "tests/fingerprint_tests.rs"]
mod tests;
