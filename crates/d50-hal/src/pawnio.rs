//! Dynamic FFI loader for Microsoft-signed `PawnIOLib.dll` and `SmbusI801.bin`.
//!
//! ABI verified directly against `PawnIOLib.dll` and `OpenRGB`'s `i2c_smbus_i801_pawnio`:
//! - `pawnio_open(*mut HANDLE) -> HRESULT`
//! - `pawnio_load(HANDLE, *const u8, usize) -> HRESULT`
//! - `pawnio_execute(HANDLE, *const c_char, *const u64, usize, *mut u64, usize, *mut usize) -> HRESULT`
//! - `pawnio_close(HANDLE) -> HRESULT`
//! - `ioctl_smbus_xfer` takes `in: [u64; 9]` and `out: [u64; 5]`, packing Linux `union i2c_smbus_data`
//!   (34 bytes) directly into `in[4..]` and `out[0..]`.

use crate::HalError;
use libloading::Library;
use std::ffi::CStr;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::HANDLE;

type FnPawnIoOpen = unsafe extern "C" fn(*mut HANDLE) -> i32;
type FnPawnIoLoad = unsafe extern "C" fn(HANDLE, *const u8, usize) -> i32;
type FnPawnIoExecute =
    unsafe extern "C" fn(HANDLE, *const i8, *const u64, usize, *mut u64, usize, *mut usize) -> i32;
type FnPawnIoClose = unsafe extern "C" fn(HANDLE) -> i32;

const HR_ACCESS_DENIED: i32 = i32::from_ne_bytes(0x8007_0005_u32.to_ne_bytes());
const IOCTL_SMBUS_XFER: &CStr = c"ioctl_smbus_xfer";

/// Linux `i2c-dev` `SMBus` transfer size/protocol codes expected by `SmbusI801.bin`.
#[repr(u64)]
#[derive(Debug, Clone, Copy)]
enum SmbusProto {
    Quick = 0,
    Byte = 1,
    ByteData = 2,
    WordData = 3,
    BlockData = 5,
}

const SMBUS_WRITE: u64 = 0;
const SMBUS_READ: u64 = 1;

/// Safe owner of an open `PawnIO` kernel session loaded with `SmbusI801.bin`.
pub struct PawnIoI801 {
    // Field drop order matters: `handle` must be closed before `_lib` is unloaded!
    handle: HANDLE,
    fn_execute: FnPawnIoExecute,
    fn_close: FnPawnIoClose,
    _lib: Library,
}

// SAFETY: PawnIO kernel handles are OS-thread-safe when serialized by our caller mutex.
unsafe impl Send for PawnIoI801 {}
unsafe impl Sync for PawnIoI801 {}

impl PawnIoI801 {
    /// Dynamically locates `PawnIOLib.dll` and `SmbusI801.bin` and initializes the driver module.
    pub fn open() -> Result<Self, HalError> {
        let dll_path = find_runtime_file("PawnIOLib.dll")?;
        let bin_path = find_runtime_file("SmbusI801.bin")?;
        let blob = std::fs::read(&bin_path).map_err(|e| {
            HalError::PawnIoUnavailable(format!("cannot read {}: {e}", bin_path.display()))
        })?;

        // SAFETY: `dll_path` points to a local signed DLL; symbols match verified PawnIOLib exports.
        let lib = unsafe { Library::new(&dll_path) }.map_err(|e| {
            HalError::PawnIoUnavailable(format!("failed to load {}: {e}", dll_path.display()))
        })?;

        let (fn_open, fn_load, fn_execute, fn_close) = unsafe {
            let open = *lib
                .get::<FnPawnIoOpen>(b"pawnio_open\0")
                .map_err(|e| HalError::PawnIoUnavailable(e.to_string()))?;
            let load = *lib
                .get::<FnPawnIoLoad>(b"pawnio_load\0")
                .map_err(|e| HalError::PawnIoUnavailable(e.to_string()))?;
            let exec = *lib
                .get::<FnPawnIoExecute>(b"pawnio_execute\0")
                .map_err(|e| HalError::PawnIoUnavailable(e.to_string()))?;
            let close = *lib
                .get::<FnPawnIoClose>(b"pawnio_close\0")
                .map_err(|e| HalError::PawnIoUnavailable(e.to_string()))?;
            (open, load, exec, close)
        };

        let mut handle: HANDLE = std::ptr::null_mut();
        // SAFETY: `handle` is valid out pointer.
        let hr = unsafe { fn_open(&raw mut handle) };
        if hr == HR_ACCESS_DENIED {
            return Err(HalError::ElevationRequired);
        }
        if hr < 0 || handle.is_null() {
            return Err(HalError::PawnIoUnavailable(format!(
                "pawnio_open failed: HRESULT 0x{:08X}",
                hr as u32
            )));
        }

        // SAFETY: `handle` is open and `blob` buffer stays valid for the duration of `pawnio_load`.
        let load_hr = unsafe { fn_load(handle, blob.as_ptr(), blob.len()) };
        if load_hr < 0 {
            // SAFETY: Close valid handle on load failure.
            unsafe { fn_close(handle) };
            return Err(HalError::PawnIoUnavailable(format!(
                "pawnio_load(SmbusI801.bin) failed: HRESULT 0x{:08X}",
                load_hr as u32
            )));
        }

        Ok(Self {
            handle,
            fn_execute,
            fn_close,
            _lib: lib,
        })
    }

    /// Executes `SmbusI801` `ioctl_smbus_xfer` with Linux `i2c_smbus_data` buffer semantics.
    fn xfer(
        &self,
        addr7: u8,
        rw: u64,
        command: u8,
        proto: SmbusProto,
        data_in: Option<&[u8; 34]>,
    ) -> Result<[u8; 34], HalError> {
        let mut in_buf = [0u64; 9];
        in_buf[0] = u64::from(addr7);
        in_buf[1] = rw;
        in_buf[2] = u64::from(command);
        in_buf[3] = proto as u64;

        if let Some(bytes) = data_in {
            // SAFETY: `in_buf[4..9]` provides 40 bytes >= 34 bytes, aligned, non-overlapping.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    bytes.as_ptr(),
                    in_buf.as_mut_ptr().add(4).cast::<u8>(),
                    34,
                );
            }
        }

        let mut out_buf = [0u64; 5];
        let mut return_size = 0usize;

        // SAFETY: `self.handle` is valid; buffers match exact 9/5 u64 ABI required by SmbusI801.
        let hr = unsafe {
            (self.fn_execute)(
                self.handle,
                IOCTL_SMBUS_XFER.as_ptr(),
                in_buf.as_ptr(),
                in_buf.len(),
                out_buf.as_mut_ptr(),
                out_buf.len(),
                &raw mut return_size,
            )
        };
        if hr < 0 {
            return Err(HalError::SmbusTransfer {
                addr: addr7,
                detail: format!("pawnio_execute HRESULT 0x{:08X}", hr as u32),
            });
        }

        let mut out_bytes = [0u8; 34];
        // SAFETY: `out_buf` is 40 bytes >= 34 bytes, non-overlapping.
        unsafe {
            std::ptr::copy_nonoverlapping(
                out_buf.as_ptr().cast::<u8>(),
                out_bytes.as_mut_ptr(),
                34,
            );
        }
        Ok(out_bytes)
    }

    /// Sends an `SMBus` Quick write (`rw = 0`, no data bytes) — used for DDR4 SPD page switching.
    pub fn write_quick(&self, addr7: u8) -> Result<(), HalError> {
        self.xfer(addr7, SMBUS_WRITE, 0, SmbusProto::Quick, None)?;
        Ok(())
    }

    /// Reads a single byte via `SMBus` Byte (`SMBUS_READ`, `I2C_SMBUS_BYTE`).
    pub fn read_byte(&self, addr7: u8) -> Result<u8, HalError> {
        let out = self.xfer(addr7, SMBUS_READ, 0, SmbusProto::Byte, None)?;
        Ok(out[0])
    }

    /// Reads a single byte via `SMBus` Read Byte Data (`cmd`, `I2C_SMBUS_BYTE_DATA`).
    pub fn read_byte_data(&self, addr7: u8, command: u8) -> Result<u8, HalError> {
        let out = self.xfer(addr7, SMBUS_READ, command, SmbusProto::ByteData, None)?;
        Ok(out[0])
    }

    /// Writes a single byte via `SMBus` Write Byte Data (`cmd`, `value`).
    pub fn write_byte_data(&self, addr7: u8, command: u8, value: u8) -> Result<(), HalError> {
        let mut payload = [0u8; 34];
        payload[0] = value;
        self.xfer(
            addr7,
            SMBUS_WRITE,
            command,
            SmbusProto::ByteData,
            Some(&payload),
        )?;
        Ok(())
    }

    /// Writes a 16-bit word via `SMBus` Write Word Data (`cmd`, little-endian word).
    pub fn write_word_data(&self, addr7: u8, command: u8, word: u16) -> Result<(), HalError> {
        let mut payload = [0u8; 34];
        let le = word.to_le_bytes();
        payload[0] = le[0];
        payload[1] = le[1];
        self.xfer(
            addr7,
            SMBUS_WRITE,
            command,
            SmbusProto::WordData,
            Some(&payload),
        )?;
        Ok(())
    }

    /// Writes up to 32 bytes via `SMBus` Block Write (`cmd`, `data.len()`, `data`).
    pub fn write_block_data(&self, addr7: u8, command: u8, data: &[u8]) -> Result<(), HalError> {
        if data.is_empty() || data.len() > 32 {
            return Err(HalError::SmbusTransfer {
                addr: addr7,
                detail: format!("invalid SMBus block length {}", data.len()),
            });
        }
        let mut payload = [0u8; 34];
        payload[0] = data.len() as u8;
        payload[1..=data.len()].copy_from_slice(data);
        self.xfer(
            addr7,
            SMBUS_WRITE,
            command,
            SmbusProto::BlockData,
            Some(&payload),
        )?;
        Ok(())
    }
}

impl Drop for PawnIoI801 {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: `self.handle` was opened by `pawnio_open` and `_lib` outlives `handle`.
            unsafe { (self.fn_close)(self.handle) };
        }
    }
}

fn find_runtime_file(filename: &str) -> Result<PathBuf, HalError> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(filename));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join(filename));
    }
    candidates.push(Path::new(r"C:\Program Files\PawnIO").join(filename));
    candidates.push(Path::new(r"C:\Program Files\PawnIO\modules").join(filename));
    candidates.push(Path::new(r"C:\Program Files\OpenRGB").join(filename));

    if let Some(found) = candidates.into_iter().find(|p| p.is_file()) {
        return Ok(found);
    }
    Err(HalError::PawnIoUnavailable(format!(
        "{filename} not found in executable directory, PawnIO, or OpenRGB directories"
    )))
}
