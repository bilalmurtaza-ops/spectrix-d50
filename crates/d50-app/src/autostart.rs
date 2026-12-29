//! HKCU Windows Run-key autostart registration (`--minimized` in tray).

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE,
    REG_SZ,
};

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0";
const VALUE_NAME: &str = "SpectrixD50Controller\0";

struct HkeyGuard(HKEY);

impl Drop for HkeyGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Handle was opened/created via `RegOpenKeyExW`/`RegCreateKeyExW`.
            unsafe { RegCloseKey(self.0) };
        }
    }
}

/// Enables or disables launching `spectrix-d50.exe --minimized` at Windows user sign-in.
pub fn set_start_with_windows(enabled: bool) -> Result<(), String> {
    let subkey: Vec<u16> = RUN_SUBKEY.encode_utf16().collect();
    let val_name: Vec<u16> = VALUE_NAME.encode_utf16().collect();

    if !enabled {
        let mut hkey: HKEY = std::ptr::null_mut();
        // SAFETY: `subkey` is NUL-terminated UTF-16.
        let rc = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_WRITE,
                &mut hkey,
            )
        };
        if rc != ERROR_SUCCESS {
            return Ok(());
        }
        let _guard = HkeyGuard(hkey);
        // SAFETY: Deletes existing value if present; ignoring non-existent entry.
        let _ = unsafe { RegDeleteValueW(hkey, val_name.as_ptr()) };
        return Ok(());
    }

    let exe_path = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let cmd = format!("\"{}\" --minimized\0", exe_path.display());
    let cmd_wide: Vec<u16> = cmd.encode_utf16().collect();
    let byte_len = (cmd_wide.len() * std::mem::size_of::<u16>()) as u32;

    let mut hkey: HKEY = std::ptr::null_mut();
    // SAFETY: Creates or opens HKCU Run key for current user.
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(format!("RegCreateKeyExW failed with error {rc}"));
    }
    let _guard = HkeyGuard(hkey);

    // SAFETY: Writes NUL-terminated UTF-16 `REG_SZ` payload.
    let set_rc = unsafe {
        RegSetValueExW(
            hkey,
            val_name.as_ptr(),
            0,
            REG_SZ,
            cmd_wide.as_ptr().cast(),
            byte_len,
        )
    };
    if set_rc != ERROR_SUCCESS {
        return Err(format!("RegSetValueExW failed with error {set_rc}"));
    }
    Ok(())
}

/// Checks whether the `SpectrixD50Controller` entry currently exists in HKCU Run.
pub fn is_start_with_windows_enabled() -> bool {
    let subkey: Vec<u16> = RUN_SUBKEY.encode_utf16().collect();
    let val_name: Vec<u16> = VALUE_NAME.encode_utf16().collect();
    let mut hkey: HKEY = std::ptr::null_mut();
    // SAFETY: `subkey` is NUL-terminated UTF-16.
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
    if rc != ERROR_SUCCESS {
        return false;
    }
    let _guard = HkeyGuard(hkey);

    let mut data_len = 0u32;
    // SAFETY: Queries size of Run entry without allocating buffer.
    let q_rc = unsafe {
        RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut data_len,
        )
    };
    q_rc == ERROR_SUCCESS && data_len > 0
}
