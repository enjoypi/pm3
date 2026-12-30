use std::path::Path;

use mxc_sdk::v1::{
    BackendCapability, ContainerRequest, Containment, FilesystemPolicy, NetworkAction,
    NetworkEgressPolicy, NetworkIngressPolicy, NetworkPolicy, SpawnExtendedOptions, SpawnStdio,
    UiPolicy, WaitResult, available_backends, configs::ProcessContainerConfig,
    spawn_with_extended_options,
};
use thiserror::Error;

use super::{
    mxc::MxcPolicy,
    mxc_plan::{command_line, decode_policy, for_directory, private_temp, with_temp},
};

const PROCESS_CONTAINER: &str = "processcontainer";
const REQUIRED_CAPABILITIES: [BackendCapability; 2] = [
    BackendCapability::FilesystemDeniedPaths,
    BackendCapability::IngressHostLoopbackAllow,
];

#[derive(Debug, Error)]
pub enum MxcLaunchError {
    #[error("cannot read the sandbox policy pm3 passed: {0}")]
    Policy(#[from] serde_json::Error),

    #[error("cannot prepare the working directory for the sandbox: {0}")]
    Directory(#[source] std::io::Error),

    #[error("cannot launch '{program}' inside the Windows sandbox: {reason}")]
    Launch { program: String, reason: String },

    #[error("cannot follow '{program}' inside the Windows sandbox: {reason}")]
    Wait { program: String, reason: String },
}

#[must_use]
pub fn mxc_ready() -> bool {
    let backends = available_backends();
    tracing::debug!(
        name: "pm3.sandbox.backends_listed",
        { pm3.sandbox.backends = ?backends },
        "listed the Windows sandbox backends",
    );
    backends.iter().any(|found| {
        found.backend == PROCESS_CONTAINER
            && REQUIRED_CAPABILITIES
                .iter()
                .all(|needed| found.capabilities.contains(needed))
    })
}

pub fn run_confined(policy: &str, program: &str, args: &[String]) -> Result<i32, MxcLaunchError> {
    let directory = std::env::current_dir()
        .map_err(MxcLaunchError::Directory)?
        .to_string_lossy()
        .into_owned();
    let granted = for_directory(decode_policy(policy)?, &directory, &|path| {
        Path::new(path).exists()
    });
    let environment = inherited_environment();
    let temp = private_temp(&granted, &directory, &environment);
    if let Some(path) = &temp {
        std::fs::create_dir_all(path).map_err(MxcLaunchError::Directory)?;
    }
    let mut request = ContainerRequest::new(command_line(program, args));
    request.network = Some(network_policy(granted.network));
    request.filesystem = Some(filesystem_policy(granted));
    request.ui = Some(UiPolicy {
        disable: false,
        ..UiPolicy::default()
    });
    request.containment = Containment::ProcessContainer(ProcessContainerConfig::default());
    request.working_directory = Some(directory);
    request.environment = Some(with_temp(environment, temp.as_deref()));
    follow(program, request)
}

fn follow(program: &str, request: ContainerRequest) -> Result<i32, MxcLaunchError> {
    let mut options = SpawnExtendedOptions::default();
    options.stdio = SpawnStdio::Inherit;
    let mut process =
        spawn_with_extended_options(request, options).map_err(|error| MxcLaunchError::Launch {
            program: program.to_string(),
            reason: error.to_string(),
        })?;
    let unfollowed = |reason: String| MxcLaunchError::Wait {
        program: program.to_string(),
        reason,
    };
    match process.wait() {
        Ok(WaitResult::Exited(code)) => Ok(code),
        Ok(WaitResult::TimedOut) => Err(unfollowed("it timed out".to_string())),
        Err(error) => Err(unfollowed(error.to_string())),
    }
}

fn inherited_environment() -> Vec<(String, String)> {
    std::env::vars_os()
        .map(|(name, value)| {
            (
                name.to_string_lossy().into_owned(),
                value.to_string_lossy().into_owned(),
            )
        })
        .collect()
}

fn filesystem_policy(granted: MxcPolicy) -> FilesystemPolicy {
    FilesystemPolicy {
        readwrite_paths: granted.readwrite,
        readonly_paths: granted.readonly,
        denied_paths: granted.denied,
        clear_policy_on_exit: None,
    }
}

const fn network_policy(allowed: bool) -> NetworkPolicy {
    let action = if allowed {
        NetworkAction::Allow
    } else {
        NetworkAction::Deny
    };
    NetworkPolicy {
        egress: Some(NetworkEgressPolicy {
            default: Some(action),
            allow: None,
            deny: None,
        }),
        ingress: Some(NetworkIngressPolicy {
            default: Some(action),
            host_loopback: Some(action),
        }),
        runtime_config: None,
    }
}

#[cfg(test)]
#[path = "../tests/sandbox_mxc_launch_tests.rs"]
mod tests;
