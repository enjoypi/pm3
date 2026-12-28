use usecases::{CommandWrapper, SandboxError, SandboxPolicy, WrappedCommand};

use super::{
    backend::{HostSandbox, SandboxBackend},
    bwrap::bwrap_argv,
    mxc::mxc_argv,
    seatbelt::seatbelt_argv,
};
use crate::{paths::portable_path, program::resolve_executable};

#[derive(Clone, Debug)]
pub struct SandboxCommandWrapper {
    host: Option<HostSandbox>,
    minimal_read_roots: Vec<String>,
}

impl SandboxCommandWrapper {
    #[must_use]
    pub const fn new(host: Option<HostSandbox>, minimal_read_roots: Vec<String>) -> Self {
        Self {
            host,
            minimal_read_roots,
        }
    }
}

impl CommandWrapper for SandboxCommandWrapper {
    fn wrap(
        &self,
        app: &str,
        policy: &SandboxPolicy,
        program: &str,
        args: &[String],
    ) -> Result<WrappedCommand, SandboxError> {
        if policy.mode.is_unconfined() {
            return Ok(WrappedCommand {
                program: program.to_string(),
                args: args.to_vec(),
            });
        }
        let Some(host) = self.host.as_ref() else {
            return Err(SandboxError::NoBackend {
                app: app.to_string(),
            });
        };
        match host.backend {
            SandboxBackend::Seatbelt => Ok(seatbelt_argv(&host.program, policy, program, args)),
            SandboxBackend::Bwrap if !policy.listen_ports.is_empty() => {
                Err(SandboxError::ListenUnsupported {
                    app: app.to_string(),
                })
            }
            SandboxBackend::Bwrap => Ok(bwrap_argv(
                &host.program,
                &self.minimal_read_roots,
                policy,
                program,
                args,
            )),
            SandboxBackend::Mxc if resolve_executable(&portable_path(program), None).is_none() => {
                Err(SandboxError::ProgramUnavailable {
                    app: app.to_string(),
                    program: program.to_string(),
                })
            }
            SandboxBackend::Mxc => mxc_argv(&host.program, app, policy, program, args),
        }
    }
}

#[cfg(test)]
#[path = "../tests/sandbox_wrapper_tests.rs"]
mod tests;
