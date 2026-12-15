// autostart.rs — Windows HKCU Run registry helper so OneDay opens on boot

use anyhow::{Context, Result};
use std::path::PathBuf;

const RUN_KEY_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "OneDay";

/// Resolve the executable path to register for auto-start.
/// If running from `target\debug\`, prefer the sibling `target\release\` executable
/// so Windows startup never launches a debug binary.
fn resolve_autostart_exe() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("Failed to locate current exe")?;
    let exe_str = exe.to_string_lossy();

    // Case-insensitive check for `\target\debug\`
    if let Some(pos) = exe_str.to_ascii_lowercase().find("\\target\\debug\\") {
        let prefix = &exe_str[..pos];
        let release_dir = PathBuf::from(prefix).join("target").join("release");
        if let Some(file_name) = exe.file_name() {
            let candidate = release_dir.join(file_name);
            if candidate.exists() {
                return Ok(candidate);
            }
        }
        let oneday_exe = release_dir.join("oneday.exe");
        if oneday_exe.exists() {
            return Ok(oneday_exe);
        }
        let one_day = release_dir.join("OneDay.exe");
        if one_day.exists() {
            return Ok(one_day);
        }
        anyhow::bail!("Release executable not built yet; skipping debug auto-start registration");
    }

    Ok(exe)
}

#[cfg(target_os = "windows")]
pub fn is_autostart_enabled() -> bool {
    // MSIX: the supported mechanism is a package startup task, not HKCU Run.
    if crate::msix::is_packaged() {
        if let Some(enabled) = crate::msix::is_startup_task_enabled() {
            return enabled;
        }
    }

    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    };

    let subkey: Vec<u16> = RUN_KEY_PATH.encode_utf16().chain(Some(0)).collect();
    let val_name: Vec<u16> = VALUE_NAME.encode_utf16().chain(Some(0)).collect();

    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut hkey).is_err()
        {
            return false;
        }
        let res = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            None,
            None,
            None,
        );
        let _ = RegCloseKey(hkey);
        res.is_ok()
    }
}

#[cfg(not(target_os = "windows"))]
pub fn is_autostart_enabled() -> bool {
    false
}

#[cfg(target_os = "windows")]
pub fn set_autostart_enabled(enabled: bool) -> Result<()> {
    // MSIX: use StartupTask (declared in Package.appxmanifest). The registry
    // Run key is not a reliable launch path for packaged apps.
    if crate::msix::is_packaged() {
        crate::msix::set_startup_task_enabled(enabled)?;
        return Ok(());
    }

    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_SET_VALUE, REG_SZ,
    };

    let subkey: Vec<u16> = RUN_KEY_PATH.encode_utf16().chain(Some(0)).collect();
    let val_name: Vec<u16> = VALUE_NAME.encode_utf16().chain(Some(0)).collect();

    if enabled {
        let exe = resolve_autostart_exe()?;
        let quoted = format!("\"{}\"", exe.display());
        let wide: Vec<u16> = quoted.encode_utf16().chain(Some(0)).collect();

        unsafe {
            let mut hkey = HKEY::default();
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
            .ok()
            .context("Failed to open HKCU Run registry key")?;

            let bytes = std::slice::from_raw_parts(
                wide.as_ptr() as *const u8,
                wide.len() * std::mem::size_of::<u16>(),
            );
            let res = RegSetValueExW(
                hkey,
                PCWSTR(val_name.as_ptr()),
                0,
                REG_SZ,
                Some(bytes),
            );
            let _ = RegCloseKey(hkey);
            res.ok().context("Failed to write autostart registry value")?;
        }
    } else {
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
            .is_ok()
            {
                let _ = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
                let _ = RegCloseKey(hkey);
            }
        }
    }

    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn set_autostart_enabled(_enabled: bool) -> Result<()> {
    Ok(())
}
