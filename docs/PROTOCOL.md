# ENE Aura DDR4 Protocol & Dual-HAL Reference

This document summarizes the clean-room protocol findings verified against `AacHal_x64.dll` (`ENE_DRAM_AIO.Hal.1`), `OpenRGB` PawnIO Intel PCH (`SmbusI801.bin`) IOCTLs, and JEDEC JESD21-C DDR4 SPD / XMP 2.0 tables.

---

## 1. Inter-Process SMBus Synchronization

All compliant Windows RGB and monitoring utilities (`AacHal_x64.dll`, OpenRGB, HWiNFO, CPU-Z) must acquire the global named Win32 mutex before touching any PCH SMBus register:

```text
Global\Access_SMBUS.HTP.Method
```

Failure to lock this mutex risks corrupting concurrent thermal sensor reads, SPD byte-page bank selection, or ENE microcontroller pointer writes.

---

## 2. ENE Aura (`AURACtrl`) SMBus Addressing & Addressing Scheme

Each SPECTRIX D50 stick exposes a 7-bit SMBus address dynamically mapped during BIOS POST:
- Stick 1 (`DIMMA1` / `ENE_RGB_AURA_0_0`): `0x72` 8-bit (`0x39` 7-bit)
- Stick 2 (`DIMMB1` / `ENE_RGB_AURA_0_1`): `0x74` 8-bit (`0x3A` 7-bit)

Probing targets scan standard ENE Aura slots in `0x70..=0x77` (7-bit) plus `0x39..=0x3F`, verifying device presence safely before issuing register reads.

### 16-bit Register Access Over 8-bit SMBus
ENE microcontrollers expose a 16-bit register space (`0x0000..=0xFFFF`) mapped over standard SMBus byte/block commands:

1. **Set 16-bit Register Pointer (`cmd = 0x00`)**:
   Write 16-bit big-endian address `[addr_hi, addr_lo]` as a 2-byte SMBus word/block write at command `0x00` (`addr_hi` = `addr >> 8`, `addr_lo` = `addr & 0xFF`).
2. **Read/Write Register Data**:
   - **Byte Write (`cmd = 0x01`)**: Write 1 byte to current pointer (`0x8000` bank).
   - **Block Write (`cmd = 0x03`)**: Write up to `24` bytes (`8 LEDs x 3 bytes`) to sequential registers (used for `0x8100..=0x8117` Direct LED colors and `0x8160..=0x8177` Effect LED colors).
   - **Byte Read (`cmd = 0x81`)**: Read byte at current pointer (`0x1C00..=0x1C0F` chip ID).

---

## 3. Core ENE Register Map (`0x8000` Effect & Color Bank)

| Register | Purpose | Value / Notes |
|---|---|---|
| `0x1C00..0x1C0F` | Chip Signature ASCII | Identifies ENE Aura controller (e.g. `AUDA0-E6K5-0107`) |
| `0x8020` | Direct / Effect Mode Select | `0x01` = Direct (Software Canvas), `0x00` = Hardware Firmware Effect |
| `0x8021` | Hardware Effect Mode ID | `0x01` Static .. `0x0D` Starry Night, `0xFF` Hardware Default |
| `0x8022` | Animation Speed (`i8`) | `-2` (`0xFE` fastest) .. `0` (normal) .. `+2` (`0x02` slowest) |
| `0x8023` | Direction Flag | `0x00` = Normal/Downward, `0x01` = Reversed/Upward, `0x02` = Bounce |
| `0x8029` | Brightness Attenuation | Derived by `AacHal_x64.dll` from `(R + G + B) / 85` (`0..=9`) |
| `0x802F` | Effect Register Commit | Write `0x01` to apply pending effect & speed registers |
| `0x80A0` | Non-Volatile EEPROM Flash Commit | Write `0xAA` to persist current effect bank across AC power cycles |
| `0x80F2` | Frame Sync Trigger | Triggers `AURACtrl::Sync` timer synchronization |
| `0x8100..0x8117` | **Direct Mode** 8 LEDs x 3 bytes | 24 bytes in **`[R, B, G]`** byte order |
| `0x8160..0x8177` | **Effect Mode** 8 LEDs x 3 bytes | 24 bytes in **`[R, B, G]`** byte order |

### Crucial Byte-Order Quirk: `[R, B, G]`
Verified in `AacHal_x64.dll` disassembly (`ev_736612e6`): LED color triplets in `0x8100..0x8117` and `0x8160..0x8177` are stored in **`[Red, Blue, Green]`** order—**not** `[R, G, B]` or `[G, R, B]`. Swapping G and B breaks colors cleanly unless encoded properly.

---

## 4. Effect Mapping, Speed Scale & 8-Direction Rainbow Wave Math

### Speed Curve (`1..=100%` -> `-2..=+2`)
XPG Prime UI snaps percentage speeds into 5 hardware steps, inverted relative to register sign:
- Speed `100%` -> `-2` (`0xFE`, fastest)
- Speed `75%` -> `-1` (`0xFF`)
- Speed `50%` -> `0` (`0x00`, default)
- Speed `25%` -> `+1` (`0x01`)
- Speed `1%` -> `+2` (`0x02`, slowest)

### Rainbow Wave 8-Direction Phase Shift (`DramSeries.js`)
The ENE microcontroller natively animates vertical color waves along each stick. To produce **Left-to-Right**, **Right-to-Left**, and **4 Diagonal** waves across multiple sticks:
- `hal_effect_id` splits between `4` (horizontal wave / `Direction = 0` or `1`) and `5` (vertical & diagonal rainbow waves).
- Inter-stick phase offset is quantized at `30 ticks/ms` using `phase_shift_ticks = +/- 330 * stick_index` passed via `Synchronize(effect_id, base_ticks + stick_offset)`.

### Hardware Mode IDs Supported
| Mode | HAL / SMBus ID | Spectrum Sub-Mode ID | Notes |
|---|---|---|---|
| `Off` | `1` (Static `#000000`) | — | Zero periodic SMBus wakeups |
| `Static` | `1` | — | Zero periodic SMBus wakeups |
| `Breathing` | `2` | `6` (Spectrum) | Custom RGB or rainbow pulse |
| `Strobing` | `3` | — | Unlocked native D50 firmware mode |
| `Color Cycle` | `4` | — | Smooth global hue wheel |
| `Rainbow Wave` | `5` (Vertical/Diag) / `4` (L/R) | Implicit rainbow | Full 8-direction phase sync |
| `Comet` | `7` | `8` (Spectrum) | 3 linear directions |
| `Moving Flash` | `9` | `10` (Spectrum) | 3 linear directions |
| `Wave` | `11` (`0x0B`) | — | Unlocked native D50 firmware mode |
| `Glowing Yo-Yo` | `12` (`0x0C`) | — | Unlocked native D50 firmware mode |
| `Starry Night` | `13` (`0x0D`) | — | Unlocked native D50 firmware mode |
| `Hardware Default` | `255` (`0xFF`) | — | Controller power-on rainbow |

---

## 5. Dual HAL Transport ABIs

### Path 1: ENE COM HAL (`AacHal_x64.dll`) — Works Unelevated
- `CLSID_ENE_DRAM_AIO`: `{84D8717B-4E1F-4607-9C1A-14E1BDB7B675}`
- `IID_IAAC_LED_DEVICE_HAL`: `{F2C8D5B4-3854-4325-8A4F-FD7C5072E3B9}`
- `IAacLedDeviceHal::Enumerate` (vtable slot 3) returns `IAacLedDevice*` objects.
- `IAacLedDevice` vtable slots:
  - `3`: `GetCapability(BSTR* xml_out)`
  - `4`: `SetEffect(u32 effect_id, const COLORREF* colors, u32 count)` (`effect_id = 0` sets per-LED Direct/Manual colors)
  - `5`: `Synchronize(u32 effect_id, u64 tick_count)`
  - `6`: `SetEffectOptSpeed(u32 effect_id, const COLORREF* colors, u32 count, u32 speed, u32 direction)`

### Path 2: PawnIO `SmbusI801.bin` Direct SMBus — Administrator
Loaded dynamically from `PawnIOLib.dll` (`PawnIOOpen`, `PawnIOLoad`, `PawnIOExecute`, `PawnIOClose`):
- Executes `"ioctl_smbus_xfer"` inside signed `SmbusI801.bin`.
- Input buffer `[u64; 9]`: `[addr7, rw_flag, cmd, protocol, data_q0..data_q4]` (mapping 34-byte `i2c_smbus_data`).
- Output buffer `[u64; 5]`: 34-byte `i2c_smbus_data` response.

---

## 6. DDR4 SPD & XMP 2.0 Decoding (`0x50..0x57`)

With PawnIO enabled, `SmbusI801` reads both 256-byte EEPROM pages by pulsing JEDEC page-select addresses `0x36` (Page 0) and `0x37` (Page 1):
- **Byte `2`**: DRAM Type (`0x0C` = DDR4 SDRAM)
- **Bytes `320..321`**: JEDEC Bank/ID Manufacturer Code
- **Bytes `325..328`**: Module Serial Number (Hex)
- **Bytes `329..348`**: ASCII Part Number (e.g. `AX4U36008G18I-BT50`)
- **Bytes `384..386`**: Intel XMP 2.0 signature (`0x0C 0x4A`) + organization bitmask
- **Bytes `393+` / `440+`**: Profile 1 & Profile 2 MTB/FTB picosecond clock dividers, VDD voltage (`1.20 V` / `1.35 V`), `CL`, `tRCD`, `tRP`, `tRAS`, and `tRC`.
