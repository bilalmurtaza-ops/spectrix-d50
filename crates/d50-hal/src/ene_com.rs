//! Direct Win32 COM client for `AacHal_x64.dll` (`ENE_DRAM_AIO.Hal.1`).
//!
//! Works without Administrator privileges and requires zero Node.js or Electron runtime.
//! All COM operations run on a single dedicated worker thread with proper `CoInitializeEx` /
//! `Release` / `SysFreeString` RAII cleanup.

use crate::{DramHal, HalCapabilities, HalError, StickInfo};
use d50_protocol::spd::SpdModuleInfo;
use d50_protocol::{compute_sync_ticks, ResolvedHwCommand, Rgb, LEDS_PER_STICK};
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use windows_sys::core::{BSTR, GUID, HRESULT};
use windows_sys::Win32::Foundation::{SysFreeString, SysStringLen};
use windows_sys::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};

// Verified against `AacHal_x64.dll` and `ene_hal_wrapper.node`:
const CLSID_ENE_DRAM_AIO: GUID = GUID::from_u128(0x84D8_717B_4E1F_4607_9C1A_14E1_BDB7_B675);
const IID_IAAC_LED_DEVICE_HAL: GUID = GUID::from_u128(0xF2C8_D5B4_3854_4325_8A4F_FD7C_5072_E3B9);
const HRESULT_E_FAIL: u32 = 0x8000_4005;

type FnRelease = unsafe extern "system" fn(*mut c_void) -> u32;
type FnEnumerate = unsafe extern "system" fn(*mut c_void, *mut *mut c_void, *mut u32) -> HRESULT;
type FnGetCapability = unsafe extern "system" fn(*mut c_void, *mut BSTR) -> HRESULT;
type FnSetEffect = unsafe extern "system" fn(*mut c_void, u32, *const u32, u32) -> HRESULT;
type FnSynchronize = unsafe extern "system" fn(*mut c_void, u32, u64) -> HRESULT;
type FnSetEffectOptSpeed =
    unsafe extern "system" fn(*mut c_void, u32, *const u32, u32, u32, u32) -> HRESULT;

enum ComMsg {
    ApplyHw(ResolvedHwCommand, Sender<Result<(), HalError>>),
    ApplyDirect(Vec<[Rgb; LEDS_PER_STICK]>, Sender<Result<(), HalError>>),
    Sync(ResolvedHwCommand, f64, Sender<Result<bool, HalError>>),
    Shutdown,
}

/// Hardware backend delegating to the installed `AacHal_x64.dll` COM server.
pub struct EneComBackend {
    tx: Sender<ComMsg>,
    sticks: Vec<StickInfo>,
    worker: Option<JoinHandle<()>>,
}

impl EneComBackend {
    /// Connects to `ENE_DRAM_AIO.Hal` on a dedicated MTA thread and enumerates DRAM sticks.
    pub fn open() -> Result<Self, HalError> {
        let (init_tx, init_rx) = mpsc::channel::<Result<Vec<StickInfo>, HalError>>();
        let (cmd_tx, cmd_rx) = mpsc::channel::<ComMsg>();

        let worker = thread::Builder::new()
            .name("ene-com-worker".to_string())
            .spawn(move || com_worker_main(&init_tx, &cmd_rx))
            .map_err(|e| HalError::ComUnavailable(e.to_string()))?;

        let sticks = init_rx.recv().map_err(|_| HalError::WorkerClosed)??;
        Ok(Self {
            tx: cmd_tx,
            sticks,
            worker: Some(worker),
        })
    }
}

impl DramHal for EneComBackend {
    fn backend_name(&self) -> &'static str {
        "ENE COM HAL"
    }

    fn capabilities(&self) -> HalCapabilities {
        HalCapabilities {
            supports_flash_save: false,
            supports_spd_read: false,
            requires_elevation: false,
        }
    }

    fn sticks(&self) -> &[StickInfo] {
        &self.sticks
    }

    fn apply_hardware_effect(&self, cmd: &ResolvedHwCommand) -> Result<(), HalError> {
        let (tx, rx) = mpsc::channel();
        self.tx
            .send(ComMsg::ApplyHw(*cmd, tx))
            .map_err(|_| HalError::WorkerClosed)?;
        rx.recv().map_err(|_| HalError::WorkerClosed)?
    }

    fn apply_direct_frame(&self, frames: &[[Rgb; LEDS_PER_STICK]]) -> Result<(), HalError> {
        let (tx, rx) = mpsc::channel();
        self.tx
            .send(ComMsg::ApplyDirect(frames.to_vec(), tx))
            .map_err(|_| HalError::WorkerClosed)?;
        rx.recv().map_err(|_| HalError::WorkerClosed)?
    }

    fn synchronize(&self, cmd: &ResolvedHwCommand, elapsed_ms: f64) -> Result<bool, HalError> {
        if !cmd.needs_sync {
            return Ok(true);
        }
        let (tx, rx) = mpsc::channel();
        self.tx
            .send(ComMsg::Sync(*cmd, elapsed_ms, tx))
            .map_err(|_| HalError::WorkerClosed)?;
        rx.recv().map_err(|_| HalError::WorkerClosed)?
    }

    fn save_to_flash(&self) -> Result<(), HalError> {
        Err(HalError::Unsupported(
            "Hardware Flash Save requires PawnIO SMBus backend (run as Administrator)",
        ))
    }

    fn read_spd_modules(&self) -> Result<Vec<SpdModuleInfo>, HalError> {
        Err(HalError::Unsupported(
            "Direct SPD EEPROM readout requires PawnIO SMBus backend (SMBIOS info is still shown)",
        ))
    }
}

impl Drop for EneComBackend {
    fn drop(&mut self) {
        let _ = self.tx.send(ComMsg::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

/// Safe RAII wrapper around a raw COM interface pointer.
struct ComPtr(*mut c_void);

impl ComPtr {
    #[inline]
    unsafe fn vtable_slot<T: Copy>(&self, index: usize) -> T {
        // SAFETY: Caller guarantees `self.0` points to a valid COM object with at least `index + 1` slots.
        unsafe {
            let vtbl = *self.0.cast::<*const *const c_void>();
            let slot_ptr = vtbl.add(index).cast::<T>();
            *slot_ptr
        }
    }
}

impl Drop for ComPtr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Slot 2 on every `IUnknown` COM interface is `Release`.
            unsafe {
                let release: FnRelease = self.vtable_slot(2);
                release(self.0);
            }
        }
    }
}

struct ComInitGuard;

impl Drop for ComInitGuard {
    fn drop(&mut self) {
        // SAFETY: Paired with `CoInitializeEx` on this worker thread.
        unsafe { CoUninitialize() };
    }
}

fn com_worker_main(init_tx: &Sender<Result<Vec<StickInfo>, HalError>>, cmd_rx: &Receiver<ComMsg>) {
    // SAFETY: Initialize COM MTA on this dedicated worker thread.
    let init_hr = unsafe { CoInitializeEx(null_mut(), COINIT_MULTITHREADED as u32) };
    if init_hr < 0 {
        let _ = init_tx.send(Err(HalError::ComUnavailable(format!(
            "CoInitializeEx failed: 0x{:08X}",
            init_hr as u32
        ))));
        return;
    }
    let _co_guard = ComInitGuard;

    let mut hal_raw: *mut c_void = null_mut();
    // SAFETY: Standard `CoCreateInstance` using verified CLSID and IID.
    let hr = unsafe {
        CoCreateInstance(
            &CLSID_ENE_DRAM_AIO,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_IAAC_LED_DEVICE_HAL,
            &raw mut hal_raw,
        )
    };
    if hr < 0 || hal_raw.is_null() {
        let _ = init_tx.send(Err(HalError::ComUnavailable(format!(
            "CoCreateInstance(ENE_DRAM_AIO) failed: 0x{:08X}",
            hr as u32
        ))));
        return;
    }
    let hal = ComPtr(hal_raw);

    let mut count = 0u32;
    // SAFETY: `IAacLedDeviceHal::Enumerate` is vtable slot 3; `null_mut()` queries device count.
    let count_hr = unsafe {
        let enum_fn: FnEnumerate = hal.vtable_slot(3);
        enum_fn(hal.0, null_mut(), &raw mut count)
    };
    if count_hr < 0 || count == 0 {
        let _ = init_tx.send(Err(HalError::NoDevicesFound));
        return;
    }

    let mut raw_devs = vec![null_mut::<c_void>(); count as usize];
    // SAFETY: `raw_devs` has capacity `count`; COM fills `IAacLedDevice*` interfaces.
    let enum_hr = unsafe {
        let enum_fn: FnEnumerate = hal.vtable_slot(3);
        enum_fn(hal.0, raw_devs.as_mut_ptr(), &raw mut count)
    };
    if enum_hr < 0 {
        let _ = init_tx.send(Err(HalError::ComCall {
            op: "Enumerate",
            hr: enum_hr as u32,
        }));
        return;
    }

    let devs: Vec<ComPtr> = raw_devs
        .into_iter()
        .take(count as usize)
        .filter(|p| !p.is_null())
        .map(ComPtr)
        .collect();
    if devs.is_empty() {
        let _ = init_tx.send(Err(HalError::NoDevicesFound));
        return;
    }

    let mut infos = Vec::with_capacity(devs.len());
    for (idx, dev) in devs.iter().enumerate() {
        infos.push(query_stick_capability(dev, idx));
    }
    let _ = init_tx.send(Ok(infos.clone()));

    let mut color_scratch = Vec::<u32>::with_capacity(LEDS_PER_STICK);
    let mut tick_scratch = Vec::<u64>::with_capacity(devs.len());

    while let Ok(msg) = cmd_rx.recv() {
        match msg {
            ComMsg::ApplyHw(cmd, reply) => {
                let res = apply_hw_com(&devs, &infos, &cmd, &mut color_scratch);
                let _ = reply.send(res);
            }
            ComMsg::ApplyDirect(frames, reply) => {
                let res = apply_direct_com(&devs, &infos, &frames, &mut color_scratch);
                let _ = reply.send(res);
            }
            ComMsg::Sync(cmd, elapsed_ms, reply) => {
                let res = sync_com(&devs, &infos, &cmd, elapsed_ms, &mut tick_scratch);
                let _ = reply.send(res);
            }
            ComMsg::Shutdown => break,
        }
    }
}

fn query_stick_capability(dev: &ComPtr, idx: usize) -> StickInfo {
    let mut bstr: BSTR = null_mut();
    // SAFETY: `IAacLedDevice::GetCapability` is vtable slot 3.
    let hr = unsafe {
        let get_cap: FnGetCapability = dev.vtable_slot(3);
        get_cap(dev.0, &raw mut bstr)
    };
    if hr >= 0 && !bstr.is_null() {
        // SAFETY: `bstr` is a valid COM BSTR returned by `GetCapability` and freed below.
        let xml = unsafe {
            let len = SysStringLen(bstr) as usize;
            let slice = std::slice::from_raw_parts(bstr, len);
            let s = String::from_utf16_lossy(slice);
            SysFreeString(bstr);
            s
        };
        parse_capability_xml(&xml, idx)
    } else {
        StickInfo {
            index: idx,
            name: format!("ENE_RGB_AURA_{idx}"),
            smbus_addr7: 0,
            led_count: LEDS_PER_STICK,
            chip_id: "ENE_COM".to_string(),
        }
    }
}

fn apply_hw_com(
    devs: &[ComPtr],
    infos: &[StickInfo],
    cmd: &ResolvedHwCommand,
    colors: &mut Vec<u32>,
) -> Result<(), HalError> {
    let colorref = cmd.scaled_color.to_colorref();
    let speed_i8 = cmd.speed_i8.clamp(-2, 2);
    let speed_u32 = i32::from(speed_i8) as u32;
    let dir_u32 = if matches!(cmd.hal_effect_id, 5 | 7 | 8 | 9 | 10) {
        u32::from(cmd.direction)
    } else {
        0
    };
    let use_basic = speed_i8 == 0 && dir_u32 == 0;

    for (dev, info) in devs.iter().zip(infos.iter()) {
        colors.clear();
        colors.resize(info.led_count, colorref);
        // SAFETY: `SetEffect` is vtable slot 4; `SetEffectOptSpeed` is vtable slot 6.
        let hr = unsafe {
            if use_basic {
                let fn_set: FnSetEffect = dev.vtable_slot(4);
                fn_set(
                    dev.0,
                    cmd.hal_effect_id,
                    colors.as_ptr(),
                    colors.len() as u32,
                )
            } else {
                let fn_opt: FnSetEffectOptSpeed = dev.vtable_slot(6);
                fn_opt(
                    dev.0,
                    cmd.hal_effect_id,
                    colors.as_ptr(),
                    colors.len() as u32,
                    speed_u32,
                    dir_u32,
                )
            }
        };
        if hr < 0 {
            return Err(HalError::ComCall {
                op: "SetEffect",
                hr: hr as u32,
            });
        }
    }
    Ok(())
}

fn apply_direct_com(
    devs: &[ComPtr],
    infos: &[StickInfo],
    frames: &[[Rgb; LEDS_PER_STICK]],
    colors: &mut Vec<u32>,
) -> Result<(), HalError> {
    for (idx, (dev, info)) in devs.iter().zip(infos.iter()).enumerate() {
        let stick_leds = frames
            .get(idx)
            .copied()
            .unwrap_or([Rgb::BLACK; LEDS_PER_STICK]);
        colors.clear();
        colors.extend(
            stick_leds
                .iter()
                .take(info.led_count)
                .map(|c| c.to_colorref()),
        );
        // SAFETY: `SetEffect` (slot 4) with `effectId = 0` sets Direct/Manual per-LED colors.
        let hr = unsafe {
            let fn_set: FnSetEffect = dev.vtable_slot(4);
            fn_set(dev.0, 0, colors.as_ptr(), colors.len() as u32)
        };
        if hr < 0 {
            return Err(HalError::ComCall {
                op: "SetEffect(Manual)",
                hr: hr as u32,
            });
        }
    }
    Ok(())
}

fn sync_com(
    devs: &[ComPtr],
    infos: &[StickInfo],
    cmd: &ResolvedHwCommand,
    elapsed_ms: f64,
    tick_buf: &mut Vec<u64>,
) -> Result<bool, HalError> {
    tick_buf.clear();
    for (idx, info) in infos.iter().enumerate() {
        let shift = cmd
            .phase_shift_ticks
            .saturating_mul(i32::try_from(idx).unwrap_or(0));
        let Some(computed) = compute_sync_ticks(
            cmd.hal_effect_id,
            info.led_count,
            cmd.speed_i8,
            cmd.direction,
            shift,
            elapsed_ms,
        ) else {
            return Ok(false);
        };
        tick_buf.push(computed);
    }

    let mut all_synced = true;
    for (dev, &frame_tick) in devs.iter().zip(tick_buf.iter()) {
        // SAFETY: `IAacLedDevice::Synchronize` is vtable slot 5.
        let hr = unsafe {
            let fn_sync: FnSynchronize = dev.vtable_slot(5);
            fn_sync(dev.0, cmd.hal_effect_id, frame_tick)
        };
        if hr < 0 {
            let code = hr as u32;
            if code == HRESULT_E_FAIL {
                // `AacHal_x64.dll::AURACtrl::Sync` returns E_FAIL on boundary frames; retry cleanly.
                all_synced = false;
            } else {
                return Err(HalError::ComCall {
                    op: "Synchronize",
                    hr: code,
                });
            }
        }
    }
    Ok(all_synced)
}

/// Minimal deterministic parser for `IAacLedDevice::GetCapability` XML.
pub fn parse_capability_xml(xml: &str, idx: usize) -> StickInfo {
    let name = extract_xml_tag(xml, "name").unwrap_or_else(|| format!("ENE_RGB_AURA_{idx}"));
    let led_count = extract_xml_tag(xml, "led_count")
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&n| n > 0 && n <= 32)
        .unwrap_or(LEDS_PER_STICK);
    // XML reports 8-bit SMBus write address (e.g. `114` = 0x72 -> 7-bit 0x39).
    let addr8 = extract_xml_tag(xml, "smb_device_address")
        .and_then(|s| s.parse::<u8>().ok())
        .unwrap_or(0);
    StickInfo {
        index: idx,
        name,
        smbus_addr7: addr8 >> 1,
        led_count,
        chip_id: "ENE_COM_HAL".to_string(),
    }
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_d50_capability_xml() {
        let sample = r#"
        <?xml version="1.0" encoding="UTF-8" standalone="no" ?>
        <root><device><name>ENE_RGB_AURA_0_0</name>
        <layout><led_count>8</led_count><smb_device_address>114</smb_device_address></layout>
        </device></root>"#;
        let info = parse_capability_xml(sample, 0);
        assert_eq!(info.name, "ENE_RGB_AURA_0_0");
        assert_eq!(info.led_count, 8);
        assert_eq!(info.smbus_addr7, 0x39);
    }
}
