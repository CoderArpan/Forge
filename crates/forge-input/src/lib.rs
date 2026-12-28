//! Input abstraction decoupling window/tablet events from FORGE tools.

use glam::Vec2;
use serde::{Deserialize, Serialize};

/// Pressure response curve for stylus/tablet input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PressureCurve {
    #[default]
    Linear,
    Soft,
    Firm,
}

impl PressureCurve {
    /// Map raw pressure in `0.0..=1.0` through the selected curve.
    #[must_use]
    pub fn evaluate(self, raw: f32) -> f32 {
        let p = raw.clamp(0.0, 1.0);
        match self {
            Self::Linear => p,
            Self::Soft => p.sqrt(),
            Self::Firm => p * p,
        }
    }
}

/// Normalized pointer sample supporting mouse, tablet pressure, tilt, and eraser-end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerSample {
    /// Position in canvas pixel coordinates.
    pub canvas_pos: Vec2,
    /// Normalized pressure in `0.0..=1.0` (defaults to `1.0` for mouse input).
    pub pressure: f32,
    /// Stylus X tilt in `-1.0..=1.0`.
    pub tilt_x: f32,
    /// Stylus Y tilt in `-1.0..=1.0`.
    pub tilt_y: f32,
    /// Whether the stylus eraser end is active.
    pub is_eraser: bool,
}

impl PointerSample {
    #[must_use]
    pub const fn from_mouse(canvas_pos: Vec2) -> Self {
        Self {
            canvas_pos,
            pressure: 1.0,
            tilt_x: 0.0,
            tilt_y: 0.0,
            is_eraser: false,
        }
    }

    #[must_use]
    pub fn from_stylus(canvas_pos: Vec2, raw_pressure: f32, curve: PressureCurve) -> Self {
        Self {
            canvas_pos,
            pressure: curve.evaluate(raw_pressure),
            tilt_x: 0.0,
            tilt_y: 0.0,
            is_eraser: false,
        }
    }

    #[must_use]
    pub fn from_stylus_full(
        canvas_pos: Vec2,
        raw_pressure: f32,
        tilt_x: f32,
        tilt_y: f32,
        is_eraser: bool,
        curve: PressureCurve,
    ) -> Self {
        Self {
            canvas_pos,
            pressure: curve.evaluate(raw_pressure),
            tilt_x: tilt_x.clamp(-1.0, 1.0),
            tilt_y: tilt_y.clamp(-1.0, 1.0),
            is_eraser,
        }
    }
}

/// Raw hardware stylus packet (e.g. from Windows Ink `POINTER_PEN_INFO` or Linux `libinput`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StylusPacket {
    /// Raw hardware pressure in `0..=max_pressure` (Windows Ink uses `0..=1024`).
    pub raw_pressure: u32,
    pub max_pressure: u32,
    /// Tilt angles in degrees (`-90..=90`).
    pub tilt_x_deg: f32,
    pub tilt_y_deg: f32,
    /// Hardware eraser-end button/tip flag.
    pub eraser_active: bool,
}

impl StylusPacket {
    /// Convert a raw Windows Ink / tablet packet into a normalized [`PointerSample`].
    #[must_use]
    pub fn into_pointer_sample(self, canvas_pos: Vec2, curve: PressureCurve) -> PointerSample {
        let denom = self.max_pressure.max(1) as f32;
        let norm_pressure = (self.raw_pressure as f32 / denom).clamp(0.0, 1.0);
        PointerSample::from_stylus_full(
            canvas_pos,
            norm_pressure,
            (self.tilt_x_deg / 90.0).clamp(-1.0, 1.0),
            (self.tilt_y_deg / 90.0).clamp(-1.0, 1.0),
            self.eraser_active,
            curve,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_ink_stylus_packet_normalizes_pressure_tilt_and_eraser() {
        let pkt = StylusPacket {
            raw_pressure: 512,
            max_pressure: 1024,
            tilt_x_deg: 45.0,
            tilt_y_deg: -45.0,
            eraser_active: true,
        };
        let sample = pkt.into_pointer_sample(Vec2::new(10.0, 20.0), PressureCurve::Linear);
        assert!((sample.pressure - 0.5).abs() < 1e-5);
        assert!((sample.tilt_x - 0.5).abs() < 1e-5);
        assert!((sample.tilt_y + 0.5).abs() < 1e-5);
        assert!(sample.is_eraser);
    }
}
