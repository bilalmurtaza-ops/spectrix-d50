//! Headless CLI interface for `spectrix-d50.exe`.

use clap::{Parser, ValueEnum};
use d50_engine::ProfileStore;
use d50_hal::{
    create_backend, is_process_elevated, is_xpg_prime_running, read_smbios_memory_devices,
    BackendKind, DramHal,
};
use d50_protocol::effect::resolve_hardware_command;
use d50_protocol::{
    HardwareConfig, HardwareMode, LightingMode, LinearDirection, Rgb, WaveDirection,
};
use std::io::Write;
use std::process::ExitCode;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliBackend {
    Auto,
    Pawnio,
    EneCom,
    Mock,
}

impl From<CliBackend> for BackendKind {
    fn from(value: CliBackend) -> Self {
        match value {
            CliBackend::Auto => Self::Auto,
            CliBackend::Pawnio => Self::PawnIo,
            CliBackend::EneCom => Self::EneCom,
            CliBackend::Mock => Self::Mock,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliMode {
    Off,
    Static,
    Breathing,
    ColorCycle,
    RainbowWave,
    Comet,
    MovingFlash,
    Strobing,
    Wave,
    GlowingYoYo,
    StarryNight,
    HardwareDefault,
}

impl From<CliMode> for HardwareMode {
    fn from(value: CliMode) -> Self {
        match value {
            CliMode::Off => Self::Off,
            CliMode::Static => Self::Static,
            CliMode::Breathing => Self::Breathing,
            CliMode::ColorCycle => Self::ColorCycle,
            CliMode::RainbowWave => Self::RainbowWave,
            CliMode::Comet => Self::Comet,
            CliMode::MovingFlash => Self::MovingFlash,
            CliMode::Strobing => Self::Strobing,
            CliMode::Wave => Self::Wave,
            CliMode::GlowingYoYo => Self::GlowingYoYo,
            CliMode::StarryNight => Self::StarryNight,
            CliMode::HardwareDefault => Self::HardwareDefault,
        }
    }
}

/// Ultra-lightweight controller for ADATA XPG SPECTRIX D50 DDR4 RGB RAM.
#[derive(Debug, Parser)]
#[allow(clippy::doc_markdown)]
#[command(name = "spectrix-d50", version, about)]
pub struct CliArgs {
    /// Start minimized in the Windows system tray without launching WebView2.
    #[arg(long)]
    pub minimized: bool,

    /// Override hardware backend selection.
    #[arg(long, value_enum)]
    pub backend: Option<CliBackend>,

    /// Enumerate detected ENE RGB RAM sticks and SMBIOS Type 17 memory slots.
    #[arg(long)]
    pub list: bool,

    /// Read and decode physical DDR4 SPD + Intel XMP 2.0 profiles (requires PawnIO Admin).
    #[arg(long)]
    pub dump_spd: bool,

    /// Set Static solid color immediately (hex RGB, e.g. `#DC4DDF`).
    #[arg(long, value_name = "HEX")]
    pub r#static: Option<String>,

    /// Set hardware lighting effect mode.
    #[arg(long, value_enum)]
    pub mode: Option<CliMode>,

    /// RGB hex color for color-capable modes (`#RRGGBB`).
    #[arg(long, value_name = "HEX")]
    pub color: Option<String>,

    /// Brightness percentage (`0..=100`).
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=100))]
    pub brightness: Option<u8>,

    /// Animation speed percentage (`0..=100`).
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=100))]
    pub speed: Option<u8>,

    /// Direction (`downward`, `upward`, `right-to-left`, `left-to-right`, `lower-left`, `lower-right`, `upper-left`, `upper-right`, or `default`, `opposite`, `back-and-forth`).
    #[arg(long, value_name = "DIR")]
    pub direction: Option<String>,

    /// Enable Spectrum rainbow sub-mode for Breathing, Comet, or Moving Flash.
    #[arg(long)]
    pub spectrum: bool,

    /// Turn all DRAM LEDs off (`#000000`).
    #[arg(long)]
    pub off: bool,

    /// Apply a saved profile by exact name or numeric ID.
    #[arg(long, value_name = "NAME_OR_ID")]
    pub profile: Option<String>,

    /// Persist the current hardware configuration to RAM onboard flash (`0x80A0 = 0xAA`).
    #[arg(long)]
    pub save_flash: bool,
}

impl CliArgs {
    /// Returns `true` when any one-shot CLI action is requested instead of starting the GUI/tray daemon.
    pub fn is_headless_command(&self) -> bool {
        self.list
            || self.dump_spd
            || self.r#static.is_some()
            || self.mode.is_some()
            || self.color.is_some()
            || self.brightness.is_some()
            || self.speed.is_some()
            || self.direction.is_some()
            || self.spectrum
            || self.off
            || self.profile.is_some()
            || self.save_flash
    }
}

/// Executes headless CLI commands and returns process exit status.
pub fn run_cli(args: &CliArgs) -> ExitCode {
    match execute_cli(args) {
        Ok(()) => {
            let _ = std::io::stdout().flush();
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("error: {msg}");
            let _ = std::io::stderr().flush();
            ExitCode::FAILURE
        }
    }
}

fn execute_cli(args: &CliArgs) -> Result<(), String> {
    let cfg_dir = ProfileStore::config_dir();
    let settings = ProfileStore::load_settings(&cfg_dir);
    let mut store = ProfileStore::load_from_dir(&cfg_dir);
    let backend_kind = args.backend.map_or(settings.backend, BackendKind::from);

    let hal = create_backend(backend_kind).map_err(|e| format!("HAL init failed: {e}"))?;

    if args.list {
        print_list(hal.as_ref());
    }
    if args.dump_spd {
        print_spd(hal.as_ref());
    }

    if let Some(ref target) = args.profile {
        let id = if let Ok(parsed_id) = target.parse::<u32>() {
            parsed_id
        } else {
            store
                .profiles
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(target))
                .map(|p| p.id)
                .ok_or_else(|| format!("profile `{target}` not found"))?
        };
        store.select(id).map_err(|e| e.to_string())?;
        let lighting = store.active().lighting.clone();
        apply_cli_lighting(hal.as_ref(), &lighting)?;
        store.save_to_dir(&cfg_dir).map_err(|e| e.to_string())?;
        println!("Applied profile `{}`", store.active().name);
    }

    let has_lighting_override = args.r#static.is_some()
        || args.mode.is_some()
        || args.color.is_some()
        || args.brightness.is_some()
        || args.speed.is_some()
        || args.direction.is_some()
        || args.spectrum
        || args.off;

    if has_lighting_override {
        let mut hw = match &store.active().lighting {
            LightingMode::Hardware(existing) => existing.clone(),
            LightingMode::Canvas(_) => HardwareConfig::default(),
        };

        if args.off {
            hw.mode = HardwareMode::Off;
        } else if let Some(ref hex) = args.r#static {
            hw.mode = HardwareMode::Static;
            hw.color = Rgb::from_hex(hex)
                .ok_or_else(|| format!("invalid hex RGB color `{hex}` (expected #RRGGBB)"))?;
            hw.spectrum = false;
        } else if let Some(mode) = args.mode {
            hw.mode = HardwareMode::from(mode);
        }

        if let Some(ref hex) = args.color {
            hw.color = Rgb::from_hex(hex)
                .ok_or_else(|| format!("invalid hex RGB color `{hex}` (expected #RRGGBB)"))?;
        }
        if let Some(b) = args.brightness {
            hw.brightness = b;
        }
        if let Some(s) = args.speed {
            hw.speed = s;
        }
        if args.spectrum {
            hw.spectrum = true;
        }
        if let Some(ref dir) = args.direction {
            if let Some(wd) = parse_wave_dir(dir) {
                hw.wave_direction = wd;
            }
            if let Some(ld) = parse_linear_dir(dir) {
                hw.linear_direction = ld;
            }
            if parse_wave_dir(dir).is_none() && parse_linear_dir(dir).is_none() {
                return Err(format!("unknown direction `{dir}`"));
            }
        }

        let mode = LightingMode::Hardware(hw);
        apply_cli_lighting(hal.as_ref(), &mode)?;
        store.update_active_lighting(mode);
        store.save_to_dir(&cfg_dir).map_err(|e| e.to_string())?;
        println!("Lighting updated via {}", hal.backend_name());
    }

    if args.save_flash {
        hal.save_to_flash()
            .map_err(|e| format!("flash save failed: {e}"))?;
        println!("Committed hardware lighting state to D50 EEPROM flash.");
    }

    Ok(())
}

fn apply_cli_lighting(hal: &dyn DramHal, lighting: &LightingMode) -> Result<(), String> {
    match lighting {
        LightingMode::Hardware(hw) => {
            let cmd = resolve_hardware_command(hw);
            hal.apply_hardware_effect(&cmd).map_err(|e| e.to_string())?;
            if cmd.needs_sync {
                hal.synchronize(&cmd, 0).map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        LightingMode::Canvas(canvas) => {
            let stick_count = hal.sticks().len().max(2);
            let frame = d50_engine::render_canvas_frame(canvas, 0.0, &[0.0; 8]);
            let mut frames = Vec::with_capacity(stick_count);
            for stick in 0..stick_count {
                let arr = if stick < 2 {
                    frame[stick]
                } else {
                    [Rgb::BLACK; d50_protocol::LEDS_PER_STICK]
                };
                frames.push(arr);
            }
            hal.apply_direct_frame(&frames).map_err(|e| e.to_string())
        }
    }
}

fn print_list(hal: &dyn DramHal) {
    let caps = hal.capabilities();
    println!("SPECTRIX D50 Controller CLI");
    println!(
        "Backend       : {} (elevated: {}, flash_save: {}, spd_read: {})",
        hal.backend_name(),
        is_process_elevated(),
        caps.supports_flash_save,
        caps.supports_spd_read
    );
    if is_xpg_prime_running() {
        println!("Warning       : XPG-Prime.exe is running and may overwrite DRAM LEDs.");
    }
    println!("Detected RGB Sticks ({}):", hal.sticks().len());
    for s in hal.sticks() {
        let addr_str = if s.smbus_addr7 > 0 {
            format!("0x{:02X}", s.smbus_addr7)
        } else {
            "COM-mapped".to_string()
        };
        println!(
            "  [{}] {} | addr={} | leds={} | chip={}",
            s.index + 1,
            s.name,
            addr_str,
            s.led_count,
            s.chip_id
        );
    }

    let smbios = read_smbios_memory_devices();
    println!("SMBIOS Type 17 Modules ({}):", smbios.len());
    for m in smbios {
        println!(
            "  {} ({}) | {} | {} | {} GB | rated {} MT/s | configured {} MT/s @ {:.2} V",
            m.device_locator,
            m.bank_locator,
            m.manufacturer,
            m.part_number,
            m.size_mb / 1024,
            m.speed_mts,
            m.configured_speed_mts,
            f32::from(m.configured_voltage_mv) / 1000.0
        );
    }
}

fn print_spd(hal: &dyn DramHal) {
    match hal.read_spd_modules() {
        Ok(modules) if modules.is_empty() => {
            println!("No DDR4 SPD EEPROMs responded on 0x50..0x57.");
        }
        Ok(modules) => {
            for (idx, m) in modules.iter().enumerate() {
                println!(
                    "SPD Slot #{}: {} | {} | S/N {} | {} GB {}",
                    idx + 1,
                    m.manufacturer,
                    m.part_number,
                    m.serial_hex,
                    m.capacity_gb,
                    m.xpg_model_hint.as_deref().unwrap_or("")
                );
                for p in &m.profiles {
                    println!(
                        "  - {:<18} {:>4} MT/s  {}  tRC={}  {:.2} V",
                        p.name,
                        p.frequency_mts,
                        p.primary_timings_string(),
                        p.trc,
                        p.voltage_v
                    );
                }
            }
        }
        Err(err) => {
            println!("Direct SPD readout unavailable: {err}");
            println!("Tip: Run from an Administrator terminal (`--backend pawnio`) for raw EEPROM access.");
        }
    }
}

fn parse_wave_dir(raw: &str) -> Option<WaveDirection> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "downward" | "down" | "0" => Some(WaveDirection::Downward),
        "upward" | "up" | "1" => Some(WaveDirection::Upward),
        "right-to-left" | "right_to_left" | "rtl" | "2" => Some(WaveDirection::RightToLeft),
        "left-to-right" | "left_to_right" | "ltr" | "3" => Some(WaveDirection::LeftToRight),
        "lower-left" | "lower_left" | "4" => Some(WaveDirection::LowerLeft),
        "lower-right" | "lower_right" | "5" => Some(WaveDirection::LowerRight),
        "upper-left" | "upper_left" | "6" => Some(WaveDirection::UpperLeft),
        "upper-right" | "upper_right" | "7" => Some(WaveDirection::UpperRight),
        _ => None,
    }
}

fn parse_linear_dir(raw: &str) -> Option<LinearDirection> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "default" | "downward" | "down" | "0" => Some(LinearDirection::Default),
        "opposite" | "upward" | "up" | "1" => Some(LinearDirection::Opposite),
        "back-and-forth" | "back_and_forth" | "bounce" | "2" => Some(LinearDirection::BackAndForth),
        _ => None,
    }
}
