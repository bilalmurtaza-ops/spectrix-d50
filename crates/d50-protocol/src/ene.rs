//! ENE Aura DDR4 (`AURACtrl`) `SMBus` register layout and wire encoding.

use crate::color::Rgb;
use crate::effect::{ResolvedHwCommand, LEDS_PER_STICK};

/// `SMBus` command byte to set the 16-bit internal ENE register pointer (word, big-endian).
pub const SMBUS_CMD_SET_REG_PTR: u8 = 0x00;
/// `SMBus` command byte to write a single byte at the active register pointer.
pub const SMBUS_CMD_WRITE_BYTE: u8 = 0x01;
/// `SMBus` command byte to write a block of bytes starting at the active register pointer.
pub const SMBUS_CMD_WRITE_BLOCK: u8 = 0x03;
/// `SMBus` command byte to read a single byte at the active register pointer.
pub const SMBUS_CMD_READ_BYTE: u8 = 0x81;

/// Base 16-bit register for the 16-byte ASCII chip signature (e.g. `AUDA0-E6K5-0107`).
pub const REG_CHIP_ID_START: u16 = 0x1C00;
pub const CHIP_ID_LEN: usize = 16;

/// Direct (Manual) mode flag register (`0x01` = Direct, `0x00` = Firmware Effect).
pub const REG_DIRECT: u16 = 0x8020;
/// Hardware effect mode register (`1..=13`).
pub const REG_MODE: u16 = 0x8021;
/// Animation speed register (`i8` clamped to `-10..=+10`; smaller = faster).
pub const REG_SPEED: u16 = 0x8022;
/// Animation direction register (`0`, `1`, or `2`).
pub const REG_DIRECTION: u16 = 0x8023;
/// Global hardware brightness scaling register (`0..=9`).
pub const REG_BRIGHTNESS: u16 = 0x8029;
/// Volatile Apply register (`0x01` commits pending configuration and color bank).
pub const REG_APPLY: u16 = 0x802F;
/// Non-volatile EEPROM Flash commit register (`0xAA` persists effect across cold boots).
pub const REG_SAVE_FLASH: u16 = 0x80A0;
/// Frame synchronization trigger register (`AURACtrl::Sync`).
pub const REG_SYNC: u16 = 0x80F2;

/// Apply trigger payload byte.
pub const APPLY_VAL: u8 = 0x01;
/// Non-volatile flash save payload byte.
pub const SAVE_FLASH_VAL: u8 = 0xAA;

/// Direct-mode color bank for 8-LED ENE Aura DDR4 controllers (`chip_rev != 0x3570`).
pub const REG_DIRECT_COLORS_V2: u16 = 0x8100;
/// Effect-mode color bank for 8-LED ENE Aura DDR4 controllers (`chip_rev != 0x3570`).
pub const REG_EFFECT_COLORS_V2: u16 = 0x8160;

/// Legacy 5-LED Aura (`0x3570`) direct color bank.
pub const REG_DIRECT_COLORS_V1: u16 = 0x8000;
/// Legacy 5-LED Aura (`0x3570`) effect color bank.
pub const REG_EFFECT_COLORS_V1: u16 = 0x8010;

/// Maximum bytes written in a single `SMBus` Block Write transaction.
pub const MAX_SMBUS_BLOCK: usize = 24;

/// 7-bit I2C addresses scanned for ENE Aura DDR4 DRAM controllers.
///
/// MSI B660 boards typically expose DIMM A1/B1 at `0x39` and `0x3A` (`0x72 >> 1`, `0x74 >> 1`),
/// whereas ASUS/reference boards often map `0x70..=0x77`.
pub const PROBE_ADDR7_LIST: [u8; 16] = [
    0x39, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77,
];

/// Chip bank variant controlling color-buffer base offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EneChipVariant {
    /// Early 5-LED Aura (`0x3570`): color banks at `0x8000` / `0x8010`.
    Legacy5Led,
    /// Standard 8-LED Aura DDR4 (`0x8100` / `0x8160`, including XPG SPECTRIX D50).
    Aura8Led,
}

impl EneChipVariant {
    /// Determines chip variant from the 16-byte `0x1C00` device ID string or LED count.
    pub fn detect(chip_id: &[u8], led_count: usize) -> Self {
        if led_count <= 5 && chip_id.windows(4).any(|w| w == b"3570") {
            Self::Legacy5Led
        } else {
            Self::Aura8Led
        }
    }

    /// Returns the base register for Direct (`effectId == 0`) R-B-G color bytes.
    #[inline]
    pub const fn direct_color_reg(self) -> u16 {
        match self {
            Self::Legacy5Led => REG_DIRECT_COLORS_V1,
            Self::Aura8Led => REG_DIRECT_COLORS_V2,
        }
    }

    /// Returns the base register for Hardware-Effect R-B-G color bytes.
    #[inline]
    pub const fn effect_color_reg(self) -> u16 {
        match self {
            Self::Legacy5Led => REG_EFFECT_COLORS_V1,
            Self::Aura8Led => REG_EFFECT_COLORS_V2,
        }
    }
}

/// Validates whether a 16-byte `0x1C00` signature belongs to an ENE Aura DRAM controller.
pub fn is_valid_ene_chip_id(bytes: &[u8]) -> bool {
    bytes.starts_with(b"AUDA") || bytes.starts_with(b"AUMA") || bytes.starts_with(b"ENE")
}

/// Computes `AacHal_x64.dll`'s register `0x8029` brightness scalar (`0..=9`).
#[inline]
pub fn hw_brightness_scale(color: Rgb, is_rainbow: bool) -> u8 {
    if is_rainbow {
        return 9;
    }
    let sum = u16::from(color.r) + u16::from(color.g) + u16::from(color.b);
    ((sum / 85) as u8).min(9)
}

/// Encodes a slice of LEDs into packed ENE `R-B-G` wire bytes.
pub fn encode_rbg_strip(leds: &[Rgb]) -> Vec<u8> {
    let mut out = Vec::with_capacity(leds.len() * 3);
    for c in leds {
        out.extend_from_slice(&c.to_rbg_bytes());
    }
    out
}

/// Encoded configuration block `[0x8020, 0x8021, 0x8022, 0x8023]` + brightness `0x8029`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EneConfigRegisters {
    pub direct: u8,
    pub mode: u8,
    pub speed: i8,
    pub direction: u8,
    pub brightness_scale: u8,
}

impl EneConfigRegisters {
    /// Builds hardware-effect register payload from a `ResolvedHwCommand`.
    pub fn from_hw_command(cmd: &ResolvedHwCommand) -> Self {
        let mode = if cmd.hal_effect_id == 255 {
            5
        } else {
            (cmd.hal_effect_id & 0xFF) as u8
        };
        Self {
            direct: 0,
            mode,
            speed: cmd.speed_i8.clamp(-10, 10),
            direction: cmd.direction,
            brightness_scale: hw_brightness_scale(cmd.scaled_color, cmd.is_rainbow),
        }
    }

    /// Builds Direct (Manual) register payload.
    pub const fn direct_mode() -> Self {
        Self {
            direct: 1,
            mode: 0,
            speed: 0,
            direction: 0,
            brightness_scale: 9,
        }
    }

    /// Serializes `[REG_DIRECT..=REG_DIRECTION]` for a 4-byte block write to `0x8020`.
    #[inline]
    pub const fn config_block(self) -> [u8; 4] {
        [self.direct, self.mode, self.speed as u8, self.direction]
    }
}

/// Helper building a uniform 8-LED strip array for a single color.
#[inline]
pub const fn uniform_stick_colors(color: Rgb) -> [Rgb; LEDS_PER_STICK] {
    [color; LEDS_PER_STICK]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::{resolve_hardware_command, HardwareConfig, HardwareMode};

    #[test]
    fn chip_signature_and_variant_detection() {
        assert!(is_valid_ene_chip_id(b"AUDA0-E6K5-0107\0"));
        assert!(!is_valid_ene_chip_id(&[0xFF; 16]));
        assert_eq!(
            EneChipVariant::detect(b"AUDA0-E6K5-0107\0", 8),
            EneChipVariant::Aura8Led
        );
        assert_eq!(
            EneChipVariant::Aura8Led.direct_color_reg(),
            REG_DIRECT_COLORS_V2
        );
        assert_eq!(
            EneChipVariant::Aura8Led.effect_color_reg(),
            REG_EFFECT_COLORS_V2
        );
    }

    #[test]
    fn config_registers_encoding() {
        let cmd = resolve_hardware_command(&HardwareConfig {
            mode: HardwareMode::RainbowWave,
            speed: 100,
            ..Default::default()
        });
        let regs = EneConfigRegisters::from_hw_command(&cmd);
        assert_eq!(regs.config_block(), [0x00, 0x05, (-2i8) as u8, 0x00]);
        assert_eq!(regs.brightness_scale, 9);

        let rbg = encode_rbg_strip(&uniform_stick_colors(Rgb::new(10, 20, 30)));
        assert_eq!(rbg.len(), 24);
        assert_eq!(&rbg[0..3], &[10, 30, 20]);
    }
}
