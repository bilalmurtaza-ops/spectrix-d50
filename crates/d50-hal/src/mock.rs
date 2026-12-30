//! Deterministic in-memory SPECTRIX D50 hardware simulator for testing and CI.

use crate::{DramHal, HalCapabilities, HalError, StickInfo};
use d50_protocol::spd::{parse_ddr4_spd, SpdModuleInfo, DDR4_SPD_LEN};
use d50_protocol::{ResolvedHwCommand, Rgb, LEDS_PER_STICK};
use std::sync::Mutex;

/// Recorded hardware operations for unit/integration assertions.
#[derive(Debug, Default, Clone)]
pub struct MockState {
    pub hw_commands: Vec<ResolvedHwCommand>,
    pub direct_frames: Vec<Vec<[Rgb; LEDS_PER_STICK]>>,
    pub sync_calls: usize,
    pub sync_elapsed_ms: Vec<f64>,
    pub flash_saves: usize,
}

/// Simulates 2× 8-LED XPG SPECTRIX D50 Tungsten Grey sticks at `0x39` and `0x3A`.
pub struct MockBackend {
    sticks: Vec<StickInfo>,
    state: Mutex<MockState>,
}

impl MockBackend {
    /// Creates a simulator matching 2× 8 GB SPECTRIX D50 DDR4-3600 modules.
    pub fn new_d50_dual_stick() -> Self {
        Self {
            sticks: vec![
                StickInfo {
                    index: 0,
                    name: "SPECTRIX D50 DIMM A1 (Mock)".to_string(),
                    smbus_addr7: 0x39,
                    led_count: LEDS_PER_STICK,
                    chip_id: "AUDA0-MOCK-0001".to_string(),
                },
                StickInfo {
                    index: 1,
                    name: "SPECTRIX D50 DIMM B1 (Mock)".to_string(),
                    smbus_addr7: 0x3A,
                    led_count: LEDS_PER_STICK,
                    chip_id: "AUDA0-MOCK-0002".to_string(),
                },
            ],
            state: Mutex::new(MockState::default()),
        }
    }

    /// Returns a clone of recorded mock calls.
    pub fn snapshot(&self) -> MockState {
        self.state.lock().expect("mock mutex poisoned").clone()
    }
}

impl DramHal for MockBackend {
    fn backend_name(&self) -> &'static str {
        "Mock"
    }

    fn capabilities(&self) -> HalCapabilities {
        HalCapabilities {
            supports_flash_save: true,
            supports_spd_read: true,
            requires_elevation: false,
        }
    }

    fn sticks(&self) -> &[StickInfo] {
        &self.sticks
    }

    fn apply_hardware_effect(&self, cmd: &ResolvedHwCommand) -> Result<(), HalError> {
        self.state
            .lock()
            .expect("mock mutex poisoned")
            .hw_commands
            .push(*cmd);
        Ok(())
    }

    fn apply_direct_frame(&self, frames: &[[Rgb; LEDS_PER_STICK]]) -> Result<(), HalError> {
        self.state
            .lock()
            .expect("mock mutex poisoned")
            .direct_frames
            .push(frames.to_vec());
        Ok(())
    }

    fn synchronize(&self, _cmd: &ResolvedHwCommand, elapsed_ms: f64) -> Result<bool, HalError> {
        let mut guard = self.state.lock().expect("mock mutex poisoned");
        guard.sync_calls += 1;
        guard.sync_elapsed_ms.push(elapsed_ms);
        Ok(true)
    }

    fn save_to_flash(&self) -> Result<(), HalError> {
        self.state.lock().expect("mock mutex poisoned").flash_saves += 1;
        Ok(())
    }

    fn read_spd_modules(&self) -> Result<Vec<SpdModuleInfo>, HalError> {
        let mut spd1 = [0u8; DDR4_SPD_LEN];
        spd1[2] = 0x0C;
        spd1[4] = 0x85;
        spd1[12] = 0x01;
        spd1[13] = 0x03;
        spd1[18] = 6;
        spd1[24] = 114;
        spd1[25] = 114;
        spd1[26] = 114;
        spd1[27] = 0x11;
        spd1[28] = 0x00;
        spd1[29] = 0x70;
        spd1[320] = 0x04;
        spd1[321] = 0xCB;
        spd1[325..329].copy_from_slice(&[0x01, 0xA3, 0x00, 0x00]);
        spd1[329..349].copy_from_slice(b"AX4U36008G18I-BT50  ");
        spd1[384] = 0x0C;
        spd1[385] = 0x4A;
        spd1[386] = 0x01;
        spd1[393] = 0xA3;
        spd1[396] = 5;
        spd1[431] = (-70i8) as u8;
        spd1[401] = 80;
        spd1[402] = 89;
        spd1[403] = 89;
        spd1[404] = 0x10;
        spd1[405] = 187;
        spd1[406] = 20;

        let mut spd2 = spd1;
        spd2[325..329].copy_from_slice(&[0x50, 0x98, 0x00, 0x00]);

        Ok(vec![
            parse_ddr4_spd(&spd1).expect("valid mock spd1"),
            parse_ddr4_spd(&spd2).expect("valid mock spd2"),
        ])
    }
}
