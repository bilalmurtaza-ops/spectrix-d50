//! Pure JEDEC JESD21-C DDR4 SPD (512-byte) and Intel XMP 2.0 binary parser.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Total size of a DDR4 SPD EEPROM in bytes (two 256-byte pages).
pub const DDR4_SPD_LEN: usize = 512;

/// Errors returned while decoding a DDR4 SPD image.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SpdError {
    #[error("SPD buffer too short: expected {DDR4_SPD_LEN} bytes, got {0}")]
    TooShort(usize),
    #[error("unsupported DRAM type 0x{0:02X} (expected 0x0C DDR4)")]
    NotDdr4(u8),
}

/// Decoded timing profile (either JEDEC base or Intel XMP 2.0).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpdTimingProfile {
    pub name: String,
    /// Data rate in MT/s (2 × memory clock MHz).
    pub frequency_mts: u32,
    pub cl: u8,
    pub trcd: u8,
    pub trp: u8,
    pub tras: u8,
    pub trc: u8,
    /// Profile VDD voltage in Volts (e.g., `1.20` or `1.35`).
    pub voltage_v: f32,
}

impl SpdTimingProfile {
    /// Formats primary timings as `CL-tRCD-tRP-tRAS`.
    pub fn primary_timings_string(&self) -> String {
        format!("{}-{}-{}-{}", self.cl, self.trcd, self.trp, self.tras)
    }
}

/// Complete decoded DDR4 SPD module summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpdModuleInfo {
    pub manufacturer: String,
    pub part_number: String,
    pub serial_hex: String,
    pub capacity_gb: u32,
    pub dram_type: String,
    pub xpg_model_hint: Option<String>,
    pub profiles: Vec<SpdTimingProfile>,
}

/// Decodes a 512-byte DDR4 SPD + optional Intel XMP 2.0 block.
pub fn parse_ddr4_spd(bytes: &[u8]) -> Result<SpdModuleInfo, SpdError> {
    if bytes.len() < DDR4_SPD_LEN {
        return Err(SpdError::TooShort(bytes.len()));
    }
    if bytes[2] != 0x0C {
        return Err(SpdError::NotDdr4(bytes[2]));
    }

    let capacity_gb = decode_ddr4_capacity_gb(bytes);
    let manufacturer = decode_jedec_manufacturer(bytes[320], bytes[321]);
    let serial_hex = format!(
        "{:02X}{:02X}{:02X}{:02X}",
        bytes[325], bytes[326], bytes[327], bytes[328]
    );
    let part_raw = &bytes[329..349];
    let part_number = String::from_utf8_lossy(part_raw)
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace())
        .to_string();
    let xpg_model_hint = classify_xpg_part_number(&part_number);

    let mut profiles = Vec::new();
    if let Some(jedec) = decode_jedec_base_profile(bytes) {
        profiles.push(jedec);
    }
    // Intel XMP 2.0 magic bytes `0x0C 0x4A` at offset 384..386.
    if bytes[384] == 0x0C && bytes[385] == 0x4A {
        let org = bytes[386];
        if (org & 0x01) != 0 {
            if let Some(p1) = decode_xmp2_profile(bytes, 393, "XMP 2.0 Profile 1") {
                profiles.push(p1);
            }
        }
        if (org & 0x02) != 0 {
            if let Some(p2) = decode_xmp2_profile(bytes, 440, "XMP 2.0 Profile 2") {
                profiles.push(p2);
            }
        }
    }

    Ok(SpdModuleInfo {
        manufacturer,
        part_number,
        serial_hex,
        capacity_gb,
        dram_type: "DDR4".to_string(),
        xpg_model_hint,
        profiles,
    })
}

/// Identifies the XPG SPECTRIX product family from an SPD/SMBIOS part number.
pub fn classify_xpg_part_number(part: &str) -> Option<String> {
    let up = part.to_ascii_uppercase();
    for code in ["BT50", "DT50", "ST50", "BGM50", "B50R", "DC50R", "QCTG50"] {
        if up.contains(code) {
            return Some("SPECTRIX D50 (Tungsten Grey / Dark Silver)".to_string());
        }
    }
    for code in ["DW50RO", "BW50RO", "DW50R", "BW50R"] {
        if up.contains(code) {
            return Some("SPECTRIX D50 ROG (White)".to_string());
        }
    }
    for code in ["DW50", "SW50", "BW50", "BWH50", "QCWH50"] {
        if up.contains(code) {
            return Some("SPECTRIX D50 (White)".to_string());
        }
    }
    None
}

fn decode_ddr4_capacity_gb(bytes: &[u8]) -> u32 {
    // Byte 4 bits 3..0: die capacity in Mb -> 256Mb << code.
    let density_code = bytes[4] & 0x0F;
    let die_mbits = 256u32.checked_shl(u32::from(density_code)).unwrap_or(0);
    // Byte 13 bits 2..0: primary bus width in bits -> 8 << code (3 => 64-bit).
    let bus_width = 8u32.checked_shl(u32::from(bytes[13] & 0x07)).unwrap_or(64);
    // Byte 12 bits 2..0: SDRAM device width -> 4 << code (0=>4, 1=>8, 2=>16).
    let dev_width = 4u32.checked_shl(u32::from(bytes[12] & 0x07)).unwrap_or(8);
    // Byte 12 bits 5..3: package ranks minus 1.
    let ranks = u32::from((bytes[12] >> 3) & 0x07) + 1;
    let total_mbytes = (die_mbits / 8) * (bus_width / dev_width.max(1)) * ranks;
    total_mbytes / 1024
}

fn decode_jedec_manufacturer(bank_byte: u8, id_byte: u8) -> String {
    let bank = (bank_byte & 0x7F) + 1;
    match (bank, id_byte) {
        (1, 0x2C) => "Micron Technology".to_string(),
        (1, 0x98) => "Kingston".to_string(),
        (1, 0xAD) => "SK Hynix".to_string(),
        (1, 0xCE) => "Samsung".to_string(),
        (2, 0x9E) => "Corsair".to_string(),
        (3, 0x02) => "Patriot".to_string(),
        (4, 0xCD) => "G.Skill".to_string(),
        (5, 0xCB) => "A-DATA Technology".to_string(),
        _ => format!("JEDEC Bank {bank} (0x{id_byte:02X})"),
    }
}

#[inline]
fn timing_ps(mtb: u8, ftb_raw: u8) -> i32 {
    // Standard JEDEC DDR4 uses MTB = 125 ps and FTB = 1 ps (signed i8).
    i32::from(mtb) * 125 + i32::from(i8::from_ne_bytes([ftb_raw]))
}

#[inline]
fn ps_to_cycles(param_ps: i32, tck_ps: i32) -> u8 {
    if tck_ps <= 0 || param_ps <= 0 {
        return 0;
    }
    // JEDEC standard rounding allows 1% margin: ceil((param_ps - 0.01*tck_ps) / tck_ps).
    let adjusted = (param_ps * 100 - tck_ps).max(0);
    let denom = tck_ps * 100;
    ((adjusted + denom - 1) / denom).clamp(1, 255) as u8
}

#[inline]
fn tck_ps_to_mts(tck_ps: i32) -> u32 {
    const STANDARD_BINS: [u32; 11] = [
        1600, 1866, 2133, 2400, 2666, 2933, 3000, 3200, 3466, 3600, 4000,
    ];
    if tck_ps <= 0 {
        return 0;
    }
    // 2 * 10^6 / tck_ps, snapped to nearest standard DDR4 bin if within 8 MT/s.
    let raw = (2_000_000.0 / f64::from(tck_ps)).round() as u32;
    for bin in STANDARD_BINS {
        if raw.abs_diff(bin) <= 8 {
            return bin;
        }
    }
    raw
}

fn decode_jedec_base_profile(bytes: &[u8]) -> Option<SpdTimingProfile> {
    let tck_ps = timing_ps(bytes[18], bytes[125]);
    if tck_ps <= 0 {
        return None;
    }
    let taa_ps = timing_ps(bytes[24], bytes[123]);
    let trcd_ps = timing_ps(bytes[25], bytes[122]);
    let trp_ps = timing_ps(bytes[26], bytes[121]);
    let tras_mtb = (u16::from(bytes[27] & 0x0F) << 8) | u16::from(bytes[28]);
    let coarse_units = (u16::from((bytes[27] >> 4) & 0x0F) << 8) | u16::from(bytes[29]);
    let tras_ps = i32::from(tras_mtb) * 125;
    let fine_offset = i8::from_ne_bytes([bytes[120]]);
    let row_cycle_ps = i32::from(coarse_units) * 125 + i32::from(fine_offset);
    let freq = tck_ps_to_mts(tck_ps);

    Some(SpdTimingProfile {
        name: format!("JEDEC DDR4-{freq}"),
        frequency_mts: freq,
        cl: ps_to_cycles(taa_ps, tck_ps),
        trcd: ps_to_cycles(trcd_ps, tck_ps),
        trp: ps_to_cycles(trp_ps, tck_ps),
        tras: ps_to_cycles(tras_ps, tck_ps),
        trc: ps_to_cycles(row_cycle_ps, tck_ps),
        voltage_v: 1.20,
    })
}

fn decode_xmp2_profile(bytes: &[u8], base: usize, label: &str) -> Option<SpdTimingProfile> {
    if bytes.len() < base + 39 {
        return None;
    }
    let v_byte = bytes[base];
    if v_byte == 0 {
        return None;
    }
    // Bit 7 = integer volts (typically 1), bits 6..0 = hundredths of a volt (e.g. 0xA3 -> 1.35 V).
    let volts = f32::from((v_byte >> 7) & 0x01) + f32::from(v_byte & 0x7F) / 100.0;

    let tck_ps = timing_ps(bytes[base + 3], bytes[base + 38]);
    if tck_ps <= 0 {
        return None;
    }
    let taa_ps = timing_ps(bytes[base + 8], bytes[base + 37]);
    let trcd_ps = timing_ps(bytes[base + 9], bytes[base + 36]);
    let trp_ps = timing_ps(bytes[base + 10], bytes[base + 35]);

    let upper = bytes[base + 11];
    let tras_mtb = (u16::from(upper & 0x0F) << 8) | u16::from(bytes[base + 12]);
    let coarse_units = (u16::from((upper >> 4) & 0x0F) << 8) | u16::from(bytes[base + 13]);
    let tras_ps = i32::from(tras_mtb) * 125;
    let fine_offset = i8::from_ne_bytes([bytes[base + 34]]);
    let row_cycle_ps = i32::from(coarse_units) * 125 + i32::from(fine_offset);

    Some(SpdTimingProfile {
        name: label.to_string(),
        frequency_mts: tck_ps_to_mts(tck_ps),
        cl: ps_to_cycles(taa_ps, tck_ps),
        trcd: ps_to_cycles(trcd_ps, tck_ps),
        trp: ps_to_cycles(trp_ps, tck_ps),
        tras: ps_to_cycles(tras_ps, tck_ps),
        trc: ps_to_cycles(row_cycle_ps, tck_ps),
        voltage_v: volts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_d50_3600_spd() -> [u8; DDR4_SPD_LEN] {
        let mut spd = [0u8; DDR4_SPD_LEN];
        spd[2] = 0x0C; // DDR4
        spd[4] = 0x85; // 8 Gb die density (code 5 -> 256<<5 = 8192 Mb = 1 GB per x8 die)
        spd[12] = 0x01; // 1 rank, x8 device width -> 8 dies -> 8 GB total
        spd[13] = 0x03; // 64-bit bus

        // JEDEC DDR4-2666 CL19 (tCK = 750 ps = 6 * 125, tAA = 14.25 ns = 114 * 125)
        spd[18] = 6;
        spd[24] = 114;
        spd[25] = 114;
        spd[26] = 114;
        spd[27] = 0x11; // tRAS upper=1 (256), tRC upper=1 (256)
        spd[28] = 0x00; // tRAS = 256 * 125 = 32 ns -> 43 cycles
        spd[29] = 0x70; // tRC = 368 * 125 = 46 ns -> 62 cycles

        // Manufacturer: A-DATA Technology (Bank 5, ID 0xCB)
        spd[320] = 0x04;
        spd[321] = 0xCB;
        spd[325..329].copy_from_slice(&[0x01, 0xA3, 0x00, 0x00]);
        spd[329..349].copy_from_slice(b"AX4U36008G18I-BT50  ");

        // Intel XMP 2.0 Profile 1: DDR4-3600 18-20-20-42 tRC=62 @ 1.35V
        spd[384] = 0x0C;
        spd[385] = 0x4A;
        spd[386] = 0x01; // Profile 1 enabled
        let p1 = 393;
        spd[p1] = 0xA3; // 1.35 V
        spd[p1 + 3] = 5; // 5 * 125 = 625 ps
        spd[p1 + 38] = (-69i8) as u8; // -69 ps => 556 ps (1798.6 MHz -> 3600 MT/s JEDEC bin)
        spd[p1 + 8] = 80; // tAA = 10.00 ns => 18 cycles @ 556 ps
        spd[p1 + 9] = 89; // tRCD = 11.125 ns => 20 cycles
        spd[p1 + 10] = 89; // tRP = 11.125 ns => 20 cycles
        spd[p1 + 11] = 0x10; // tRC upper = 1 (256)
        spd[p1 + 12] = 186; // tRAS = 186 * 125 = 23.25 ns => 42 cycles
        spd[p1 + 13] = 20; // tRC = 276 * 125 - 56 = 34.444 ns => 62 cycles
        spd[p1 + 34] = (-56i8) as u8;

        spd
    }

    #[test]
    fn parses_spectrix_d50_spd_and_xmp() {
        let raw = fixture_d50_3600_spd();
        let info = parse_ddr4_spd(&raw).expect("valid DDR4 SPD");
        assert_eq!(info.manufacturer, "A-DATA Technology");
        assert_eq!(info.part_number, "AX4U36008G18I-BT50");
        assert_eq!(info.serial_hex, "01A30000");
        assert_eq!(info.capacity_gb, 8);
        assert!(info.xpg_model_hint.unwrap().contains("SPECTRIX D50"));
        assert_eq!(info.profiles.len(), 2);

        let jedec = &info.profiles[0];
        assert_eq!(jedec.frequency_mts, 2666);
        assert_eq!(jedec.primary_timings_string(), "19-19-19-43");
        assert!((jedec.voltage_v - 1.20).abs() < 0.01);

        let xmp = &info.profiles[1];
        assert_eq!(xmp.name, "XMP 2.0 Profile 1");
        assert_eq!(xmp.frequency_mts, 3600);
        assert_eq!(xmp.cl, 18);
        assert_eq!(xmp.trcd, 20);
        assert_eq!(xmp.trp, 20);
        assert_eq!(xmp.tras, 42);
        assert_eq!(xmp.trc, 62);
        assert!((xmp.voltage_v - 1.35).abs() < 0.01);
    }

    #[test]
    fn rejects_short_or_non_ddr4_spd() {
        assert!(matches!(
            parse_ddr4_spd(&[0; 100]),
            Err(SpdError::TooShort(100))
        ));
        let mut ddr5 = [0u8; DDR4_SPD_LEN];
        ddr5[2] = 0x12;
        assert!(matches!(
            parse_ddr4_spd(&ddr5),
            Err(SpdError::NotDdr4(0x12))
        ));
    }
}
