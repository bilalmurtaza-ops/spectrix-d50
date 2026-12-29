//! RGB and HSL color primitives and hardware color-format conversions.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Default XPG Prime preset color swatches (matches `DefaultColorMapping`).
pub const DEFAULT_SWATCHES: [Rgb; 8] = [
    Rgb::new(255, 0, 0),
    Rgb::new(189, 63, 0),
    Rgb::new(126, 126, 0),
    Rgb::new(63, 189, 0),
    Rgb::new(0, 255, 0),
    Rgb::new(0, 189, 0),
    Rgb::new(0, 127, 127),
    Rgb::new(0, 63, 189),
];

/// Twelve-stop full rainbow wheel used by Spectrum and Wave previews.
pub const SPECTRUM_STOPS: [Rgb; 12] = [
    Rgb::new(255, 0, 128),
    Rgb::new(255, 0, 255),
    Rgb::new(128, 0, 255),
    Rgb::new(0, 0, 255),
    Rgb::new(0, 128, 255),
    Rgb::new(0, 255, 255),
    Rgb::new(0, 255, 128),
    Rgb::new(0, 255, 0),
    Rgb::new(128, 255, 0),
    Rgb::new(255, 255, 0),
    Rgb::new(255, 128, 0),
    Rgb::new(255, 0, 0),
];

/// Errors produced when parsing color representations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ColorError {
    /// Hex color string was not 6 hexadecimal characters (with optional `#`).
    #[error("invalid hex color '{0}': expected #RRGGBB or RRGGBB")]
    InvalidHex(String),
}

/// 24-bit sRGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Default for Rgb {
    fn default() -> Self {
        Self::CRIMSON
    }
}

impl Rgb {
    pub const BLACK: Self = Self::new(0, 0, 0);
    pub const WHITE: Self = Self::new(255, 255, 255);
    pub const CRIMSON: Self = Self::new(228, 0, 43);
    pub const DEFAULT_ORCHID: Self = Self::new(220, 77, 223);

    /// Constructs a new `Rgb` color.
    #[inline]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parses `#RRGGBB` or `RRGGBB` case-insensitively.
    pub fn from_hex(input: &str) -> Result<Self, ColorError> {
        let trimmed = input.trim();
        let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
        if hex.len() != 6 || !hex.is_ascii() {
            return Err(ColorError::InvalidHex(input.to_string()));
        }
        let r = u8::from_str_radix(&hex[0..2], 16)
            .map_err(|_| ColorError::InvalidHex(input.to_string()))?;
        let g = u8::from_str_radix(&hex[2..4], 16)
            .map_err(|_| ColorError::InvalidHex(input.to_string()))?;
        let b = u8::from_str_radix(&hex[4..6], 16)
            .map_err(|_| ColorError::InvalidHex(input.to_string()))?;
        Ok(Self::new(r, g, b))
    }

    /// Formats as uppercase `#RRGGBB`.
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Scales brightness linearly by `brightness_pct` (clamped to `0..=100`).
    ///
    /// Matches XPG Prime's `DramSeries.js` rounding behavior.
    #[must_use]
    #[inline]
    pub fn scale_brightness(self, brightness_pct: u8) -> Self {
        let factor = f32::from(brightness_pct.min(100)) / 100.0;
        Self {
            r: (f32::from(self.r) * factor).round().clamp(0.0, 255.0) as u8,
            g: (f32::from(self.g) * factor).round().clamp(0.0, 255.0) as u8,
            b: (f32::from(self.b) * factor).round().clamp(0.0, 255.0) as u8,
        }
    }

    /// Encodes as ENE Aura DDR4 wire order `[R, B, G]` (green and blue swapped).
    #[inline]
    pub const fn to_rbg_bytes(self) -> [u8; 3] {
        [self.r, self.b, self.g]
    }

    /// Decodes ENE Aura DDR4 wire order `[R, B, G]` back to `Rgb`.
    #[inline]
    pub const fn from_rbg_bytes(bytes: [u8; 3]) -> Self {
        Self::new(bytes[0], bytes[2], bytes[1])
    }

    /// Encodes as Win32 `COLORREF` (`0x00BBGGRR`) expected by `IAacLedDevice`.
    #[inline]
    pub const fn to_colorref(self) -> u32 {
        (self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16)
    }

    /// Decodes a Win32 `COLORREF` (`0x00BBGGRR`) back to `Rgb`.
    #[inline]
    pub const fn from_colorref(colorref: u32) -> Self {
        Self::new(
            (colorref & 0xFF) as u8,
            ((colorref >> 8) & 0xFF) as u8,
            ((colorref >> 16) & 0xFF) as u8,
        )
    }

    /// Linearly interpolates between `self` and `other` with `t` clamped to `0.0..=1.0`.
    #[must_use]
    #[inline]
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let lerp_u8 = |a: u8, b: u8| -> u8 {
            let fa = f32::from(a);
            let fb = f32::from(b);
            (fa + (fb - fa) * t).round().clamp(0.0, 255.0) as u8
        };
        Self::new(
            lerp_u8(self.r, other.r),
            lerp_u8(self.g, other.g),
            lerp_u8(self.b, other.b),
        )
    }

    /// Samples a closed cyclic multi-stop gradient at phase `t` in `[0.0, 1.0)`.
    pub fn sample_gradient_cycle(stops: &[Self], t: f32) -> Self {
        if stops.is_empty() {
            return Self::BLACK;
        }
        if stops.len() == 1 {
            return stops[0];
        }
        let wrapped = t.rem_euclid(1.0);
        let scaled = wrapped * stops.len() as f32;
        let idx = (scaled.floor() as usize) % stops.len();
        let next = (idx + 1) % stops.len();
        let frac = scaled - scaled.floor();
        stops[idx].lerp(stops[next], frac)
    }
}

/// Hue-Saturation-Lightness representation (`h` in `[0, 360)`, `s`/`l` in `[0, 1]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsl {
    pub h: f32,
    pub s: f32,
    pub l: f32,
}

impl Hsl {
    /// Creates a normalized `Hsl` value.
    pub fn new(h: f32, s: f32, l: f32) -> Self {
        Self {
            h: h.rem_euclid(360.0),
            s: s.clamp(0.0, 1.0),
            l: l.clamp(0.0, 1.0),
        }
    }

    /// Converts HSL into 24-bit `Rgb`.
    pub fn to_rgb(self) -> Rgb {
        if self.s <= f32::EPSILON {
            let v = (self.l * 255.0).round().clamp(0.0, 255.0) as u8;
            return Rgb::new(v, v, v);
        }
        let q = if self.l < 0.5 {
            self.l * (1.0 + self.s)
        } else {
            self.l + self.s - self.l * self.s
        };
        let p = 2.0 * self.l - q;
        let hk = self.h / 360.0;
        let to_channel = |t_in: f32| -> u8 {
            let t = t_in.rem_euclid(1.0);
            let c = if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            };
            (c * 255.0).round().clamp(0.0, 255.0) as u8
        };
        Rgb::new(
            to_channel(hk + 1.0 / 3.0),
            to_channel(hk),
            to_channel(hk - 1.0 / 3.0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip() {
        let c = Rgb::from_hex("#dc4ddf").expect("valid hex");
        assert_eq!(c, Rgb::new(220, 77, 223));
        assert_eq!(c.to_hex(), "#DC4DDF");
        assert_eq!(Rgb::from_hex("00ff88").unwrap(), Rgb::new(0, 255, 136));
        assert!(Rgb::from_hex("12345").is_err());
        assert!(Rgb::from_hex("#GGGGGG").is_err());
    }

    #[test]
    fn ene_rbg_and_colorref_encoding() {
        let pure_green = Rgb::new(0, 255, 0);
        // Hardware stores [R, B, G] -> pure green must place 255 at byte index 2.
        assert_eq!(pure_green.to_rbg_bytes(), [0, 0, 255]);
        assert_eq!(Rgb::from_rbg_bytes([0, 0, 255]), pure_green);

        let mixed = Rgb::new(0x12, 0x34, 0x56);
        assert_eq!(mixed.to_rbg_bytes(), [0x12, 0x56, 0x34]);
        assert_eq!(mixed.to_colorref(), 0x0056_3412);
        assert_eq!(Rgb::from_colorref(0x0056_3412), mixed);
    }

    #[test]
    fn brightness_scaling_clamps() {
        let c = Rgb::new(200, 100, 50);
        assert_eq!(c.scale_brightness(0), Rgb::BLACK);
        assert_eq!(c.scale_brightness(50), Rgb::new(100, 50, 25));
        assert_eq!(c.scale_brightness(100), c);
        assert_eq!(c.scale_brightness(250), c);
    }

    #[test]
    fn hsl_primaries() {
        assert_eq!(Hsl::new(0.0, 1.0, 0.5).to_rgb(), Rgb::new(255, 0, 0));
        assert_eq!(Hsl::new(120.0, 1.0, 0.5).to_rgb(), Rgb::new(0, 255, 0));
        assert_eq!(Hsl::new(240.0, 1.0, 0.5).to_rgb(), Rgb::new(0, 0, 255));
        assert_eq!(Hsl::new(0.0, 0.0, 0.0).to_rgb(), Rgb::BLACK);
    }
}
