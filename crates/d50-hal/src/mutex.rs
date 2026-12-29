//! Inter-process Win32 named mutex synchronizing access to the `SMBus` controller.

use crate::HalError;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

/// Global mutex shared by ENE HAL, ASUS Aura, `OpenRGB`, `HWiNFO`, and CPU-Z.
const SMBUS_MUTEX_NAME: &str = "Global\\Access_SMBUS.HTP.Method\0";

/// RAII handle guarding `Global\Access_SMBUS.HTP.Method`.
pub struct SmbusMutex {
    handle: HANDLE,
}

// SAFETY: `HANDLE` for a Win32 mutex can be closed across threads if guarded cleanly,
// though each lock guard must only be dropped on the acquiring thread.
unsafe impl Send for SmbusMutex {}
unsafe impl Sync for SmbusMutex {}

impl SmbusMutex {
    /// Opens or creates the global `SMBus` mutex without taking ownership yet.
    pub fn open() -> Result<Self, HalError> {
        let wide: Vec<u16> = SMBUS_MUTEX_NAME.encode_utf16().collect();
        // SAFETY: `wide` is NUL-terminated UTF-16. `CreateMutexW` returns a valid handle or null.
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
        if handle.is_null() {
            // SAFETY: Reads thread-local Win32 error code immediately after failed Win32 call.
            let err = unsafe { GetLastError() };
            return Err(HalError::MutexFailed(format!("Win32 error {err}")));
        }
        Ok(Self { handle })
    }

    /// Acquires the `SMBus` mutex up to `timeout`, releasing automatically when dropped.
    pub fn lock(&self, timeout: Duration) -> Result<SmbusMutexGuard<'_>, HalError> {
        let ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: `self.handle` is a valid Win32 mutex handle.
        let wait = unsafe { WaitForSingleObject(self.handle, ms) };
        if wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED {
            Ok(SmbusMutexGuard {
                handle: self.handle,
                _marker: std::marker::PhantomData,
            })
        } else {
            Err(HalError::MutexFailed(format!(
                "WaitForSingleObject returned 0x{wait:08X}"
            )))
        }
    }
}

impl Drop for SmbusMutex {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: `self.handle` was created by `CreateMutexW` and is closed once on drop.
            unsafe { CloseHandle(self.handle) };
        }
    }
}

/// Active ownership token for the global `SMBus` mutex (`!Send` so release always matches acquire thread).
pub struct SmbusMutexGuard<'a> {
    handle: HANDLE,
    _marker: std::marker::PhantomData<(*const (), &'a ())>,
}

impl Drop for SmbusMutexGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: `self.handle` was acquired on this thread via `WaitForSingleObject`.
        unsafe { ReleaseMutex(self.handle) };
    }
}
