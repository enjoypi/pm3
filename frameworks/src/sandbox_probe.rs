use adapters::{HostSandbox, SandboxBackend, SandboxProgramSet};

#[cfg(target_os = "macos")]
const PREFERRED_BACKENDS: [SandboxBackend; 1] = [SandboxBackend::Seatbelt];
#[cfg(all(unix, not(target_os = "macos")))]
const PREFERRED_BACKENDS: [SandboxBackend; 1] = [SandboxBackend::Bwrap];
#[cfg(windows)]
const PREFERRED_BACKENDS: [SandboxBackend; 1] = [SandboxBackend::Mxc];

#[must_use]
pub fn detect_host_backend(programs: &SandboxProgramSet, search_path: &str) -> Option<HostSandbox> {
    #[cfg(windows)]
    if !adapters::mxc_ready() {
        return None;
    }
    probe_backend(&|backend| backend.resolve(programs, Some(search_path)))
}

#[must_use]
pub fn probe_backend(
    resolve: &dyn Fn(SandboxBackend) -> Option<HostSandbox>,
) -> Option<HostSandbox> {
    PREFERRED_BACKENDS.into_iter().find_map(resolve)
}

#[cfg(test)]
#[path = "tests/sandbox_probe_tests.rs"]
mod tests;
