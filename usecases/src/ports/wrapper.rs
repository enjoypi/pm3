use entities::SandboxPolicy;
use thiserror::Error;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WrappedCommand {
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Debug, Eq, PartialEq, Error)]
pub enum SandboxError {
    #[error(
        "cannot confine app '{app}': no usable sandbox backend on this platform, install bubblewrap on Linux, update Windows 11 to build 26100.9550 / 26200.9550 or later, or set sandbox mode to danger-full-access"
    )]
    NoBackend { app: String },

    #[error(
        "cannot confine app '{app}': sandbox listen ports are supported only by the macOS seatbelt backend, bubblewrap and the Windows backend cannot open a host port without the whole network"
    )]
    ListenUnsupported { app: String },

    #[error(
        "cannot confine app '{app}': the Windows sandbox backend cannot grant sandbox read 'full', use 'minimal' with readable_roots"
    )]
    FullReadUnsupported { app: String },

    #[error(
        "cannot confine app '{app}': the Windows sandbox backend refuses the batch file '{program}', run it as the arguments of cmd.exe /c"
    )]
    BatchScript { app: String, program: String },

    #[error(
        "cannot confine app '{app}': the Windows sandbox backend accepts only local paths that start with a drive letter, got '{path}'"
    )]
    UnsupportedPath { app: String, path: String },

    #[error("cannot confine app '{app}': '{program}' is not an executable file")]
    ProgramUnavailable { app: String, program: String },
}

pub trait CommandWrapper: Send + Sync {
    fn wrap(
        &self,
        app: &str,
        policy: &SandboxPolicy,
        program: &str,
        args: &[String],
    ) -> Result<WrappedCommand, SandboxError>;
}

#[cfg(test)]
#[path = "../tests/ports_wrapper_tests.rs"]
mod tests;
