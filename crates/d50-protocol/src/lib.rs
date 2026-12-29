//! Pure, OS-independent protocol definitions for the XPG SPECTRIX D50 RGB DRAM.
//!
//! This crate contains:
//! - RGB/HSL color models, brightness scaling, and ENE `R-B-G` / Win32 `COLORREF` encoding
//! - Hardware firmware and software-canvas effect definitions and 8-direction phase math
//! - ENE Aura DDR4 (`AURACtrl`) `SMBus` register layout and transaction builders
//! - JEDEC DDR4 SPD (512-byte) + Intel XMP 2.0 binary decoder

pub mod color;
pub mod effect;
pub mod ene;
pub mod spd;

pub use color::{Hsl, Rgb, DEFAULT_SWATCHES, SPECTRUM_STOPS};
pub use effect::{
    resolve_hardware_command, CanvasConfig, CanvasMode, HardwareConfig, HardwareMode, LightingMode,
    LinearDirection, ResolvedHwCommand, WaveDirection, DIRECT_FPS, LEDS_PER_STICK, MAX_STICKS,
    SYNC_INTERVAL_MS, TICKS_PER_MS,
};
pub use ene::{EneChipVariant, EneConfigRegisters};
pub use spd::{parse_ddr4_spd, SpdError, SpdModuleInfo, SpdTimingProfile};
