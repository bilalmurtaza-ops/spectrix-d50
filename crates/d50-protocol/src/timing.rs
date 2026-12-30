//! Exact ENE Aura DDR4 frame-synchronization timing tables and boundary guards.
//!
//! Matches original XPG Prime's `ene_hal_wrapper.node` (`ComputeSyncTicks`) and
//! `AacHal_x64.dll` (`AURACtrl::Sync`) so firmware animations advance at the exact
//! millisecond-per-frame cadence calibrated for 8-LED `SPECTRIX D50` modules.

/// Per-effect ENE frame-clock parameters (`frames` per cycle and `frame_ms` per speed step).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EneTimingSpec {
    /// Total animation frames in one full hardware cycle.
    pub frames: f64,
    /// Milliseconds per frame indexed by `(speed_i8 + 2)`: `[-2 (100%), -1 (75%), 0 (50%), +1 (25%), +2 (1%)]`.
    pub frame_ms: [f64; 5],
}

/// Returns the calibrated ENE timing table entry for `effect_id` (`2..=13`),
/// accounting for `led_count` (`8` for `SPECTRIX D50`, else `5`-LED legacy) and
/// `direction` (`2` = Back and Forth bounce cycle).
pub const fn timing_spec(effect_id: u32, led_count: usize, direction: u8) -> Option<EneTimingSpec> {
    let is_8led = led_count == 8;
    let is_bounce = direction == 2;

    match effect_id {
        // Breathing / Breath_rainbow: 188 frames, 10..50 ms/frame -> 5.64 s at 50% speed
        2 | 6 => Some(EneTimingSpec {
            frames: 188.0,
            frame_ms: [10.0, 20.0, 30.0, 40.0, 50.0],
        }),
        // Strobing: 50 frames, 30..50 ms/frame -> 2.00 s at 50% speed
        3 => Some(EneTimingSpec {
            frames: 50.0,
            frame_ms: [30.0, 35.0, 40.0, 45.0, 50.0],
        }),
        // Color cycle: 255 frames, 9..53 ms/frame -> 7.905 s at 50% speed
        4 => Some(EneTimingSpec {
            frames: 255.0,
            frame_ms: [9.0, 20.0, 31.0, 42.0, 53.0],
        }),
        // Rainbow: 255 frames, 10..20 ms/frame -> 3.825 s at 50% speed
        5 => Some(EneTimingSpec {
            frames: 255.0,
            frame_ms: [10.0, 12.5, 15.0, 17.5, 20.0],
        }),
        // Comet / Rainbow_Comet: 18/42 frames (8-LED) or 15/30 frames (5-LED)
        7 | 8 => Some(EneTimingSpec {
            frames: if is_8led {
                if is_bounce {
                    42.0
                } else {
                    18.0
                }
            } else if is_bounce {
                30.0
            } else {
                15.0
            },
            frame_ms: [60.0, 80.0, 100.0, 120.0, 140.0],
        }),
        // Moving_Flash / Flash_and_Dash: 32/62 frames (8-LED) or 20/40 frames (5-LED)
        9 | 10 => Some(EneTimingSpec {
            frames: if is_8led {
                if is_bounce {
                    62.0
                } else {
                    32.0
                }
            } else if is_bounce {
                40.0
            } else {
                20.0
            },
            frame_ms: if is_8led {
                [33.0, 40.0, 47.0, 54.0, 61.0]
            } else {
                [32.5, 40.0, 47.5, 55.0, 62.5]
            },
        }),
        // Wave: 50 frames
        11 => Some(EneTimingSpec {
            frames: 50.0,
            frame_ms: if is_8led {
                [26.0, 33.0, 40.0, 47.0, 54.0]
            } else {
                [25.0, 32.5, 40.0, 47.5, 55.0]
            },
        }),
        // Glowing_Yoyo: 112 frames (8-LED) or 70 frames (5-LED)
        12 => Some(EneTimingSpec {
            frames: if is_8led { 112.0 } else { 70.0 },
            frame_ms: if is_8led {
                [14.375, 18.75, 23.125, 27.7, 31.875]
            } else {
                [22.5, 30.0, 37.5, 45.0, 52.5]
            },
        }),
        // Starry_Night: 25 frames in wrapper timing table
        13 => Some(EneTimingSpec {
            frames: 25.0,
            frame_ms: [17.5, 25.0, 32.5, 40.0, 47.5],
        }),
        _ => None,
    }
}

/// Returns the wrap-boundary dead-zone window (in ms) around cycle rollover where
/// synchronization is intentionally skipped so `AacHal` / `0x80F2` never glitches.
pub fn dead_zone_guard_ms(effect_id: u32, speed_i8: i8) -> f64 {
    if !matches!(effect_id, 6 | 8 | 10 | 11 | 12 | 13) {
        return 0.0;
    }
    let clamped_speed = speed_i8.clamp(-2, 2);
    let extra = if effect_id == 8 && clamped_speed > 0 {
        15.0 * f64::from(clamped_speed)
    } else {
        0.0
    };
    71.0 + extra
}

/// Computes the exact tick counter passed to `IAacLedDevice::Synchronize` for one stick.
///
/// Returns `None` when `effect_id` is non-synchronized (`0`, `1`, `255`), when inputs
/// are invalid, or when `elapsed_ms` falls inside the effect's wrap-boundary dead-zone.
pub fn compute_sync_ticks(
    effect_id: u32,
    led_count: usize,
    speed_i8: i8,
    direction: u8,
    shift_ticks: i32,
    elapsed_ms: f64,
) -> Option<u64> {
    if !elapsed_ms.is_finite() || elapsed_ms < 0.0 {
        return None;
    }
    let spec = timing_spec(effect_id, led_count, direction)?;
    let clamped_speed = speed_i8.clamp(-2, 2);
    let speed_idx = (clamped_speed + 2) as usize;
    let frame_ms = spec.frame_ms[speed_idx];
    let cycle_ms = spec.frames * frame_ms;
    let ticks_per_ms = 30.0 / frame_ms;

    if matches!(effect_id, 6 | 8 | 10 | 11 | 12 | 13) {
        let pos_ms = (elapsed_ms + f64::from(shift_ticks) / ticks_per_ms).rem_euclid(cycle_ms);
        let guard_ms = dead_zone_guard_ms(effect_id, clamped_speed);
        if pos_ms < guard_ms || (cycle_ms - pos_ms) < guard_ms {
            return None;
        }
    }

    let raw = (cycle_ms * 12.0 + elapsed_ms) * ticks_per_ms + f64::from(shift_ticks);
    if !raw.is_finite() || raw < 0.0 {
        return None;
    }
    Some(raw as u64)
}

/// Computes the exact `REG_SYNC (0x80F2)` frame byte matching `AacHal_x64.dll::AURACtrl::Sync`.
///
/// Returns `None` when `tick` lands on a firmware-rejected boundary frame (`frame == 0` or
/// per-effect unsafe rollover window) so direct `PawnIO SMBus` writes remain glitch-free.
pub fn compute_sync_frame_index(
    effect_id: u32,
    led_count: usize,
    direction: u8,
    tick: u64,
) -> Option<u8> {
    let raw_frame = tick / 30;
    let is_8led = led_count == 8;
    let is_bounce = direction == 2;

    let cyc: u64 = match effect_id {
        2 | 6 => 188,
        3 | 11 => 50,
        4 | 5 | 255 => 255,
        7 | 8 => {
            if is_8led {
                if is_bounce {
                    42
                } else {
                    18
                }
            } else if is_bounce {
                30
            } else {
                15
            }
        }
        9 | 10 => {
            if is_8led {
                if is_bounce {
                    62
                } else {
                    32
                }
            } else if is_bounce {
                40
            } else {
                20
            }
        }
        12 => {
            if is_8led {
                112
            } else {
                70
            }
        }
        13 => 26,
        _ => return None,
    };

    let f = (raw_frame % cyc) as u8;
    if f == 0 {
        return None;
    }

    let safe = match effect_id {
        3 => !(22..=28).contains(&f),
        6 => !(66..=74).contains(&f),
        8 | 10 => !(f <= 2 || (f as u64) >= cyc - 3),
        12 => !(f <= 5 || (f as u64) >= cyc - 5),
        13 => !(f <= 5 || f >= 21),
        _ => true,
    };

    if safe {
        Some(f)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timing_specs_exist_for_all_synchronized_effects() {
        for id in 2..=13 {
            let s8 = timing_spec(id, 8, 0).expect("8-LED timing entry");
            let s5 = timing_spec(id, 5, 0).expect("5-LED timing entry");
            assert!(s8.frames > 0.0);
            assert!(s5.frames > 0.0);
            // Speeds must strictly slow down (larger frame_ms) from -2 (idx 0) to +2 (idx 4).
            for w in s8.frame_ms.windows(2) {
                assert!(w[0] < w[1], "8-LED id={id} frame_ms not monotonic");
            }
            for w in s5.frame_ms.windows(2) {
                assert!(w[0] < w[1], "5-LED id={id} frame_ms not monotonic");
            }
        }
        assert!(timing_spec(0, 8, 0).is_none());
        assert!(timing_spec(1, 8, 0).is_none());
        assert!(timing_spec(255, 8, 0).is_none());
    }

    #[test]
    fn bounce_direction_overrides_linear_frame_counts() {
        assert!((timing_spec(7, 8, 0).unwrap().frames - 18.0).abs() < f64::EPSILON);
        assert!((timing_spec(7, 8, 2).unwrap().frames - 42.0).abs() < f64::EPSILON);
        assert!((timing_spec(8, 8, 2).unwrap().frames - 42.0).abs() < f64::EPSILON);
        assert!((timing_spec(9, 8, 0).unwrap().frames - 32.0).abs() < f64::EPSILON);
        assert!((timing_spec(9, 8, 2).unwrap().frames - 62.0).abs() < f64::EPSILON);
        assert!((timing_spec(10, 8, 2).unwrap().frames - 62.0).abs() < f64::EPSILON);

        assert!((timing_spec(7, 5, 2).unwrap().frames - 30.0).abs() < f64::EPSILON);
        assert!((timing_spec(9, 5, 2).unwrap().frames - 40.0).abs() < f64::EPSILON);
    }

    #[test]
    fn ticks_advance_at_30_over_frame_ms_not_30_per_ms() {
        // Rainbow at 50% speed: frame_ms = 15.0 ms -> 2.0 ticks/ms -> 2000 ticks after 1000 ms delta.
        let t0 = compute_sync_ticks(5, 8, 0, 0, 0, 100.0).unwrap();
        let t1 = compute_sync_ticks(5, 8, 0, 0, 0, 1100.0).unwrap();
        assert_eq!(t1 - t0, 2000);

        // Breathing at 50% speed: frame_ms = 30.0 ms -> 1.0 tick/ms -> 1000 ticks after 1000 ms delta.
        let b0 = compute_sync_ticks(2, 8, 0, 0, 0, 100.0).unwrap();
        let b1 = compute_sync_ticks(2, 8, 0, 0, 0, 1100.0).unwrap();
        assert_eq!(b1 - b0, 1000);

        // Comet at 50% speed: frame_ms = 100.0 ms -> 0.3 ticks/ms -> 300 ticks after 1000 ms delta.
        let c0 = compute_sync_ticks(7, 8, 0, 0, 0, 100.0).unwrap();
        let c1 = compute_sync_ticks(7, 8, 0, 0, 0, 1100.0).unwrap();
        assert_eq!(c1 - c0, 300);
    }

    #[test]
    fn phase_shift_330_offsets_stick_by_11_frames() {
        let s0 = compute_sync_ticks(5, 8, 0, 0, 0, 200.0).unwrap();
        let s1_pos = compute_sync_ticks(5, 8, 0, 0, 330, 200.0).unwrap();
        let s1_neg = compute_sync_ticks(5, 8, 0, 0, -330, 200.0).unwrap();
        assert_eq!(s1_pos - s0, 330);
        assert_eq!(s0 - s1_neg, 330);

        let f0 = compute_sync_frame_index(5, 8, 0, s0).unwrap();
        let f1 = compute_sync_frame_index(5, 8, 0, s1_pos).unwrap();
        assert_eq!((i16::from(f1) - i16::from(f0)).rem_euclid(255), 11);
    }

    #[test]
    fn dead_zone_guard_skips_boundary_wrapped_effects_only() {
        // Effect 6 (Breath Rainbow) has a 71 ms dead-zone around 0 and cycle_ms (5640 ms).
        assert!(compute_sync_ticks(6, 8, 0, 0, 0, 10.0).is_none());
        assert!(compute_sync_ticks(6, 8, 0, 0, 0, 5630.0).is_none());
        assert!(compute_sync_ticks(6, 8, 0, 0, 0, 90.0).is_some());

        // Effect 8 (Rainbow Comet) at slowest speed (+2) widens dead-zone to 71 + 30 = 101 ms.
        assert!((dead_zone_guard_ms(8, 2) - 101.0).abs() < f64::EPSILON);
        assert!(compute_sync_ticks(8, 8, 2, 0, 0, 95.0).is_none());
        assert!(compute_sync_ticks(8, 8, 2, 0, 0, 120.0).is_some());

        // Effect 5 (Rainbow) has no dead-zone skip in ComputeSyncTicks.
        assert!(dead_zone_guard_ms(5, 0).abs() < f64::EPSILON);
        assert!(compute_sync_ticks(5, 8, 0, 0, 0, 5.0).is_some());
    }

    #[test]
    fn safe_frame_filter_matches_aachal_windows() {
        assert_eq!(compute_sync_frame_index(5, 8, 0, 0), None);
        assert_eq!(compute_sync_frame_index(5, 8, 0, 30), Some(1));
        assert_eq!(compute_sync_frame_index(3, 8, 0, 22 * 30), None);
        assert_eq!(compute_sync_frame_index(3, 8, 0, 21 * 30), Some(21));
        assert_eq!(compute_sync_frame_index(6, 8, 0, 70 * 30), None);
        assert_eq!(compute_sync_frame_index(6, 8, 0, 75 * 30), Some(75));
        assert_eq!(compute_sync_frame_index(12, 8, 0, 5 * 30), None);
        assert_eq!(compute_sync_frame_index(12, 8, 0, 6 * 30), Some(6));
        assert_eq!(compute_sync_frame_index(12, 8, 0, 107 * 30), None);
        assert_eq!(compute_sync_frame_index(13, 8, 0, 21 * 30), None);
        assert_eq!(compute_sync_frame_index(13, 8, 0, 10 * 30), Some(10));
    }
}
