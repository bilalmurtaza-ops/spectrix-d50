//! Hardware abstraction layer for controlling ADATA XPG SPECTRIX D50 RGB DDR4 modules.
//!
//! Two production hardware backends plus a deterministic mock backend are provided:
//! - [`PawnIoSmbusBackend`]: Direct `SMBus` control over Intel I801 via Microsoft-signed `PawnIO.sys`
//!   (supports Hardware Flash Save + direct 512-byte DDR4 SPD/XMP EEPROM reading; requires elevation).
//! - [`EneComBackend`]: Direct Win32 COM calls to `AacHal_x64.dll` (`IAacLedDeviceHal`) with zero
//!   elevation required (works out of the box when ENE DRAM HAL is installed).
//! - [`MockBackend`]: In-memory 2×8-LED SPECTRIX D50 simulator for automated tests and CI.

pub mod ene_com;
pub mod ene_smbus;
pub mod mock;
pub mod mutex;
pub mod pawnio;
pub mod smbios;

use d50_protocol::spd::SpdModuleInfo;
use d50_protocol::{ResolvedHwCommand, Rgb, LEDS_PER_STICK};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

pub use ene_com::EneComBackend;
pub use ene_smbus::PawnIoSmbusBackend;
pub use mock::MockBackend;
pub use smbios::{read_smbios_memory_devices, SmbiosMemoryDevice};

/// Hardware backend selection strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BackendKind {
    /// Prefer `PawnIO` direct `SMBus` when elevated and available; otherwise use ENE COM HAL.
    #[default]
    Auto,
    /// Force direct Intel PCH `SMBus` via `PawnIO` (`SmbusI801.bin`, requires Administrator).
    PawnIo,
    /// Force ENE Aura COM HAL (`AacHal_x64.dll`, works without Administrator).
    EneCom,
    /// In-memory 2×8-LED simulator (never touches hardware).
    Mock,
}

impl BackendKind {
    /// Human-readable short identifier for CLI/UI display.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::PawnIo => "pawnio",
            Self::EneCom => "ene-com",
            Self::Mock => "mock",
        }
    }
}

/// Capabilities exposed by the active hardware backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HalCapabilities {
    pub supports_flash_save: bool,
    pub supports_spd_read: bool,
    pub requires_elevation: bool,
}

/// Metadata describing an enumerated physical (or mocked) RGB DRAM stick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickInfo {
    pub index: usize,
    pub name: String,
    /// 7-bit I2C/`SMBus` address (`0x39`, `0x3A`, etc.), if known.
    pub smbus_addr7: u8,
    pub led_count: usize,
    pub chip_id: String,
}

/// Errors produced by HAL discovery, initialization, or hardware I/O.
#[derive(Debug, Error)]
pub enum HalError {
    #[error("PawnIO driver/library unavailable: {0}")]
    PawnIoUnavailable(String),
    #[error("PawnIO requires Administrator privileges (E_ACCESSDENIED)")]
    ElevationRequired,
    #[error("ENE COM HAL unavailable: {0}")]
    ComUnavailable(String),
    #[error("no ENE Aura DDR4 DRAM modules detected on SMBus or COM HAL")]
    NoDevicesFound,
    #[error("failed to acquire SMBus global mutex ({0})")]
    MutexFailed(String),
    #[error("SMBus transfer failed on addr 0x{addr:02X}: {detail}")]
    SmbusTransfer { addr: u8, detail: String },
    #[error("COM call `{op}` failed with HRESULT 0x{hr:08X}")]
    ComCall { op: &'static str, hr: u32 },
    #[error("operation `{0}` is not supported by the active backend")]
    Unsupported(&'static str),
    #[error("internal worker thread terminated unexpectedly")]
    WorkerClosed,
}

/// Thread-safe hardware abstraction for RGB DDR4 DRAM sticks.
pub trait DramHal: Send + Sync {
    /// Short name of the active backend (`"PawnIO SMBus"`, `"ENE COM HAL"`, or `"Mock"`).
    fn backend_name(&self) -> &'static str;

    /// Capability flags for UI gating (e.g. Flash Save button availability).
    fn capabilities(&self) -> HalCapabilities;

    /// Enumerated physical sticks in visual/bus order.
    fn sticks(&self) -> &[StickInfo];

    /// Applies a hardware firmware effect (or Static/Off) across all detected sticks.
    fn apply_hardware_effect(&self, cmd: &ResolvedHwCommand) -> Result<(), HalError>;

    /// Sends a per-LED software Direct frame (`frames[stick_idx][led_idx]`).
    fn apply_direct_frame(&self, frames: &[[Rgb; LEDS_PER_STICK]]) -> Result<(), HalError>;

    /// Synchronizes animated hardware effects using elapsed milliseconds since activation.
    ///
    /// Returns `Ok(true)` if all sticks were synchronized, `Ok(false)` if intentionally skipped
    /// inside a wrap-boundary dead-zone or safe-frame guard, or `Err` on a bus/COM failure.
    fn synchronize(&self, cmd: &ResolvedHwCommand, elapsed_ms: f64) -> Result<bool, HalError>;

    /// Commits the current hardware configuration to non-volatile EEPROM flash (`0x80A0 = 0xAA`).
    fn save_to_flash(&self) -> Result<(), HalError>;

    /// Reads and decodes physical DDR4 SPD + XMP 2.0 EEPROMs when supported.
    fn read_spd_modules(&self) -> Result<Vec<SpdModuleInfo>, HalError>;
}

/// Creates a live [`DramHal`] backend according to `kind` and current privilege level.
pub fn create_backend(kind: BackendKind) -> Result<Box<dyn DramHal>, HalError> {
    match kind {
        BackendKind::Mock => Ok(Box::new(MockBackend::new_d50_dual_stick())),
        BackendKind::PawnIo => Ok(Box::new(PawnIoSmbusBackend::open()?)),
        BackendKind::EneCom => Ok(Box::new(EneComBackend::open()?)),
        BackendKind::Auto => {
            if is_process_elevated() {
                match PawnIoSmbusBackend::open() {
                    Ok(backend) => {
                        tracing::info!("initialized PawnIO direct SMBus backend");
                        return Ok(Box::new(backend));
                    }
                    Err(err) => {
                        tracing::warn!("PawnIO unavailable ({err}); falling back to ENE COM HAL");
                    }
                }
            }
            match EneComBackend::open() {
                Ok(backend) => {
                    tracing::info!("initialized ENE COM HAL backend");
                    Ok(Box::new(backend))
                }
                Err(com_err) => {
                    if !is_process_elevated() {
                        if let Ok(backend) = PawnIoSmbusBackend::open() {
                            return Ok(Box::new(backend));
                        }
                    }
                    Err(com_err)
                }
            }
        }
    }
}

/// Returns `true` if the current process holds an elevated Administrator token.
pub fn is_process_elevated() -> bool {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle; `token` is a valid out pointer.
    let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) };
    if opened == 0 || token.is_null() {
        return false;
    }
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut returned_len = 0u32;
    // SAFETY: `token` is valid; `elevation` matches `TokenElevation` struct size.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            (&raw mut elevation).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &raw mut returned_len,
        )
    };
    // SAFETY: `token` was opened above.
    unsafe { CloseHandle(token) };
    ok != 0 && elevation.TokenIsElevated != 0
}

/// Detects whether original `XPG-Prime.exe` is running (which would fight for `SMBus` control).
pub fn is_xpg_prime_running() -> bool {
    // SAFETY: `TH32CS_SNAPPROCESS` takes a read-only snapshot of active processes.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap.is_null() || snap == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return false;
    }
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

    let mut found = false;
    // SAFETY: `snap` and `entry` with initialized `dwSize` are valid.
    if unsafe { Process32FirstW(snap, &raw mut entry) } != 0 {
        loop {
            let end = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
            if name.eq_ignore_ascii_case("XPG-Prime.exe") {
                found = true;
                break;
            }
            // SAFETY: `snap` and `entry` remain valid for enumeration.
            if unsafe { Process32NextW(snap, &raw mut entry) } == 0 {
                break;
            }
        }
    }
    // SAFETY: `snap` is a valid snapshot handle.
    unsafe { CloseHandle(snap) };
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_backend_creates_cleanly() {
        let hal = create_backend(BackendKind::Mock).expect("mock backend should always succeed");
        assert_eq!(hal.backend_name(), "Mock");
        assert_eq!(hal.sticks().len(), 2);
        assert_eq!(hal.sticks()[0].led_count, 8);
    }
}
