#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::InstallError;
#[cfg(unix)]
use crate::private_file::{OWNER_ONLY_DIR, OWNER_ONLY_FILE};

const INCOMING_SUFFIX: &str = ".incoming";
#[cfg(windows)]
const RETIRED_SUFFIX: &str = ".retired";

pub async fn back_up(paths: &[PathBuf], root: &Path, stamp: &str) -> Result<PathBuf, InstallError> {
    let dir = root.join(stamp);
    prepare_dir(root).await?;
    prepare_dir(&dir).await?;
    for path in paths {
        copy_into(path, &dir).await?;
    }
    Ok(dir)
}

pub async fn binary_matches(source: &Path, destination: &Path) -> Result<bool, InstallError> {
    let incoming = tokio::fs::read(source)
        .await
        .map_err(|error| InstallError::replace_io(source, &error))?;
    match tokio::fs::read(destination).await {
        Ok(installed) => Ok(incoming == installed),
        Err(error) => {
            if error.kind() == std::io::ErrorKind::NotFound {
                return Ok(false);
            }
            if occupied_by_directory(destination).await {
                return Ok(false);
            }
            Err(InstallError::replace_io(destination, &error))
        }
    }
}

async fn occupied_by_directory(path: &Path) -> bool {
    tokio::fs::metadata(path)
        .await
        .as_ref()
        .is_ok_and(std::fs::Metadata::is_dir)
}

pub async fn replace_binary(source: &Path, destination: &Path) -> Result<(), InstallError> {
    if let Some(parent) = destination.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| InstallError::replace_io(parent, &error))?;
    }
    let staged = staged_path(destination);
    tokio::fs::copy(source, &staged)
        .await
        .map_err(|error| InstallError::replace_io(source, &error))?;
    swap_in(&staged, destination).await
}

#[cfg(not(windows))]
async fn swap_in(staged: &Path, destination: &Path) -> Result<(), InstallError> {
    tokio::fs::rename(staged, destination)
        .await
        .map_err(|error| InstallError::replace_io(destination, &error))
}

#[cfg(windows)]
async fn swap_in(staged: &Path, destination: &Path) -> Result<(), InstallError> {
    let retired = retire_current(destination).await?;
    let moved = tokio::fs::rename(staged, destination).await;
    if let (Err(_), Some(retired)) = (&moved, &retired) {
        tokio::fs::rename(retired, destination).await.ok();
    }
    moved.map_err(|error| InstallError::replace_io(destination, &error))
}

#[cfg(windows)]
async fn retire_current(destination: &Path) -> Result<Option<PathBuf>, InstallError> {
    let occupied = tokio::fs::try_exists(destination)
        .await
        .map_err(|error| InstallError::replace_io(destination, &error))?;
    if !occupied {
        return Ok(None);
    }
    clear_retired(destination).await;
    let retired = free_retired_path(destination).await;
    tokio::fs::rename(destination, &retired)
        .await
        .map_err(|error| InstallError::replace_io(destination, &error))?;
    Ok(Some(retired))
}

#[cfg(windows)]
async fn clear_retired(destination: &Path) {
    let prefix = retired_path(destination, 0).to_string_lossy().into_owned();
    let parent = destination.parent().unwrap_or(destination);
    let Ok(mut entries) = tokio::fs::read_dir(parent).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if path.to_string_lossy().starts_with(&prefix) {
            tokio::fs::remove_file(&path).await.ok();
        }
    }
}

#[cfg(windows)]
async fn free_retired_path(destination: &Path) -> PathBuf {
    let mut slot = 0;
    loop {
        let candidate = retired_path(destination, slot);
        if !matches!(tokio::fs::try_exists(&candidate).await, Ok(true)) {
            return candidate;
        }
        slot += 1;
    }
}

#[cfg(windows)]
fn retired_path(destination: &Path, slot: u32) -> PathBuf {
    if slot == 0 {
        return crate::fs_util::with_suffix(destination, RETIRED_SUFFIX);
    }
    crate::fs_util::with_suffix(destination, &format!("{RETIRED_SUFFIX}.{slot}"))
}

async fn prepare_dir(path: &Path) -> Result<(), InstallError> {
    tokio::fs::create_dir_all(path)
        .await
        .map_err(|error| InstallError::backup_directory(path, &error))?;
    restrict_dir(path).await
}

async fn copy_into(path: &Path, dir: &Path) -> Result<(), InstallError> {
    match tokio::fs::try_exists(path).await {
        Ok(true) => {}
        Ok(false) => return Ok(()),
        Err(error) => return Err(InstallError::backup_io(path, &error)),
    }
    let Some(name) = path.file_name() else {
        return Err(InstallError::backup(path, "has no file name".to_string()));
    };
    let target = dir.join(name);
    tokio::fs::copy(path, &target)
        .await
        .map_err(|error| InstallError::backup_io(path, &error))?;
    restrict_file(&target).await
}

#[cfg(unix)]
async fn restrict_dir(path: &Path) -> Result<(), InstallError> {
    tokio::fs::set_permissions(path, std::fs::Permissions::from_mode(OWNER_ONLY_DIR))
        .await
        .map_err(|error| InstallError::backup_directory(path, &error))
}

#[cfg(not(unix))]
#[expect(
    clippy::unused_async,
    reason = "NTFS user directories are already per-user; the signature stays uniform"
)]
async fn restrict_dir(_path: &Path) -> Result<(), InstallError> {
    Ok(())
}

#[cfg(unix)]
async fn restrict_file(path: &Path) -> Result<(), InstallError> {
    tokio::fs::set_permissions(path, std::fs::Permissions::from_mode(OWNER_ONLY_FILE))
        .await
        .map_err(|error| InstallError::backup_io(path, &error))
}

#[cfg(not(unix))]
#[expect(
    clippy::unused_async,
    reason = "NTFS user directories are already per-user; the signature stays uniform"
)]
async fn restrict_file(_path: &Path) -> Result<(), InstallError> {
    Ok(())
}

fn staged_path(destination: &Path) -> PathBuf {
    crate::fs_util::with_suffix(destination, INCOMING_SUFFIX)
}

#[cfg(test)]
#[path = "../tests/install_store_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "../tests/install_store_windows_tests.rs"]
mod windows_tests;
