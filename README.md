# SPECTRIX D50 Controller

[![CI](https://github.com/bilalmurtaza-ops/spectrix-d50/actions/workflows/ci.yml/badge.svg)](https://github.com/bilalmurtaza-ops/spectrix-d50/actions/workflows/ci.yml)
[![Latest Release](https://img.shields.io/github/v/release/bilalmurtaza-ops/spectrix-d50?style=flat-square&color=dc2626)](https://github.com/bilalmurtaza-ops/spectrix-d50/releases/latest)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D4?style=flat-square)](#)
[![Rust](https://img.shields.io/badge/Built%20with-Rust%20%2B%20WebView2-000000?style=flat-square&logo=rust)](#)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg?style=flat-square)](LICENSE)

An ultra-lightweight, zero-telemetry Rust + WebView2 controller engineered specifically for **ADATA XPG SPECTRIX D50 DDR4 RGB** memory modules (`AX4U36008G18I-BT50` / dual 8-LED ENE Aura controllers).

Built as a clean-room architectural replacement after a deep binary and Electron audit of XPG Prime v1.8.0.0 (`1,005.72 MB` on disk across install + AppData + HAL files), preserving the signature dark-crimson XPG Prime desktop aesthetic while eliminating cloud login gates, Google Analytics telemetry, background wallpapers, unrelated peripheral drivers, and continuous SMBus polling bugs.

---

## Comparison: XPG Prime v1.8.0.0 vs `spectrix-d50`

| Metric / Capability | XPG Prime v1.8.0.0 (Audited) | `spectrix-d50` (Measured v1.0.0) |
|---|---|---|
| **Installed + AppData Footprint** | `1,005.72 MB` (`709.29 MB` `app.asar` + `163.14 MB` AppData) | **`1.65 MB`** (`1,729,024 B`) single `.exe` + **`793 B`** `profiles.json` (`54.8 KB` embedded UI bundle) |
| **Runtime Architecture** | Electron + Angular 9 + Node.js native `.node` addons + `xpgservice.exe` | Native Rust (`tao` + `wry` Edge WebView2) + zero-framework strict TypeScript |
| **Idle Tray Footprint (`--minimized`)** | Persistent Chromium renderer + helper processes | **`2.88 MB` Private** (`14.14 MB` Working Set), **`0` WebView2 child processes**, **`0.00 s` CPU** over 5 s |
| **Static Mode SMBus Polling Bug** | Polls `Synchronize()` every `850 ms` forever (`ENE_HAL.js:319` `undefined < 2` bug) | `0` wakeups (`recv()` blocks infinitely in `Static` and `Off` modes) |
| **Hardware Lighting Modes** | 6 DRAM modes + `Off` + `Hardware Default` | **All 6 XPG Prime modes** + **4 unlocked ENE D50 firmware modes** (`Strobing`, `Wave`, `Glowing Yo-Yo`, `Starry Night`) + `Off` + `Hardware Default` |
| **Canvas / Software Direct Effects** | Yes (bundled in 709 MB app) | All **9 modes**, including 16-LED individual painting + WASAPI loopback 256-pt FFT `AudioReactive` |
| **Non-Volatile RAM Flash Save (`0x80A0 = 0xAA`)** | Not exposed in UI | Supported via PawnIO direct SMBus backend |
| **Kernel Driver Safety** | Ships legacy `MsIo64.sys` via sub-services | **Zero legacy `MsIo64.sys` usage** — prefers **PawnIO** (`SmbusI801.bin`, HVCI-safe) when elevated, seamless **ENE COM HAL** (`AacHal_x64.dll`) when unelevated |
| **Account Login / Telemetry / Bloat** | Cognito/ADATA OAuth, GA4, macro recorder, wallpapers, unused device plugins | **Completely removed** (100% offline, local atomic JSON profiles) |
| **Verification** | — | `cargo fmt`, `clippy -- -D warnings`, `tsc --noEmit`, **`22` unit tests passed**, live Windows 11 hardware verified on `2x8 GB AX4U36008G18I-BT50` |

---

## Features

- **Authentic XPG Prime Dark-Crimson Aesthetic**: `1200x768` frameless `#000000` / `#1E1E1E` / `#E4002B` shell with interactive 2-stick x 8-LED live SVG SPECTRIX D50 Tungsten Grey visualizer, HS color wheel, 8 quick swatches, Spectrum toggle, Speed & Brightness tracks, and 8-direction compass selector.
- **Complete Hardware Mode Support**:
  - Original XPG Prime DRAM modes: `Static`, `Breathing`, `Color Cycle`, `Rainbow Wave` (8 directions using exact `+/-330` tick inter-stick phase sync), `Comet`, `Moving Flash`
  - Unlocked Native ENE D50 Firmware modes: `Strobing` (`0x03`), `Wave` (`0x0B`), `Glowing Yo-Yo` (`0x0C`), `Starry Night` (`0x0D`)
  - `Off` (`#000000` zero-wakeup) and `Hardware Default` (`0xFF`)
  - Onboard Flash Commit (`0x80A0 = 0xAA` when using PawnIO) so boot-time RAM lighting matches your setup without software running.
- **Complete Canvas / Direct Mode (25 FPS Engine)**:
  - `Per-LED Static` (paint any of all 16 LEDs across DIMM A & DIMM B + toggle active LED mask)
  - `Color Cycle`, `Breathing`, `Color Wave` (arbitrary `0-360` deg angle + bandwidth), `Ripple`, `Fire`, `Rain`, `Reactive`, and `Audio Reactive` (zero-dependency Windows Core Audio WASAPI loopback + 256-point radix-2 FFT; audio capture thread runs **only** while `AudioReactive` is active).
- **Hardware Information & SPD/XMP 2.0 Inspector**:
  - Zero-admin Windows `GetSystemFirmwareTable("RSMB")` SMBIOS Type 17 readout (configured speed, voltage, slot locators, part number, serial)
  - Raw 512-byte JEDEC JESD21-C DDR4 SPD + Intel XMP 2.0 profile parser over PawnIO SMBus (`0x50..0x57`), plus the interactive XPG Prime OC Latency calculator (`CL`, `tRCD`, `tRP`, `tRAS`) and informational tooltips.
- **Full Profile Ecosystem & CLI**:
  - Atomic JSON persistence under `%APPDATA%\SpectrixD50\profiles.json`
  - Bidirectional import/export compatibility with original XPG Prime `XPG_DramProfile.json` exports
  - Full headless CLI for batch scripts, Scheduled Tasks, or Stream Deck integration.

---

## Architecture

The workspace is split cleanly into four single-responsibility Rust crates plus a strict TypeScript frontend bundled by `esbuild`:

```text
spectrix-d50/
├── crates/
│   ├── d50-protocol/   # Pure OS-independent color math, ENE R-B-G encoding, effect resolution,
│   │                   # ENE SMBus register map (0x8000..0x8177), and DDR4 SPD + XMP 2.0 parser
│   ├── d50-hal/        # Dual HAL backends (PawnIO SmbusI801 + ENE COM IAacLedDeviceHal),
│   │                   # Global\Access_SMBUS.HTP.Method mutex RAII, SMBIOS parser, MockBackend
│   ├── d50-engine/     # Lock-minimal lighting scheduler, 9 Canvas renderers,
│   │                   # on-demand WASAPI loopback FFT, and atomic profile CRUD
│   └── d50-app/        # Single-instance Win32 binary, headless CLI, HKCU autostart,
│                       # tray controller, custom `d50://` protocol, and on-demand WebView2
├── ui/                 # Strict zero-framework TypeScript + modular CSS (~55 KB bundled)
└── docs/
    ├── AUDIT.md        # Forensic breakdown of XPG Prime v1.8.0.0 binaries, bugs, and bloat
    └── PROTOCOL.md     # Clean-room ENE Aura DDR4 SMBus + COM HAL + SPD reference
```

### Dual Hardware Backend (`Auto`)

1. **Elevated (`PawnIO SMBus`)**: Talks directly to Intel PCH SMBus (`PCI\VEN_8086&DEV_7AA3`) through `PawnIOLib.dll` + signed `SmbusI801.bin` (`Global\Access_SMBUS.HTP.Method` synchronized). Unlocks non-volatile Flash Save (`0x80A0 = 0xAA`) and raw SPD EEPROM reads (`0x50..0x57`).
2. **Standard User (`ENE COM HAL`)**: Connects directly to the already-registered `ENE_DRAM_AIO.Hal.1` COM in-proc server (`AacHal_x64.dll`), enumerates `ENE_RGB_AURA_0_0` / `0_1` without UAC elevation, and works completely without Node.js, Electron, or `xpgservice.exe`.
3. **Mock (`--backend mock`)**: Deterministic 2x8-LED in-memory simulator for offline UI testing and CI unit tests.

---

## CLI Usage

```powershell
# Inspect active backend, detected RGB sticks, SMBIOS slots, and SPD/XMP 2.0 profiles
spectrix-d50.exe --list --dump-spd

# Set Static color immediately (persists to active profile)
spectrix-d50.exe --static #DC4DDF --brightness 100

# Apply hardware Rainbow Wave (8 directions supported)
spectrix-d50.exe --mode rainbow-wave --speed 60 --direction lower-right --brightness 80

# Apply Spectrum Breathing or Comet
spectrix-d50.exe --mode breathing --spectrum --speed 50
spectrix-d50.exe --mode comet --color #E4002B --direction back-and-forth

# Commit current hardware registers to onboard RAM flash (requires Administrator + PawnIO)
spectrix-d50.exe --static #DC4DDF --save-flash

# Switch saved profile or turn LEDs off
spectrix-d50.exe --profile "User 1"
spectrix-d50.exe --off

# Start tray daemon without opening the GUI window
spectrix-d50.exe --minimized
```

Run `spectrix-d50.exe --help` for the complete flag reference.

---

## Building From Source

All CI builds, `clippy -- -D warnings`, `rustfmt`, `tsc --noEmit`, unit tests, and release binaries are automated via GitHub Actions on `windows-latest` (`.github/workflows/ci.yml` & `.github/workflows/release.yml`).

To build locally on Windows x64 with Node.js >= 20 and Rust >= 1.82 (`x86_64-pc-windows-msvc`):

```powershell
cd ui
npm ci
npm run typecheck
npm run build
cd ..

cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --bin spectrix-d50
```

Output executable: `target\release\spectrix-d50.exe`. WebView2 runtime ships built-in on Windows 11.

---

## Documentation

- [XPG Prime v1.8.0.0 Forensic Audit](docs/AUDIT.md) — Exact file sizes, reverse-engineered bugs, and bloated service dependency map.
- [ENE Aura DDR4 Protocol Reference](docs/PROTOCOL.md) — Register map, bank swap choreography, R-B-G color encoding, COM vtable slots, PawnIO SMBus IOCTL ABI, and SPD/XMP 2.0 offsets.

---

## License

Released under the [MIT License](LICENSE). Clean-room implementation with zero proprietary ADATA/XPG binaries, DLLs, fonts, or image assets redistributed.
