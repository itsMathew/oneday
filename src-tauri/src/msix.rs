// msix.rs — package identity helpers: MSIX startup task + legacy data migration.
//
// The NSIS build behaves exactly as before (HKCU Run key, %APPDATA% DB path).
// Only code that runs with package identity (MSIX install) takes the new paths.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// TaskId declared in Package.appxmanifest (`uap5:StartupTask`).
pub const STARTUP_TASK_ID: &str = "OneDay";

/// True when the process has MSIX package identity.
#[cfg(target_os = "windows")]
pub fn is_packaged() -> bool {
    windows::ApplicationModel::Package::Current().is_ok()
}

#[cfg(not(target_os = "windows"))]
pub fn is_packaged() -> bool {
    false
}

#[cfg(target_os = "windows")]
fn startup_task() -> Result<windows::ApplicationModel::StartupTask> {
    use windows::core::HSTRING;
    use windows::ApplicationModel::StartupTask;

    StartupTask::GetAsync(&HSTRING::from(STARTUP_TASK_ID))
        .context("StartupTask.GetAsync failed (is the startupTask extension in the manifest?)")?
        .get()
        .context("StartupTask.GetAsync await failed")
}

/// Whether the packaged startup task is currently enabled.
/// Returns `None` when the API is unavailable (unpackaged builds).
pub fn is_startup_task_enabled() -> Option<bool> {
    #[cfg(target_os = "windows")]
    {
        use windows::ApplicationModel::StartupTaskState;

        if !is_packaged() {
            return None;
        }
        let task = startup_task().ok()?;
        let state = task.State().ok()?;
        return Some(matches!(
            state,
            StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy
        ));
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Enable/disable the packaged startup task.
/// `RequestEnableAsync` may surface a system consent dialog if the user
/// previously disabled the task; the returned state is the resulting truth.
pub fn set_startup_task_enabled(enabled: bool) -> Result<bool> {
    #[cfg(target_os = "windows")]
    {
        use windows::ApplicationModel::StartupTaskState;

        let task = startup_task()?;
        let state = if enabled {
            task.RequestEnableAsync()
                .context("StartupTask.RequestEnableAsync failed")?
                .get()
                .context("StartupTask.RequestEnableAsync await failed")?
        } else {
            task.Disable()
                .context("StartupTask.Disable failed")?;
            task.State().context("StartupTask.State failed")?
        };
        Ok(matches!(
            state,
            StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy
        ))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = enabled;
        Ok(false)
    }
}

/// Legacy (pre-MSIX) app data directory: `%USERPROFILE%\AppData\Roaming\com.oneday.app`.
///
/// Built from USERPROFILE rather than APPDATA on purpose: under MSIX the APPDATA
/// environment variable points into the package LocalCache, while the real legacy
/// data still lives in the unvirtualized Roaming profile.
pub fn legacy_app_data_dir() -> Option<PathBuf> {
    let profile = std::env::var_os("USERPROFILE")?;
    Some(
        PathBuf::from(profile)
            .join("AppData")
            .join("Roaming")
            .join("com.oneday.app"),
    )
}

/// One-time, non-destructive migration of the pre-MSIX SQLite DB into the
/// packaged data directory. No-op when not packaged, when the destination DB
/// already exists, or when there is no legacy DB. The source is never deleted.
pub fn migrate_legacy_data(dest_app_data_dir: &Path) -> Result<()> {
    if !is_packaged() {
        return Ok(());
    }
    let Some(legacy_dir) = legacy_app_data_dir() else {
        return Ok(());
    };
    // Do NOT compare legacy_dir with dest_app_data_dir: under MSIX both strings
    // are `%USERPROFILE%\AppData\Roaming\com.oneday.app`, but the packaged view
    // is redirected to LocalCache\Roaming. Reads of the legacy path fall through
    // to the real Roaming folder, writes go to LocalCache.
    migrate_from(&legacy_dir, dest_app_data_dir)
}

/// Testable core of the migration: copies `oneday.db` (or legacy `focus.db`)
/// plus WAL/SHM into `dest_app_data_dir`, only when the destination DB is
/// missing. Never deletes the source.
pub(crate) fn migrate_from(legacy_dir: &Path, dest_app_data_dir: &Path) -> Result<()> {
    let dest_db = dest_app_data_dir.join("oneday.db");
    if dest_db.exists() {
        return Ok(());
    }

    // Prefer oneday.db, fall back to the older focus.db name handled by db.rs.
    let legacy_db = if legacy_dir.join("oneday.db").exists() {
        legacy_dir.join("oneday.db")
    } else if legacy_dir.join("focus.db").exists() {
        legacy_dir.join("focus.db")
    } else {
        return Ok(());
    };

    std::fs::create_dir_all(dest_app_data_dir)
        .context("Failed to create packaged app data directory")?;
    std::fs::copy(&legacy_db, &dest_db).with_context(|| {
        format!(
            "Failed to copy legacy DB {:?} -> {:?}",
            legacy_db, dest_db
        )
    })?;

    // Copy WAL/SHM siblings so committed-but-not-checkpointed data survives.
    for suffix in ["-wal", "-shm"] {
        let src = PathBuf::from(format!("{}{}", legacy_db.display(), suffix));
        if src.exists() {
            let dst = PathBuf::from(format!("{}{}", dest_db.display(), suffix));
            if let Err(e) = std::fs::copy(&src, &dst) {
                eprintln!("[msix] WARN: could not copy {:?}: {e}", src);
            }
        }
    }

    eprintln!(
        "[msix] migrated legacy data {:?} -> {:?}",
        legacy_db, dest_db
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_copies_db_and_wal_once_without_deleting_source() {
        let base = std::env::temp_dir().join(format!(
            "oneday-msix-migration-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let legacy = base.join("legacy");
        let dest = base.join("dest");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("oneday.db"), b"legacy-db").unwrap();
        std::fs::write(legacy.join("oneday.db-wal"), b"legacy-wal").unwrap();

        migrate_from(&legacy, &dest).unwrap();
        assert_eq!(std::fs::read(dest.join("oneday.db")).unwrap(), b"legacy-db");
        assert_eq!(
            std::fs::read(dest.join("oneday.db-wal")).unwrap(),
            b"legacy-wal"
        );
        assert!(legacy.join("oneday.db").exists(), "source must survive");

        // Idempotent: an existing destination is never overwritten.
        std::fs::write(dest.join("oneday.db"), b"packaged-db").unwrap();
        migrate_from(&legacy, &dest).unwrap();
        assert_eq!(
            std::fs::read(dest.join("oneday.db")).unwrap(),
            b"packaged-db"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn migration_falls_back_to_focus_db() {
        let base = std::env::temp_dir().join(format!(
            "oneday-msix-migration-focus-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let legacy = base.join("legacy");
        let dest = base.join("dest");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("focus.db"), b"old-name").unwrap();

        migrate_from(&legacy, &dest).unwrap();
        assert_eq!(std::fs::read(dest.join("oneday.db")).unwrap(), b"old-name");

        let _ = std::fs::remove_dir_all(&base);
    }
}
