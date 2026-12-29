//! Zero-admin Windows SMBIOS Type 17 (`Memory Device`) parser via `GetSystemFirmwareTable`.

use d50_protocol::spd::classify_xpg_part_number;
use serde::{Deserialize, Serialize};
use windows_sys::Win32::System::SystemInformation::GetSystemFirmwareTable;

const RSMB_PROVIDER: u32 = u32::from_be_bytes(*b"RSMB");
const SMBIOS_TYPE_MEMORY_DEVICE: u8 = 17;

/// Decoded SMBIOS Type 17 memory stick record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmbiosMemoryDevice {
    pub device_locator: String,
    pub bank_locator: String,
    pub manufacturer: String,
    pub part_number: String,
    pub serial_number: String,
    pub size_mb: u32,
    pub speed_mts: u32,
    pub configured_speed_mts: u32,
    pub configured_voltage_mv: u16,
    pub memory_type: String,
    pub xpg_model_hint: Option<String>,
}

/// Reads Windows raw SMBIOS tables and returns all populated physical memory modules (`size_mb > 0`).
pub fn read_smbios_memory_devices() -> Vec<SmbiosMemoryDevice> {
    // SAFETY: Passing null buffer queries the required byte length for `RSMB`.
    let len = unsafe { GetSystemFirmwareTable(RSMB_PROVIDER, 0, std::ptr::null_mut(), 0) };
    if len == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u8; len as usize];
    // SAFETY: `buf` is allocated to exact `len` bytes returned above.
    let written = unsafe { GetSystemFirmwareTable(RSMB_PROVIDER, 0, buf.as_mut_ptr(), len) };
    if written == 0 || (written as usize) > buf.len() {
        return Vec::new();
    }
    parse_raw_smbios_table(&buf[..written as usize])
}

/// Parses a `RawSMBIOSData` buffer into populated Type 17 memory devices.
pub fn parse_raw_smbios_table(raw: &[u8]) -> Vec<SmbiosMemoryDevice> {
    // RawSMBIOSData header: Used20CallingMethod(1), Major(1), Minor(1), DmiRev(1), Length(4).
    if raw.len() < 8 {
        return Vec::new();
    }
    let table_len = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
    let data = raw.get(8..8 + table_len).unwrap_or(&raw[8..]);

    let mut out = Vec::new();
    let mut pos = 0usize;

    while pos + 4 <= data.len() {
        let rec_type = data[pos];
        let rec_len = data[pos + 1] as usize;
        if rec_len < 4 || pos + rec_len > data.len() {
            break;
        }
        let formatted = &data[pos..pos + rec_len];

        // Locate double-NUL terminating the unformatted string table.
        let mut str_pos = pos + rec_len;
        let mut strings: Vec<String> = Vec::new();
        while str_pos < data.len() {
            if data[str_pos] == 0 {
                if str_pos == pos + rec_len {
                    // Empty string section ends at `\0\0`.
                    str_pos = (str_pos + 2).min(data.len());
                } else {
                    str_pos += 1;
                }
                break;
            }
            let end = data[str_pos..]
                .iter()
                .position(|&b| b == 0)
                .map_or(data.len(), |idx| str_pos + idx);
            strings.push(
                String::from_utf8_lossy(&data[str_pos..end])
                    .trim()
                    .to_string(),
            );
            str_pos = (end + 1).min(data.len());
        }

        if rec_type == SMBIOS_TYPE_MEMORY_DEVICE {
            if let Some(dev) = decode_type17(formatted, &strings) {
                if dev.size_mb > 0 {
                    out.push(dev);
                }
            }
        }
        // End-of-table structure (Type 127).
        if rec_type == 127 {
            break;
        }
        pos = str_pos;
    }

    out
}

fn str_at(strings: &[String], index: Option<&u8>) -> String {
    match index.copied() {
        Some(idx) if idx > 0 => strings.get((idx - 1) as usize).cloned().unwrap_or_default(),
        _ => String::new(),
    }
}

#[inline]
fn le_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    bytes
        .get(offset..offset + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
}

#[inline]
fn le_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    bytes
        .get(offset..offset + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn decode_type17(f: &[u8], strings: &[String]) -> Option<SmbiosMemoryDevice> {
    let raw_size = le_u16(f, 0x0C)?;
    let size_mb = match raw_size {
        0 | 0xFFFF => 0,
        0x7FFF => le_u32(f, 0x1C).unwrap_or(0) & 0x7FFF_FFFF,
        s if (s & 0x8000) != 0 => u32::from(s & 0x7FFF) / 1024, // KB -> MB
        s => u32::from(s),
    };
    if size_mb == 0 {
        return None;
    }

    let device_locator = str_at(strings, f.get(0x10));
    let bank_locator = str_at(strings, f.get(0x11));
    let mem_type = match f.get(0x12).copied().unwrap_or(0) {
        0x1A => "DDR4".to_string(),
        0x22 => "DDR5".to_string(),
        0x18 => "DDR3".to_string(),
        other => format!("Type 0x{other:02X}"),
    };
    let mut speed_mts = u32::from(le_u16(f, 0x15).unwrap_or(0));
    if speed_mts == 0xFFFF {
        speed_mts = le_u32(f, 0x54).unwrap_or(0);
    }

    let manufacturer = str_at(strings, f.get(0x17));
    let serial_number = str_at(strings, f.get(0x18));
    let part_number = str_at(strings, f.get(0x1A));

    let mut configured_speed_mts = u32::from(le_u16(f, 0x20).unwrap_or(0));
    if configured_speed_mts == 0xFFFF {
        configured_speed_mts = le_u32(f, 0x58).unwrap_or(0);
    }
    if configured_speed_mts == 0 {
        configured_speed_mts = speed_mts;
    }
    let configured_voltage_mv = le_u16(f, 0x26).unwrap_or(1200);
    let xpg_model_hint = classify_xpg_part_number(&part_number);

    Some(SmbiosMemoryDevice {
        device_locator,
        bank_locator,
        manufacturer,
        part_number,
        serial_number,
        size_mb,
        speed_mts,
        configured_speed_mts,
        configured_voltage_mv,
        memory_type: mem_type,
        xpg_model_hint,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synthetic_smbios_type17_record() {
        let mut rec = vec![0u8; 0x28];
        rec[0] = SMBIOS_TYPE_MEMORY_DEVICE;
        rec[1] = 0x28;
        rec[0x0C..0x0E].copy_from_slice(&8192u16.to_le_bytes()); // 8192 MB
        rec[0x10] = 1; // DeviceLocator
        rec[0x11] = 2; // BankLocator
        rec[0x12] = 0x1A; // DDR4
        rec[0x15..0x17].copy_from_slice(&3467u16.to_le_bytes());
        rec[0x17] = 3; // Manufacturer
        rec[0x18] = 4; // Serial
        rec[0x1A] = 5; // PartNumber
        rec[0x20..0x22].copy_from_slice(&3467u16.to_le_bytes());
        rec[0x26..0x28].copy_from_slice(&1350u16.to_le_bytes());

        let mut strings = Vec::new();
        for s in [
            "Controller0-DIMMA1",
            "BANK 0",
            "A-DATA Technology",
            "01A30000",
            "AX4U36008G18I-BT50",
        ] {
            strings.extend_from_slice(s.as_bytes());
            strings.push(0);
        }
        strings.push(0); // double NUL

        let table_len = (rec.len() + strings.len()) as u32;
        let mut raw = vec![0u8; 8];
        raw[4..8].copy_from_slice(&table_len.to_le_bytes());
        raw.extend_from_slice(&rec);
        raw.extend_from_slice(&strings);

        let parsed = parse_raw_smbios_table(&raw);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].part_number, "AX4U36008G18I-BT50");
        assert_eq!(parsed[0].size_mb, 8192);
        assert_eq!(parsed[0].configured_speed_mts, 3467);
        assert_eq!(parsed[0].configured_voltage_mv, 1350);
        assert_eq!(parsed[0].memory_type, "DDR4");
    }
}
