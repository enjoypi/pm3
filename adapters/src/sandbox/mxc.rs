use serde::{Deserialize, Serialize};
use usecases::{SandboxError, SandboxPolicy, WrappedCommand, covers_path};

const SANDBOX_SUBCOMMAND: &str = "__sandbox";
const BATCH_SUFFIXES: [&str; 2] = [".bat", ".cmd"];
const IGNORED_TAIL: [char; 2] = ['.', ' '];
const SEPARATOR: char = '\\';

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MxcPolicy {
    pub readwrite: Vec<String>,
    pub readonly: Vec<String>,
    pub denied: Vec<String>,
    pub network: bool,
}

pub fn mxc_argv(
    sandbox_program: &str,
    app: &str,
    policy: &SandboxPolicy,
    program: &str,
    args: &[String],
) -> Result<WrappedCommand, SandboxError> {
    refuse_unenforceable(app, policy)?;
    let program = runnable_path(app, program)?;
    let granted = grant(app, policy, &program)?;
    let sandbox_args = vec![
        SANDBOX_SUBCOMMAND.to_string(),
        serde_json::json!(granted).to_string(),
    ];
    Ok(super::finish_wrapped(
        sandbox_program,
        sandbox_args,
        &program,
        args,
    ))
}

#[must_use]
pub fn encloses(root: &str, path: &str) -> bool {
    covers_path(&comparable(root), &comparable(path))
}

fn comparable(path: &str) -> String {
    path.replace(SEPARATOR, "/").to_lowercase()
}

fn refuse_unenforceable(app: &str, policy: &SandboxPolicy) -> Result<(), SandboxError> {
    if !policy.listen_ports.is_empty() {
        return Err(SandboxError::ListenUnsupported {
            app: app.to_string(),
        });
    }
    if !policy.read.confines_reads() {
        return Err(SandboxError::FullReadUnsupported {
            app: app.to_string(),
        });
    }
    Ok(())
}

fn runnable_path(app: &str, program: &str) -> Result<String, SandboxError> {
    let name = program.trim_end_matches(IGNORED_TAIL).to_ascii_lowercase();
    if BATCH_SUFFIXES.iter().any(|suffix| name.ends_with(suffix)) {
        return Err(SandboxError::BatchScript {
            app: app.to_string(),
            program: program.to_string(),
        });
    }
    windows_path(app, program)
}

fn grant(app: &str, policy: &SandboxPolicy, program: &str) -> Result<MxcPolicy, SandboxError> {
    let readwrite = windows_paths(app, &policy.granted_roots())?;
    let denied = windows_paths(app, &policy.hidden_paths())?;
    let mut readonly = windows_paths(app, &policy.readable_grants())?;
    readonly.push(program.to_string());
    readonly.retain(|path| !readwrite.iter().any(|root| encloses(root, path)));
    Ok(MxcPolicy {
        readwrite,
        readonly,
        denied,
        network: policy.network,
    })
}

fn windows_paths(app: &str, paths: &[&str]) -> Result<Vec<String>, SandboxError> {
    paths.iter().map(|path| windows_path(app, path)).collect()
}

fn windows_path(app: &str, path: &str) -> Result<String, SandboxError> {
    let native = path.replace('/', "\\");
    if !is_local(native.as_bytes()) {
        return Err(SandboxError::UnsupportedPath {
            app: app.to_string(),
            path: path.to_string(),
        });
    }
    let trimmed = native.trim_end_matches(SEPARATOR);
    if trimmed.ends_with(':') {
        return Ok(format!("{trimmed}{SEPARATOR}"));
    }
    Ok(trimmed.to_string())
}

fn is_local(path: &[u8]) -> bool {
    let [drive, b':', b'\\', rest @ ..] = path else {
        return false;
    };
    drive.is_ascii_alphabetic() && !rest.contains(&b':')
}

#[cfg(test)]
#[path = "../tests/sandbox_mxc_tests.rs"]
mod tests;
