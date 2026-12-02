use usecases::{
    AppSpec, EnvValue, ProcessIdentity, ProcessRecord, ProcessRuntime, ProcessStatus, ReadScope,
    SandboxMode, SandboxPolicy,
};

pub fn sandbox_policy(
    mode: SandboxMode,
    read: ReadScope,
    network: bool,
    writable_roots: &[&str],
) -> SandboxPolicy {
    SandboxPolicy {
        mode,
        read,
        network,
        listen_ports: Vec::new(),
        writable_roots: writable_roots
            .iter()
            .map(|root| (*root).to_string())
            .collect(),
        readable_roots: Vec::new(),
        derived_readable_roots: Vec::new(),
        derived_roots: Vec::new(),
        unreadable_roots: Vec::new(),
    }
}

pub const CREATED_AT_MS: u64 = 1_700_000_000_000;
pub const STARTED_AT_MS: u64 = 1_700_000_001_000;
pub const SAMPLE_PID: u32 = 4242;
pub const SAMPLE_TOKEN: &str = "Tue Jul 28 14:06:28 2026";
pub const SAMPLE_BOOT: &str = "Mon Jul 27 08:00:00 2026";
pub const SAMPLE_LAUNCH_DIGEST: &str = "1111111111111111";
pub const SAMPLE_BINARY_DIGEST: &str = "2222222222222222";

pub fn sample_identity() -> ProcessIdentity {
    ProcessIdentity {
        token: SAMPLE_TOKEN.to_string(),
        launch_digest: SAMPLE_LAUNCH_DIGEST.to_string(),
        binary_digest: SAMPLE_BINARY_DIGEST.to_string(),
    }
}

pub fn sample_spec(name: &str) -> AppSpec {
    AppSpec {
        env_origin: usecases::EnvOrigin::default(),
        max_memory_kib: None,
        ready_probe: None,
        liveness_probe: None,
        listen_timeout_ms: None,
        stop_exit_codes: Vec::new(),
        self_responsible: false,
        priority: crate::Priority::Background,
        name: name.to_string(),
        script: "/usr/bin/node".to_string(),
        args: vec!["server.js".to_string(), "--port=8080".to_string()],
        cwd: "/srv/web".to_string(),
        env: vec![EnvValue::new("PORT", "8080", usecases::EnvScope::App)],
        autorestart: true,
        min_uptime_ms: 1000,
        max_restarts: 15,
        restart_delay_ms: 40,
        max_restart_delay_ms: 15000,
        schedule: None,
        depends_on: vec!["db".to_string()],
        sandbox: sandbox_policy(
            SandboxMode::WorkspaceWrite,
            ReadScope::Minimal,
            false,
            &["/srv/web"],
        ),
    }
}

pub fn sample_runtime(name: &str) -> ProcessRuntime {
    ProcessRuntime {
        pm_id: 3,
        name: name.to_string(),
        pid: Some(SAMPLE_PID),
        status: ProcessStatus::Online,
        restart_time: 2,
        unstable_restarts: 1,
        created_at_ms: CREATED_AT_MS,
        started_at_ms: Some(STARTED_AT_MS),
        identity: Some(sample_identity()),
        pending_restart: false,
        supervised_restart: false,
        liveness_failures: 0,
        schedule_armed: true,
        restart_due_at_ms: None,
    }
}

pub fn sample_record(name: &str) -> ProcessRecord {
    ProcessRecord {
        spec: sample_spec(name),
        runtime: sample_runtime(name),
    }
}

pub fn stopped_record(name: &str) -> ProcessRecord {
    ProcessRecord {
        spec: sample_spec(name),
        runtime: ProcessRuntime {
            pid: None,
            status: ProcessStatus::Stopped,
            started_at_ms: None,
            identity: None,
            ..sample_runtime(name)
        },
    }
}
