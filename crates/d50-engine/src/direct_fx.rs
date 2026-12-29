//! Software frame generators for all 9 Canvas / Direct-mode effects across 2×8 LEDs.

use d50_protocol::{CanvasConfig, CanvasMode, Rgb, LEDS_PER_STICK, SPECTRUM_STOPS};
use std::f32::consts::{PI, TAU};

/// Renders one 2×8-LED frame for `cfg` at elapsed time `t_secs` and 8-band `audio_bands`.
pub fn render_canvas_frame(
    cfg: &CanvasConfig,
    t_secs: f64,
    audio_bands: &[f32; LEDS_PER_STICK],
) -> [[Rgb; LEDS_PER_STICK]; 2] {
    let stops: &[Rgb] = if cfg.spectrum || cfg.palette.is_empty() {
        &SPECTRUM_STOPS
    } else {
        &cfg.palette
    };
    let speed_factor = 0.25 + (f64::from(cfg.speed.clamp(1, 100)) / 100.0) * 2.25;
    let t = t_secs * speed_factor;
    let bw = (f32::from(cfg.bandwidth.max(10)) / 50.0).clamp(0.2, 4.0);

    let mut frame = [[Rgb::BLACK; LEDS_PER_STICK]; 2];

    for (stick, stick_out) in frame.iter_mut().enumerate() {
        let x = if stick == 0 { -0.5_f32 } else { 0.5_f32 };
        for (led, out) in stick_out.iter_mut().enumerate() {
            let flat_idx = stick * LEDS_PER_STICK + led;
            let enabled = cfg.active_mask.get(flat_idx).copied().unwrap_or(true);
            if !enabled {
                *out = Rgb::BLACK;
                continue;
            }

            // Normalized vertical coordinate: top LED = +1.0, bottom LED = -1.0.
            let y = 1.0 - (2.0 * led as f32 / (LEDS_PER_STICK - 1) as f32);

            let raw = match cfg.mode {
                CanvasMode::PerLedStatic => {
                    cfg.per_led.get(flat_idx).copied().unwrap_or(Rgb::CRIMSON)
                }
                CanvasMode::ColorCycle => Rgb::sample_gradient_cycle(stops, (t * 0.25) as f32),
                CanvasMode::Breathing => {
                    let phase = (t * 0.5) as f32;
                    let cycle = phase.floor();
                    let env = 0.5 - 0.5 * ((phase - cycle) * TAU).cos();
                    let base = Rgb::sample_gradient_cycle(stops, cycle / stops.len().max(1) as f32);
                    Rgb::BLACK.lerp(base, env)
                }
                CanvasMode::ColorWave => {
                    let rad = f32::from(cfg.angle) * PI / 180.0;
                    let proj = x * rad.cos() + y * rad.sin();
                    let u = proj * 0.35 / bw - (t * 0.45) as f32;
                    Rgb::sample_gradient_cycle(stops, u)
                }
                CanvasMode::Ripple => {
                    let dist = x.hypot(y);
                    let u = dist * 0.5 / bw - (t * 0.65) as f32;
                    Rgb::sample_gradient_cycle(stops, u)
                }
                CanvasMode::Fire => {
                    let rise = ((LEDS_PER_STICK - 1 - led) as f32) / (LEDS_PER_STICK - 1) as f32;
                    let s = stick as f32;
                    let flicker = 0.55
                        + 0.25 * ((t as f32 * 7.3 + s * 2.1 + rise * 4.5).sin())
                        + 0.20 * ((t as f32 * 13.7 - s * 1.4 + rise * 8.1).cos());
                    let heat = ((1.0 - rise * 0.72) * flicker).clamp(0.0, 1.0);
                    fire_ramp(heat)
                }
                CanvasMode::Rain => {
                    // Two deterministic droplet columns sliding top -> bottom at staggered offsets.
                    let col_phase = (t as f32 * 1.15 + stick as f32 * 0.47).fract();
                    let drop_y = col_phase * (LEDS_PER_STICK as f32 + 3.0);
                    let dist = (led as f32) - drop_y;
                    let intensity = if (-3.0..=0.6).contains(&dist) {
                        ((3.0 + dist) / 3.6).clamp(0.0, 1.0).powi(2)
                    } else {
                        0.0
                    };
                    let drop_color = Rgb::sample_gradient_cycle(stops, (t * 0.08) as f32);
                    Rgb::BLACK.lerp(drop_color, intensity)
                }
                CanvasMode::Reactive => {
                    let pulse_t = (t as f32 * 0.9).fract();
                    let wave_pos = pulse_t * 2.4 - 1.2;
                    let d = (y - wave_pos).abs();
                    let intensity = (1.0 - d * 1.4).clamp(0.0, 1.0);
                    let base = Rgb::sample_gradient_cycle(stops, (t * 0.2) as f32);
                    Rgb::BLACK.lerp(base, intensity)
                }
                CanvasMode::AudioReactive => {
                    // Mirror bass energy from bottom LED (7) upward to top LED (0).
                    let band_idx = LEDS_PER_STICK - 1 - led;
                    let gain = f32::from(cfg.audio_sensitivity.clamp(25, 300)) / 100.0;
                    let level = (audio_bands[band_idx] * gain).clamp(0.0, 1.0);
                    let hue_pos = band_idx as f32 / LEDS_PER_STICK as f32;
                    let band_color = Rgb::sample_gradient_cycle(stops, hue_pos);
                    Rgb::BLACK.lerp(band_color, level)
                }
            };

            *out = raw.scale_brightness(cfg.brightness);
        }
    }

    frame
}

#[inline]
fn fire_ramp(heat: f32) -> Rgb {
    let h = heat.clamp(0.0, 1.0);
    if h < 0.35 {
        Rgb::BLACK.lerp(Rgb::new(180, 12, 0), h / 0.35)
    } else if h < 0.72 {
        Rgb::new(180, 12, 0).lerp(Rgb::new(255, 110, 0), (h - 0.35) / 0.37)
    } else {
        Rgb::new(255, 110, 0).lerp(Rgb::new(255, 225, 140), (h - 0.72) / 0.28)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_all_nine_canvas_modes_cleanly() {
        let modes = [
            CanvasMode::PerLedStatic,
            CanvasMode::ColorCycle,
            CanvasMode::Breathing,
            CanvasMode::ColorWave,
            CanvasMode::Ripple,
            CanvasMode::Fire,
            CanvasMode::Rain,
            CanvasMode::Reactive,
            CanvasMode::AudioReactive,
        ];
        let bands = [0.8, 0.7, 0.5, 0.4, 0.3, 0.2, 0.1, 0.05];
        for mode in modes {
            let cfg = CanvasConfig {
                mode,
                ..Default::default()
            };
            let frame = render_canvas_frame(&cfg, 1.25, &bands);
            assert_eq!(frame.len(), 2);
            assert_eq!(frame[0].len(), 8);
        }
    }

    #[test]
    fn active_mask_blacks_out_disabled_leds() {
        let mut cfg = CanvasConfig {
            mode: CanvasMode::PerLedStatic,
            brightness: 100,
            ..Default::default()
        };
        cfg.per_led[0] = Rgb::WHITE;
        cfg.active_mask[0] = false;
        let frame = render_canvas_frame(&cfg, 0.0, &[0.0; 8]);
        assert_eq!(frame[0][0], Rgb::BLACK);
        assert_ne!(frame[0][1], Rgb::BLACK);
    }
}
