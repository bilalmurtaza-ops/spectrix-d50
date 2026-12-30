//! Hardware firmware and software-canvas effect definitions and ENE parameter resolution.

use crate::color::{Rgb, SPECTRUM_STOPS};
use serde::{Deserialize, Serialize};

/// Physical addressable LEDs per XPG SPECTRIX D50 module.
pub const LEDS_PER_STICK: usize = 8;

/// Maximum DRAM modules supported on desktop platforms.
pub const MAX_STICKS: usize = 4;

/// Default synchronization period for hardware-animated modes (matches ENE HAL 850 ms cadence).
pub const SYNC_INTERVAL_MS: u64 = 850;

/// ENE hardware frame clock resolution (30 ticks per millisecond).
pub const TICKS_PER_MS: f64 = 30.0;

/// Phase shift in ticks per stick used to turn vertical animations into horizontal/diagonal waves.
pub const WAVE_PHASE_SHIFT_TICKS: i32 = 330;

/// Minimum wait after starting a synchronized hardware effect before the first sync write,
/// placing the frame counter cleanly past XPG Prime's `71 ms` wrap dead-zone.
pub const SYNC_INIT_MIN_WAIT_MS: u64 = 90;

/// Retry interval (ms) when `Synchronize` is skipped at a wrap boundary (`Ok(false)`).
pub const SYNC_RETRY_MS: u64 = 300;

/// Minimum spacing (ms) enforced between back-to-back hardware effect transitions.
pub const MIN_HW_APPLY_INTERVAL_MS: u64 = 40;

/// Minimum cooldown (ms) between non-volatile `EEPROM` flash writes (`0x80A0 = 0xAA`).
pub const FLASH_SAVE_COOLDOWN_MS: u64 = 5_000;

/// Software Direct-mode frame rate cap (`20 FPS` -> `50 ms` period for safe `SMBus` headroom).
pub const DIRECT_FPS: u64 = 20;

/// Hardware-accelerated lighting modes executed directly by the ENE microcontroller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardwareMode {
    /// All LEDs off (`Static` with `#000000`; zero CPU wakeups).
    Off,
    /// Solid single color across all LEDs (zero CPU wakeups).
    Static,
    /// Smooth pulsing fade in/out (supports custom color or Spectrum rainbow).
    Breathing,
    /// Smoothly cycles all LEDs through the full color wheel.
    ColorCycle,
    /// Multi-color traveling wave with full 8-direction phase control.
    RainbowWave,
    /// Shooting comet trail (supports custom color or Spectrum rainbow + 3 directions).
    Comet,
    /// Dual traveling pulse bursts (supports custom color or Spectrum rainbow + 3 directions).
    MovingFlash,
    /// Sharp strobe flash (unlocked native D50 firmware mode `0x03`).
    Strobing,
    /// Flowing sine wave (unlocked native D50 firmware mode `0x0B`).
    Wave,
    /// Bouncing yo-yo glow (unlocked native D50 firmware mode `0x0C`).
    GlowingYoYo,
    /// Twinkling starlight pattern (unlocked native D50 firmware mode `0x0D`).
    StarryNight,
    /// Firmware boot rainbow default (`0xFF`).
    HardwareDefault,
}

impl HardwareMode {
    /// Returns whether this mode requires periodic `Synchronize()` heartbeats.
    #[inline]
    pub const fn requires_sync(self) -> bool {
        !matches!(self, Self::Off | Self::Static | Self::HardwareDefault)
    }

    /// Returns whether this mode supports configurable lighting direction.
    #[inline]
    pub const fn supports_direction(self) -> bool {
        matches!(self, Self::RainbowWave | Self::Comet | Self::MovingFlash)
    }

    /// Returns whether the mode honors a user-chosen RGB color (unless `spectrum` is enabled).
    #[inline]
    pub const fn supports_custom_color(self) -> bool {
        matches!(
            self,
            Self::Static | Self::Breathing | Self::Comet | Self::MovingFlash | Self::Strobing
        )
    }

    /// Returns whether the mode supports toggling into Spectrum (rainbow) sub-mode.
    #[inline]
    pub const fn supports_spectrum(self) -> bool {
        matches!(self, Self::Breathing | Self::Comet | Self::MovingFlash)
    }

    /// Returns whether the mode supports animation speed control.
    #[inline]
    pub const fn supports_speed(self) -> bool {
        !matches!(self, Self::Off | Self::Static | Self::HardwareDefault)
    }
}

/// 8-way direction options for `HardwareMode::RainbowWave` (matches `DramSeries.js`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum WaveDirection {
    #[default]
    Downward = 0,
    Upward = 1,
    RightToLeft = 2,
    LeftToRight = 3,
    LowerLeft = 4,
    LowerRight = 5,
    UpperLeft = 6,
    UpperRight = 7,
}

impl WaveDirection {
    /// Converts a UI integer (`0..=7`) into a `WaveDirection`, defaulting to `Downward`.
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Upward,
            2 => Self::RightToLeft,
            3 => Self::LeftToRight,
            4 => Self::LowerLeft,
            5 => Self::LowerRight,
            6 => Self::UpperLeft,
            7 => Self::UpperRight,
            _ => Self::Downward,
        }
    }
}

/// 3-way direction options for `Comet` and `MovingFlash`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum LinearDirection {
    #[default]
    Default = 0,
    Opposite = 1,
    BackAndForth = 2,
}

impl LinearDirection {
    /// Converts a UI integer (`0..=2`) into a `LinearDirection`.
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Opposite,
            2 => Self::BackAndForth,
            _ => Self::Default,
        }
    }
}

/// Parameters for hardware-accelerated firmware lighting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareConfig {
    pub mode: HardwareMode,
    pub color: Rgb,
    /// `0..=100` percentage.
    pub brightness: u8,
    /// `1..=100` percentage (snaps to `[1, 25, 50, 75, 100]` for ENE `[-2..=+2]`).
    pub speed: u8,
    /// When `true` on `Breathing`, `Comet`, or `MovingFlash`, selects rainbow firmware variant.
    pub spectrum: bool,
    pub wave_direction: WaveDirection,
    pub linear_direction: LinearDirection,
}

impl Default for HardwareConfig {
    fn default() -> Self {
        Self {
            mode: HardwareMode::Static,
            color: Rgb::DEFAULT_ORCHID,
            brightness: 100,
            speed: 50,
            spectrum: false,
            wave_direction: WaveDirection::Downward,
            linear_direction: LinearDirection::Default,
        }
    }
}

/// Software-driven Canvas / Direct-mode effects (all 9 modes from XPG Prime Canvas).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CanvasMode {
    /// Individual color control for all 16 LEDs across Stick 1 and Stick 2.
    PerLedStatic,
    /// Multi-stop smooth color cycle.
    ColorCycle,
    /// Multi-stop breathing pulse.
    Breathing,
    /// Arbitrary-angle (`0..=360`°) multi-stop directional wave across both sticks.
    ColorWave,
    /// Expanding concentric ripple bursts.
    Ripple,
    /// Flickering ember simulation rising along each stick.
    Fire,
    /// Falling raindrops across the two sticks.
    Rain,
    /// Reactive pulse surge pattern.
    Reactive,
    /// Real-time WASAPI loopback audio spectrum visualizer across 8 vertical LED bands.
    AudioReactive,
}

/// Configuration for software-rendered 16-LED Direct / Canvas lighting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanvasConfig {
    pub mode: CanvasMode,
    /// Per-LED custom colors for up to 2 sticks × 8 LEDs (`16` entries).
    pub per_led: Vec<Rgb>,
    /// Mask of enabled LEDs (`true` = illuminated, `false` = blacked out).
    pub active_mask: Vec<bool>,
    /// Custom multi-stop gradient palette (up to 12 stops).
    pub palette: Vec<Rgb>,
    /// Use full 12-stop spectrum palette instead of `palette`.
    pub spectrum: bool,
    /// Brightness (`0..=100`).
    pub brightness: u8,
    /// Animation speed (`1..=100`).
    pub speed: u8,
    /// Wave direction angle in degrees (`0..=360`).
    pub angle: u16,
    /// Wave bandwidth percentage (`10..=200`).
    pub bandwidth: u8,
    /// Audio gain sensitivity (`25..=300`%).
    pub audio_sensitivity: u16,
}

impl Default for CanvasConfig {
    fn default() -> Self {
        Self {
            mode: CanvasMode::ColorWave,
            per_led: vec![Rgb::CRIMSON; LEDS_PER_STICK * 2],
            active_mask: vec![true; LEDS_PER_STICK * 2],
            palette: SPECTRUM_STOPS[0..3].to_vec(),
            spectrum: true,
            brightness: 80,
            speed: 50,
            angle: 90,
            bandwidth: 50,
            audio_sensitivity: 100,
        }
    }
}

/// Top-level lighting configuration stored in a user profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LightingMode {
    Hardware(HardwareConfig),
    Canvas(CanvasConfig),
}

impl Default for LightingMode {
    fn default() -> Self {
        Self::Hardware(HardwareConfig::default())
    }
}

/// Exact resolved ENE HAL / `SMBus` parameters ready for dispatch to hardware sticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedHwCommand {
    /// ENE `IAacLedDevice` effect ID (`1..=13` or `255`).
    pub hal_effect_id: u32,
    /// Brightness-scaled RGB color to broadcast across the stick.
    pub scaled_color: Rgb,
    /// ENE speed parameter in `-2..=+2` (`2` = slowest, `0` = normal, `-2` = fastest).
    pub speed_i8: i8,
    /// ENE direction register (`0`, `1`, or `2`).
    pub direction: u8,
    /// Phase shift in ticks applied per stick index (`stick_idx * phase_shift_ticks`).
    pub phase_shift_ticks: i32,
    /// True if hardware uses rainbow/spectrum colors instead of `scaled_color`.
    pub is_rainbow: bool,
    /// True if periodic `Synchronize()` heartbeats are required.
    pub needs_sync: bool,
}

/// Converts a UI speed (`0..=100`) to ENE's signed 5-step speed `[-2..=+2]`.
///
/// XPG Prime stores `[0/1, 25, 50, 75, 100]` and computes `2 - speed / 25`,
/// where negative numbers accelerate the controller's tick divider.
#[inline]
pub const fn ui_speed_to_ene_i8(speed_pct: u8) -> i8 {
    let clamped = if speed_pct > 100 { 100 } else { speed_pct };
    let step = match clamped {
        0..=12 => 0,
        13..=37 => 1,
        38..=62 => 2,
        63..=87 => 3,
        _ => 4,
    };
    2 - step
}

/// Resolves a high-level `HardwareConfig` into exact ENE HAL / `SMBus` parameters.
pub fn resolve_hardware_command(cfg: &HardwareConfig) -> ResolvedHwCommand {
    let scaled_color = match cfg.mode {
        HardwareMode::Off => Rgb::BLACK,
        _ => cfg.color.scale_brightness(cfg.brightness),
    };
    let speed_i8 = if cfg.mode.supports_speed() {
        ui_speed_to_ene_i8(cfg.speed).clamp(-2, 2)
    } else {
        0
    };

    match cfg.mode {
        HardwareMode::Off => ResolvedHwCommand {
            hal_effect_id: 1,
            scaled_color: Rgb::BLACK,
            speed_i8: 0,
            direction: 0,
            phase_shift_ticks: 0,
            is_rainbow: false,
            needs_sync: false,
        },
        HardwareMode::Static => ResolvedHwCommand {
            hal_effect_id: 1,
            scaled_color,
            speed_i8: 0,
            direction: 0,
            phase_shift_ticks: 0,
            is_rainbow: false,
            needs_sync: false,
        },
        HardwareMode::Breathing => ResolvedHwCommand {
            hal_effect_id: if cfg.spectrum { 6 } else { 2 },
            scaled_color,
            speed_i8,
            direction: 0,
            phase_shift_ticks: 0,
            is_rainbow: cfg.spectrum,
            needs_sync: true,
        },
        HardwareMode::Strobing => ResolvedHwCommand {
            hal_effect_id: 3,
            scaled_color,
            speed_i8,
            direction: 0,
            phase_shift_ticks: 0,
            is_rainbow: false,
            needs_sync: true,
        },
        HardwareMode::ColorCycle => ResolvedHwCommand {
            hal_effect_id: 4,
            scaled_color,
            speed_i8,
            direction: 0,
            phase_shift_ticks: 0,
            is_rainbow: true,
            needs_sync: true,
        },
        HardwareMode::RainbowWave => {
            let (hal_id, dir, shift) = match cfg.wave_direction {
                WaveDirection::Downward => (5, 0, 0),
                WaveDirection::Upward => (5, 1, 0),
                WaveDirection::RightToLeft => (4, 0, WAVE_PHASE_SHIFT_TICKS),
                WaveDirection::LeftToRight => (4, 0, -WAVE_PHASE_SHIFT_TICKS),
                WaveDirection::LowerLeft => (5, 0, WAVE_PHASE_SHIFT_TICKS),
                WaveDirection::LowerRight => (5, 0, -WAVE_PHASE_SHIFT_TICKS),
                WaveDirection::UpperLeft => (5, 1, WAVE_PHASE_SHIFT_TICKS),
                WaveDirection::UpperRight => (5, 1, -WAVE_PHASE_SHIFT_TICKS),
            };
            ResolvedHwCommand {
                hal_effect_id: hal_id,
                scaled_color,
                speed_i8,
                direction: dir,
                phase_shift_ticks: shift,
                is_rainbow: true,
                needs_sync: true,
            }
        }
        HardwareMode::Comet => ResolvedHwCommand {
            hal_effect_id: if cfg.spectrum { 8 } else { 7 },
            scaled_color,
            speed_i8,
            direction: cfg.linear_direction as u8,
            phase_shift_ticks: 0,
            is_rainbow: cfg.spectrum,
            needs_sync: true,
        },
        HardwareMode::MovingFlash => ResolvedHwCommand {
            hal_effect_id: if cfg.spectrum { 10 } else { 9 },
            scaled_color,
            speed_i8,
            direction: cfg.linear_direction as u8,
            phase_shift_ticks: 0,
            is_rainbow: cfg.spectrum,
            needs_sync: true,
        },
        HardwareMode::Wave => ResolvedHwCommand {
            hal_effect_id: 11,
            scaled_color,
            speed_i8,
            direction: 0,
            phase_shift_ticks: 0,
            is_rainbow: true,
            needs_sync: true,
        },
        HardwareMode::GlowingYoYo => ResolvedHwCommand {
            hal_effect_id: 12,
            scaled_color,
            speed_i8,
            direction: 0,
            phase_shift_ticks: 0,
            is_rainbow: true,
            needs_sync: true,
        },
        HardwareMode::StarryNight => ResolvedHwCommand {
            hal_effect_id: 13,
            scaled_color,
            speed_i8,
            direction: 0,
            phase_shift_ticks: 0,
            is_rainbow: true,
            needs_sync: true,
        },
        HardwareMode::HardwareDefault => ResolvedHwCommand {
            hal_effect_id: 255,
            scaled_color,
            speed_i8: 0,
            direction: 0,
            phase_shift_ticks: 0,
            is_rainbow: true,
            needs_sync: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_and_off_never_sync() {
        let off = resolve_hardware_command(&HardwareConfig {
            mode: HardwareMode::Off,
            ..Default::default()
        });
        assert!(!off.needs_sync);
        assert_eq!(off.hal_effect_id, 1);
        assert_eq!(off.scaled_color, Rgb::BLACK);

        let st = resolve_hardware_command(&HardwareConfig::default());
        assert!(!st.needs_sync);
        assert_eq!(st.hal_effect_id, 1);
        assert_eq!(st.scaled_color, Rgb::DEFAULT_ORCHID);

        let hw_default = resolve_hardware_command(&HardwareConfig {
            mode: HardwareMode::HardwareDefault,
            ..Default::default()
        });
        assert!(!hw_default.needs_sync);
        assert_eq!(hw_default.hal_effect_id, 255);
    }

    #[test]
    fn speed_curve_matches_xpg_prime() {
        assert_eq!(ui_speed_to_ene_i8(1), 2);
        assert_eq!(ui_speed_to_ene_i8(25), 1);
        assert_eq!(ui_speed_to_ene_i8(50), 0);
        assert_eq!(ui_speed_to_ene_i8(75), -1);
        assert_eq!(ui_speed_to_ene_i8(100), -2);
    }

    #[test]
    fn rainbow_wave_all_eight_directions() {
        let base = HardwareConfig {
            mode: HardwareMode::RainbowWave,
            speed: 75,
            ..Default::default()
        };
        let cases = [
            (WaveDirection::Downward, 5, 0, 0),
            (WaveDirection::Upward, 5, 1, 0),
            (WaveDirection::RightToLeft, 4, 0, 330),
            (WaveDirection::LeftToRight, 4, 0, -330),
            (WaveDirection::LowerLeft, 5, 0, 330),
            (WaveDirection::LowerRight, 5, 0, -330),
            (WaveDirection::UpperLeft, 5, 1, 330),
            (WaveDirection::UpperRight, 5, 1, -330),
        ];
        for (dir, id, hw_dir, shift) in cases {
            let mut cfg = base.clone();
            cfg.wave_direction = dir;
            let cmd = resolve_hardware_command(&cfg);
            assert_eq!(
                (cmd.hal_effect_id, cmd.direction, cmd.phase_shift_ticks),
                (id, hw_dir, shift)
            );
            assert_eq!(cmd.speed_i8, -1);
            assert!(cmd.needs_sync);
            assert!(cmd.is_rainbow);
        }
    }

    #[test]
    fn spectrum_switches_firmware_ids() {
        let breath_mono = resolve_hardware_command(&HardwareConfig {
            mode: HardwareMode::Breathing,
            spectrum: false,
            ..Default::default()
        });
        let breath_spec = resolve_hardware_command(&HardwareConfig {
            mode: HardwareMode::Breathing,
            spectrum: true,
            ..Default::default()
        });
        assert_eq!(breath_mono.hal_effect_id, 2);
        assert_eq!(breath_spec.hal_effect_id, 6);

        let comet_spec = resolve_hardware_command(&HardwareConfig {
            mode: HardwareMode::Comet,
            spectrum: true,
            linear_direction: LinearDirection::BackAndForth,
            ..Default::default()
        });
        assert_eq!(comet_spec.hal_effect_id, 8);
        assert_eq!(comet_spec.direction, 2);

        let flash_spec = resolve_hardware_command(&HardwareConfig {
            mode: HardwareMode::MovingFlash,
            spectrum: true,
            ..Default::default()
        });
        assert_eq!(flash_spec.hal_effect_id, 10);
    }
}
