use std::{fs::File, io, path::Path};

use adapters::Pm3Paths;

use crate::{
    Error, Result,
    layout::{clear_runtime_files, read_pid_file},
};

#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
}

pub fn claim_instance(path: &Path) -> Result<Option<InstanceLock>> {
    match lock(path) {
        Ok(held) => Ok(Some(held)),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
        Err(error) => Err(Error::InstanceLock {
            path: path.to_string_lossy().into_owned(),
            reason: error.to_string(),
        }),
    }
}

fn lock(path: &Path) -> io::Result<InstanceLock> {
    let file = open_lock_file(path)?;
    file.try_lock()?;
    Ok(InstanceLock { _file: file })
}

#[cfg(unix)]
fn open_lock_file(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};

    std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .mode(adapters::OWNER_ONLY_FILE)
        .open(path)
        .and_then(|file| {
            file.set_permissions(std::fs::Permissions::from_mode(adapters::SWEEP_PROOF_FILE))
                .map(|()| file)
        })
}

#[cfg(not(unix))]
fn open_lock_file(path: &Path) -> io::Result<File> {
    std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
}

pub async fn clear_own_runtime_files(paths: &Pm3Paths) {
    if read_pid_file(paths).await != Some(std::process::id()) {
        log_foreign_runtime_files(paths);
        return;
    }
    clear_runtime_files(paths).await;
}

fn log_foreign_runtime_files(paths: &Pm3Paths) {
    let pid_file = paths.pid_file.to_string_lossy().into_owned();
    tracing::warn!(
        feature = "lifecycle",
        action = "remove_runtime_file",
        pid_file,
        "the runtime files name another daemon, so pm3 leaves them in place",
    );
}

#[cfg(test)]
#[path = "../tests/daemon_instance_lock_tests.rs"]
mod tests;
