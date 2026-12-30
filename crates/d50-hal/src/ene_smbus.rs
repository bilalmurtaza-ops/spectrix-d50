//! Direct Intel PCH `SMBus` backend for ENE Aura DDR4 sticks and DDR4 SPD EEPROMs.

use crate::mutex::SmbusMutex;
use crate::pawnio::PawnIoI801;
use crate::{DramHal, HalCapabilities, HalError, StickInfo};
use d50_protocol::ene::{
    encode_rbg_strip, is_valid_ene_chip_id, uniform_stick_colors, EneChipVariant,
    EneConfigRegisters, APPLY_VAL, CHIP_ID_LEN, MAX_SMBUS_BLOCK, PROBE_ADDR7_LIST, REG_APPLY,
    REG_BRIGHTNESS, REG_CHIP_ID_START, REG_DIRECT, REG_SAVE_FLASH, REG_SYNC, SAVE_FLASH_VAL,
    SMBUS_CMD_READ_BYTE, SMBUS_CMD_SET_REG_PTR, SMBUS_CMD_WRITE_BLOCK, SMBUS_CMD_WRITE_BYTE,
};
use d50_protocol::spd::{parse_ddr4_spd, SpdModuleInfo, DDR4_SPD_LEN};
use d50_protocol::{
    compute_sync_frame_index, compute_sync_ticks, ResolvedHwCommand, Rgb, LEDS_PER_STICK,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const MUTEX_TIMEOUT: Duration = Duration::from_millis(500);
const SPD_ADDR7_RANGE: std::ops::RangeInclusive<u8> = 0x50..=0x53;
const SPD_PAGE0_ADDR7: u8 = 0x36;
const SPD_PAGE1_ADDR7: u8 = 0x37;

#[derive(Debug, Clone)]
struct EneStickHandle {
    info: StickInfo,
    variant: EneChipVariant,
}

/// Direct hardware controller talking to ENE microcontrollers over Intel I801 `SMBus` via `PawnIO`.
pub struct PawnIoSmbusBackend {
    bus: PawnIoI801,
    mutex: SmbusMutex,
    sticks: Vec<EneStickHandle>,
    stick_infos: Vec<StickInfo>,
    in_direct_mode: AtomicBool,
}

impl PawnIoSmbusBackend {
    /// Opens `PawnIO`, acquires `Global\Access_SMBUS.HTP.Method`, and probes ENE DRAM slots.
    pub fn open() -> Result<Self, HalError> {
        let bus = PawnIoI801::open()?;
        let mutex = SmbusMutex::open()?;

        let mut sticks = Vec::new();
        {
            let _guard = mutex.lock(MUTEX_TIMEOUT)?;
            for &addr in &PROBE_ADDR7_LIST {
                if let Some(chip_id) = probe_ene_chip_id(&bus, addr) {
                    let chip_str = String::from_utf8_lossy(&chip_id)
                        .trim_matches('\0')
                        .to_string();
                    let variant = EneChipVariant::detect(&chip_id, LEDS_PER_STICK);
                    let idx = sticks.len();
                    let info = StickInfo {
                        index: idx,
                        name: format!("ENE Aura DDR4 #{idx}"),
                        smbus_addr7: addr,
                        led_count: LEDS_PER_STICK,
                        chip_id: chip_str,
                    };
                    sticks.push(EneStickHandle { info, variant });
                }
            }
        }

        if sticks.is_empty() {
            return Err(HalError::NoDevicesFound);
        }

        let stick_infos = sticks.iter().map(|s| s.info.clone()).collect();
        Ok(Self {
            bus,
            mutex,
            sticks,
            stick_infos,
            in_direct_mode: AtomicBool::new(false),
        })
    }

    fn write_ene_byte(&self, addr7: u8, reg: u16, val: u8) -> Result<(), HalError> {
        // ENE uses big-endian 16-bit register selection passed as an SMBus word.
        self.bus
            .write_word_data(addr7, SMBUS_CMD_SET_REG_PTR, reg.swap_bytes())?;
        self.bus.write_byte_data(addr7, SMBUS_CMD_WRITE_BYTE, val)
    }

    fn write_ene_block(&self, addr7: u8, base_reg: u16, bytes: &[u8]) -> Result<(), HalError> {
        for (chunk_idx, chunk) in bytes.chunks(MAX_SMBUS_BLOCK).enumerate() {
            let reg = base_reg + (chunk_idx * MAX_SMBUS_BLOCK) as u16;
            self.bus
                .write_word_data(addr7, SMBUS_CMD_SET_REG_PTR, reg.swap_bytes())?;
            self.bus
                .write_block_data(addr7, SMBUS_CMD_WRITE_BLOCK, chunk)?;
        }
        Ok(())
    }
}

impl DramHal for PawnIoSmbusBackend {
    fn backend_name(&self) -> &'static str {
        "PawnIO SMBus"
    }

    fn capabilities(&self) -> HalCapabilities {
        HalCapabilities {
            supports_flash_save: true,
            supports_spd_read: true,
            requires_elevation: true,
        }
    }

    fn sticks(&self) -> &[StickInfo] {
        &self.stick_infos
    }

    fn apply_hardware_effect(&self, cmd: &ResolvedHwCommand) -> Result<(), HalError> {
        let _guard = self.mutex.lock(MUTEX_TIMEOUT)?;
        self.in_direct_mode.store(false, Ordering::Relaxed);
        let regs = EneConfigRegisters::from_hw_command(cmd);
        let strip = uniform_stick_colors(cmd.scaled_color);
        let color_bytes = encode_rbg_strip(&strip);

        for stick in &self.sticks {
            let addr = stick.info.smbus_addr7;
            self.write_ene_block(addr, REG_DIRECT, &regs.config_block())?;
            self.write_ene_byte(addr, REG_BRIGHTNESS, regs.brightness_scale)?;
            if !cmd.is_rainbow {
                self.write_ene_block(addr, stick.variant.effect_color_reg(), &color_bytes)?;
            }
            self.write_ene_byte(addr, REG_APPLY, APPLY_VAL)?;
        }
        Ok(())
    }

    fn apply_direct_frame(&self, frames: &[[Rgb; LEDS_PER_STICK]]) -> Result<(), HalError> {
        let _guard = self.mutex.lock(MUTEX_TIMEOUT)?;
        let regs = EneConfigRegisters::direct_mode();
        let already_direct = self.in_direct_mode.load(Ordering::Relaxed);

        let write_outcome: Result<(), HalError> = (|| {
            for (i, stick) in self.sticks.iter().enumerate() {
                let addr = stick.info.smbus_addr7;
                let leds = frames
                    .get(i)
                    .copied()
                    .unwrap_or([Rgb::BLACK; LEDS_PER_STICK]);
                let bytes = encode_rbg_strip(&leds);
                if !already_direct {
                    self.write_ene_block(addr, REG_DIRECT, &regs.config_block())?;
                    self.write_ene_byte(addr, REG_BRIGHTNESS, regs.brightness_scale)?;
                }
                self.write_ene_block(addr, stick.variant.direct_color_reg(), &bytes)?;
                self.write_ene_byte(addr, REG_APPLY, APPLY_VAL)?;
            }
            Ok(())
        })();
        self.in_direct_mode
            .store(write_outcome.is_ok(), Ordering::Relaxed);
        write_outcome
    }

    fn synchronize(&self, cmd: &ResolvedHwCommand, elapsed_ms: f64) -> Result<bool, HalError> {
        if !cmd.needs_sync {
            return Ok(true);
        }
        let mut stick_frames = Vec::with_capacity(self.sticks.len());
        for (idx, stick) in self.sticks.iter().enumerate() {
            let shift = cmd
                .phase_shift_ticks
                .saturating_mul(i32::try_from(idx).unwrap_or(0));
            let Some(tick) = compute_sync_ticks(
                cmd.hal_effect_id,
                stick.info.led_count,
                cmd.speed_i8,
                cmd.direction,
                shift,
                elapsed_ms,
            ) else {
                return Ok(false);
            };
            let Some(frame_idx) = compute_sync_frame_index(
                cmd.hal_effect_id,
                stick.info.led_count,
                cmd.direction,
                tick,
            ) else {
                return Ok(false);
            };
            stick_frames.push((stick.info.smbus_addr7, frame_idx));
        }

        let _guard = self.mutex.lock(MUTEX_TIMEOUT)?;
        for (addr, frame_idx) in stick_frames {
            self.write_ene_byte(addr, REG_SYNC, frame_idx)?;
        }
        Ok(true)
    }

    fn save_to_flash(&self) -> Result<(), HalError> {
        let _guard = self.mutex.lock(MUTEX_TIMEOUT)?;
        for stick in &self.sticks {
            self.write_ene_byte(stick.info.smbus_addr7, REG_SAVE_FLASH, SAVE_FLASH_VAL)?;
        }
        Ok(())
    }

    fn read_spd_modules(&self) -> Result<Vec<SpdModuleInfo>, HalError> {
        let _guard = self.mutex.lock(MUTEX_TIMEOUT)?;
        let mut modules = Vec::new();
        for addr in SPD_ADDR7_RANGE {
            if let Ok(raw) = read_ddr4_spd_eeprom(&self.bus, addr) {
                if let Ok(info) = parse_ddr4_spd(&raw) {
                    modules.push(info);
                }
            }
        }
        Ok(modules)
    }
}

fn probe_ene_chip_id(bus: &PawnIoI801, addr7: u8) -> Option<[u8; CHIP_ID_LEN]> {
    let mut out = [0u8; CHIP_ID_LEN];
    for (idx, slot) in out.iter_mut().enumerate() {
        let reg = REG_CHIP_ID_START + idx as u16;
        bus.write_word_data(addr7, SMBUS_CMD_SET_REG_PTR, reg.swap_bytes())
            .ok()?;
        *slot = bus.read_byte_data(addr7, SMBUS_CMD_READ_BYTE).ok()?;
    }
    if is_valid_ene_chip_id(&out) {
        Some(out)
    } else {
        None
    }
}

/// RAII guard restoring JEDEC DDR4 SPD page 0 (`0x36`) even if reading page 1 fails.
struct SpdPageGuard<'a> {
    bus: &'a PawnIoI801,
}

impl Drop for SpdPageGuard<'_> {
    fn drop(&mut self) {
        let _ = self.bus.write_quick(SPD_PAGE0_ADDR7);
    }
}

fn read_ddr4_spd_eeprom(bus: &PawnIoI801, addr7: u8) -> Result<[u8; DDR4_SPD_LEN], HalError> {
    let _page_guard = SpdPageGuard { bus };
    let mut raw = [0u8; DDR4_SPD_LEN];

    let _ = bus.write_quick(SPD_PAGE0_ADDR7);
    // Quick check byte 2 (0x0C == DDR4) before reading all 512 bytes.
    let dram_type = bus.read_byte_data(addr7, 2)?;
    if dram_type != 0x0C {
        return Err(HalError::SmbusTransfer {
            addr: addr7,
            detail: format!("non-DDR4 SPD byte2=0x{dram_type:02X}"),
        });
    }
    for (i, dst) in raw[0..256].iter_mut().enumerate() {
        *dst = bus.read_byte_data(addr7, i as u8)?;
    }

    let _ = bus.write_quick(SPD_PAGE1_ADDR7);
    for (i, dst) in raw[256..512].iter_mut().enumerate() {
        *dst = bus.read_byte_data(addr7, i as u8)?;
    }

    Ok(raw)
}
