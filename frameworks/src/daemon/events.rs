use adapters::{DaemonCommand, ExitOutcome, Readiness, ResolvedSpecs};

#[derive(Debug)]
pub enum DaemonEvent {
    Command(DaemonCommand),
    Resolved {
        command: DaemonCommand,
        keys: Vec<String>,
        specs: ResolvedSpecs,
    },
    Exited {
        name: String,
        generation: u64,
        outcome: ExitOutcome,
    },
    Restart {
        name: String,
    },
    Fire {
        name: String,
        fire_at_ms: u64,
    },
    ForceKill {
        name: String,
        generation: u64,
        pid: u32,
        token: Option<String>,
    },
    SampleMemory,
    SampleLiveness,
    LivenessChecked {
        name: String,
        generation: u64,
        verdict: Readiness,
    },
    RotateLogs,
    Ready {
        name: String,
        generation: u64,
    },
    ReadyTimeout {
        name: String,
        generation: u64,
        reason: String,
    },
    Shutdown,
}
