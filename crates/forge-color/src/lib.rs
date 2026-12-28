//! Color spaces, RGBA8/linear conversions, and beginner-friendly starter palettes.

use serde::{Deserialize, Serialize};

/// Color space metadata stored with documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ColorSpace {
    #[default]
    Srgb,
    LinearSrgb,
    DisplayP3,
}

/// High-dynamic-range linear RGBA color for 16F/32F compositing without banding.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ColorLinearF32 {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl ColorLinearF32 {
    #[must_use]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Convert sRGB 8-bit color to linear-light floating point.
    #[must_use]
    pub fn from_srgb8(c: ColorRgba8) -> Self {
        Self {
            r: srgb_to_linear(f32::from(c.r) / 255.0),
            g: srgb_to_linear(f32::from(c.g) / 255.0),
            b: srgb_to_linear(f32::from(c.b) / 255.0),
            a: f32::from(c.a) / 255.0,
        }
    }

    /// Convert linear-light color back to sRGB 8-bit.
    #[must_use]
    pub fn to_srgb8(self) -> ColorRgba8 {
        ColorRgba8::new(
            (linear_to_srgb(self.r).clamp(0.0, 1.0) * 255.0).round() as u8,
            (linear_to_srgb(self.g).clamp(0.0, 1.0) * 255.0).round() as u8,
            (linear_to_srgb(self.b).clamp(0.0, 1.0) * 255.0).round() as u8,
            (self.a.clamp(0.0, 1.0) * 255.0).round() as u8,
        )
    }

    /// Convert linear sRGB into linear Display-P3 gamut.
    #[must_use]
    pub fn to_display_p3(self) -> Self {
        Self {
            r: 0.822_462 * self.r + 0.177_538 * self.g,
            g: 0.033_194 * self.r + 0.966_806 * self.g,
            b: 0.017_083 * self.r + 0.072_397 * self.g + 0.910_520 * self.b,
            a: self.a,
        }
    }
}

/// IEC 61966-2-1 sRGB EOTF (sRGB -> linear).
#[must_use]
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// IEC 61966-2-1 inverse EOTF (linear -> sRGB).
#[must_use]
pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Layer blending modes for compositing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Add,
}

impl BlendMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Multiply => "Multiply",
            Self::Screen => "Screen",
            Self::Overlay => "Overlay",
            Self::Add => "Add",
        }
    }

    pub const ALL: [Self; 5] = [
        Self::Normal,
        Self::Multiply,
        Self::Screen,
        Self::Overlay,
        Self::Add,
    ];
}

/// 8-bit per channel sRGB color with straight alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorRgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl ColorRgba8 {
    pub const TRANSPARENT: Self = Self::new(0, 0, 0, 0);
    pub const BLACK: Self = Self::new(0, 0, 0, 255);
    pub const WHITE: Self = Self::new(255, 255, 255, 255);

    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    #[must_use]
    pub fn to_f32_rgba(self) -> [f32; 4] {
        [
            f32::from(self.r) / 255.0,
            f32::from(self.g) / 255.0,
            f32::from(self.b) / 255.0,
            f32::from(self.a) / 255.0,
        ]
    }
}

/// Curated beginner-friendly starter palette for quick illustration.
#[must_use]
pub fn starter_palette() -> Vec<ColorRgba8> {
    vec![
        ColorRgba8::new(24, 24, 28, 255),    // Charcoal Ink
        ColorRgba8::new(250, 250, 252, 255), // Paper White
        ColorRgba8::new(235, 87, 87, 255),   // Coral Red
        ColorRgba8::new(242, 153, 74, 255),  // Warm Orange
        ColorRgba8::new(242, 201, 76, 255),  // Sun Yellow
        ColorRgba8::new(39, 174, 96, 255),   // Leaf Green
        ColorRgba8::new(45, 156, 219, 255),  // Sky Blue
        ColorRgba8::new(155, 81, 224, 255),  // Violet
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_palette_is_non_empty() {
        assert!(!starter_palette().is_empty());
    }

    #[test]
    fn srgb_linear_roundtrip_is_exact() {
        for v in [0, 12, 64, 128, 200, 255] {
            let c = ColorRgba8::new(v, v, v, 255);
            let back = ColorLinearF32::from_srgb8(c).to_srgb8();
            assert_eq!(back, c);
        }
    }
}
