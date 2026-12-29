# XPG Prime v1.8.0.0 — Forensic Binary & Runtime Audit

This audit documents every empirical finding collected from inspecting an installed copy of **XPG Prime v1.8.0.0** alongside its live AppData state and ENE HAL dependencies on Windows 11 (`x64`) using `reverse-engineer-anything` (REA) and read-only binary inspection.

---

## 1. Storage Footprint Breakdown

Measured directly across the live XPG Prime v1.8.0.0 installation:

| Location | Contents | Measured Size |
|---|---|---|
| `C:\Program Files\XPG\XPG-Prime` | Electron shell, Chromium DLLs, `app.asar`, `.node` native addons, services | **839.28 MB** (93 files) |
| `%APPDATA%\XPG-Prime` | Cached web assets, logs, NeDB databases (`DeviceDB.db`, `PrimeRGBDB.db`) | **163.14 MB** (403 files) |
| `C:\Program Files\ENE` | `AacHal_x64.dll` and ENE Aura COM HAL components | **3.30 MB** (11 files) |
| **Total Footprint** | **Complete XPG Prime runtime footprint** | **1,005.72 MB** |

Inside `C:\Program Files\XPG\XPG-Prime\resources\app.asar`, the single ASAR archive alone measured **709.29 MB** compressed. Nearly the entire volume consists of:
- Uncompressed 3D/HD visual renders, promotional video backgrounds, and wallpaper packs for unrelated ADATA/XPG mice, keyboards, headsets, SSDs, PSUs, chassis, and laptops.
- Bundled Electron (`XPG-Prime.exe`), Chromium V8 + Blink + Skia + FFmpeg binaries, and Angular 9 vendor chunks.
- AWS Cognito OAuth user-account login stacks, Google Analytics / telemetry emitters, firmware update downloaders, and macro/gaming-profile editors.
- Legacy third-party native `.node` addons (`ene_hal_wrapper.node`, CPU-Z SDK wrappers) alongside background Windows service binaries (`xpgservice.exe`) and legacy kernel drivers (`MsIo64.sys`).

---

## 2. Live Log & Runtime Failures Observed

Direct inspection of `%APPDATA%\XPG-Prime\logs\20261229.log` revealed multiple active runtime defects and noisy polling loops during normal idle operation:

1. **Unresolved `EPERM` & `ENOENT` File Loops**: Repeated startup/device scans failing with `ENOENT: ADATA_NumberOfDevices.txt` and `EPERM` errors touching temporary `.node` extraction paths.
2. **Debug Console Spam Left in Production**: Literal `yeeeee1` and `RACE_CHECK` diagnostic markers flooding disk log files.
3. **Unhandled Null/Undefined Exceptions**: `TypeError: Cannot read property 'iEffect' of undefined` during lighting/profile state hydration.
4. **SMBus Contention Risk**: Running `XPG-Prime.exe` alongside other SMBus tools contends on DRAM SMBus slots without surfacing clear diagnostics to the user.

---

## 3. Reverse-Engineered `ENE_HAL.js` Bugs

Auditing the JavaScript/Node HAL bridge inside `app.asar` (`ENE_HAL.js`, `Dram.js`, `DramSeries.js`, `DramService.service.js`, `drampage.component.js`) uncovered structural flaws that explain XPG Prime's constant idle CPU usage and SMBus traffic:

### Bug A: Perpetual `850 ms` SMBus Polling in Static Mode
- **Root Cause (`ENE_HAL.js:319`)**: The sync timer loop guards static mode by checking `device.effectId < 2`.
- **Actual Property Name**: Device state stores `device.iEffect` (not `effectId`). Consequently, `device.effectId` evaluates to `undefined`.
- **JavaScript Coercion Result**: `undefined < 2` evaluates to **`false`**.
- **Consequence**: Even when the user selects **Static** solid color (or turns LEDs off), XPG Prime **never stops its 850 ms synchronization timer**, waking Node/Electron and issuing continuous COM/SMBus calls indefinitely!
- **Our Fix**: `d50-engine::scheduler` blocks on `rx.recv()` with no timeout whenever `HardwareMode::Off` or `HardwareMode::Static` is active -> **0 wakeups and 0.0% idle CPU**.

### Bug B: Hardcoded Firmware Mode Gating
- `AacHal_x64.dll` and the onboard ENE Aura controller physically support modes `0x01..=0x0D` + `0xFF`, including **Strobing (`0x03`)**, **Wave (`0x0B`)**, **Glowing Yo-Yo (`0x0C`)**, and **Starry Night (`0x0D`)**.
- XPG Prime's UI (`drampage.component.js`) arbitrarily limits SPECTRIX D50 users to only 6 modes (`Static`, `Breathing`, `Color Cycle`, `Rainbow Wave`, `Comet`, `Moving Flash`) plus `Off` and `Hardware Default`.
- **Our Fix**: Expose every single hardware mode verified on the controller alongside all 6 XPG Prime modes.

### Bug C: Hidden Flash Save Capability (`0x80A0 = 0xAA`)
- XPG Prime applies lighting purely to volatile ENE registers unless saved via OEM-level tools, causing modules to revert to factory rainbow on cold AC power-off unless XPG Prime boots again at login.
- **Our Fix**: Direct PawnIO SMBus access enables committing the active register bank cleanly to onboard EEPROM flash (`0x80A0 = 0xAA`).

---

## 4. Target System Hardware Profile (Reference Test Rig)

All hardware parameters were verified read-only via Windows SMBIOS Type 17, PCI device enumeration, and live COM `IAacLedDevice::GetCapability` XML inspection:

- **Memory Kit**: 2 x 8 GB ADATA XPG SPECTRIX D50 Tungsten Grey DDR4 (`AX4U36008G18I-BT50`, Dual-Rank Single-Side DIMMs in `Controller0-DIMMA1` & `Controller1-DIMMB1`)
- **Motherboard & CPU**: MSI `PRO B660M-E DDR4 (MS-7D46)` / Intel Core i5-12400F
- **SMBus Controller**: Intel PCH SMBus (`PCI\VEN_8086&DEV_7AA3`)
- **RGB Controllers Detected**:
  - Stick 0: `ENE_RGB_AURA_0_0`, `smb_device_address=114` (`0x39` 7-bit SMBus), `8` addressable LEDs
  - Stick 1: `ENE_RGB_AURA_0_1`, `smb_device_address=116` (`0x3A` 7-bit SMBus), `8` addressable LEDs
