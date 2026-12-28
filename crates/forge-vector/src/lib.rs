//! Vector graphics, Bezier paths, SVG import/export, and tile rasterization for FORGE 0.2.

pub mod rasterize;
pub mod svg;
pub mod trace;

use forge_color::ColorRgba8;
use forge_core::EntityId;
use glam::Vec2;
use serde::{Deserialize, Serialize};

pub use rasterize::rasterize_vector_to_grid;
pub use svg::{export_svg, import_svg, import_svg_fit};
pub use trace::{TraceOptions, posterize_rgba8_cel_shade, trace_rgba8_to_anime_vectors};

/// A cubic Bezier path segment.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum PathSegment {
    MoveTo(Vec2),
    LineTo(Vec2),
    CubicTo { ctrl1: Vec2, ctrl2: Vec2, to: Vec2 },
    Close,
}

/// Serializable vector path object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VectorPath {
    pub id: EntityId,
    pub segments: Vec<PathSegment>,
    pub stroke_color: Option<ColorRgba8>,
    pub stroke_width: f32,
    pub fill_color: Option<ColorRgba8>,
}

impl VectorPath {
    /// Create a new empty vector path with stroke styling.
    #[must_use]
    pub fn new(
        stroke_color: Option<ColorRgba8>,
        stroke_width: f32,
        fill_color: Option<ColorRgba8>,
    ) -> Self {
        Self {
            id: EntityId::new(),
            segments: Vec::new(),
            stroke_color,
            stroke_width: stroke_width.max(0.5),
            fill_color,
        }
    }

    /// Translate all control points and vertices by `delta`.
    pub fn translate(&mut self, delta: Vec2) {
        for seg in &mut self.segments {
            match seg {
                PathSegment::MoveTo(p) | PathSegment::LineTo(p) => *p += delta,
                PathSegment::CubicTo { ctrl1, ctrl2, to } => {
                    *ctrl1 += delta;
                    *ctrl2 += delta;
                    *to += delta;
                }
                PathSegment::Close => {}
            }
        }
    }

    /// Flatten all Bezier segments into polylines for stroke/fill rasterization.
    #[must_use]
    pub fn flatten_polylines(&self, steps_per_cubic: usize) -> Vec<(Vec<Vec2>, bool)> {
        let mut polylines = Vec::new();
        let mut current = Vec::new();
        let mut cursor = Vec2::ZERO;
        let steps = steps_per_cubic.max(4);

        for &seg in &self.segments {
            match seg {
                PathSegment::MoveTo(p) => {
                    if !current.is_empty() {
                        polylines.push((std::mem::take(&mut current), false));
                    }
                    current.push(p);
                    cursor = p;
                }
                PathSegment::LineTo(p) => {
                    if current.is_empty() {
                        current.push(cursor);
                    }
                    current.push(p);
                    cursor = p;
                }
                PathSegment::CubicTo { ctrl1, ctrl2, to } => {
                    let p0 = cursor;
                    if current.is_empty() {
                        current.push(p0);
                    }
                    for i in 1..=steps {
                        let t = i as f32 / steps as f32;
                        current.push(eval_cubic_bezier(p0, ctrl1, ctrl2, to, t));
                    }
                    cursor = to;
                }
                PathSegment::Close => {
                    if !current.is_empty() {
                        polylines.push((std::mem::take(&mut current), true));
                    }
                }
            }
        }
        if !current.is_empty() {
            polylines.push((current, false));
        }
        polylines
    }
}

/// Evaluate a cubic Bezier curve at parameter `t` in `0.0..=1.0`.
#[must_use]
pub fn eval_cubic_bezier(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, t: f32) -> Vec2 {
    let u = 1.0 - t;
    let tt = t * t;
    let uu = u * u;
    p0 * (uu * u) + p1 * (3.0 * uu * t) + p2 * (3.0 * u * tt) + p3 * (tt * t)
}

/// Collection of vector paths inside a vector layer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VectorContent {
    pub paths: Vec<VectorPath>,
}

impl VectorContent {
    /// Translate every path in this layer by `delta`.
    pub fn translate_all(&mut self, delta: Vec2) {
        for path in &mut self.paths {
            path.translate(delta);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cubic_bezier_endpoints_match() {
        let p0 = Vec2::new(0.0, 0.0);
        let p1 = Vec2::new(10.0, 40.0);
        let p2 = Vec2::new(30.0, 40.0);
        let p3 = Vec2::new(40.0, 0.0);
        assert_eq!(eval_cubic_bezier(p0, p1, p2, p3, 0.0), p0);
        assert_eq!(eval_cubic_bezier(p0, p1, p2, p3, 1.0), p3);
    }
}
