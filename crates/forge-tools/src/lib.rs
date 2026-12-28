//! Brush, eraser, pan tools, and continuous stroke interpolation.

use forge_color::ColorRgba8;
use forge_core::{CanvasSize, TileCoord};
use forge_input::PointerSample;
use forge_raster::TileGrid;
use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Active interactive tool in the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ToolKind {
    #[default]
    Brush,
    Eraser,
    Fill,
    SelectRect,
    Pan,
    VectorPen,
    Move,
    Blur,
    Smudge,
}

/// User-configurable brush/eraser parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BrushSettings {
    /// Brush diameter in canvas pixels.
    pub size: f32,
    /// Opacity in `0.0..=1.0`.
    pub opacity: f32,
    /// Active foreground color.
    pub color: ColorRgba8,
    /// Dab spacing as a fraction of brush diameter.
    pub spacing: f32,
    /// Edge hardness (`0.0` soft airbrush .. `1.0` crisp).
    #[serde(default = "default_hardness")]
    pub hardness: f32,
    /// Scale brush size by stylus pressure.
    #[serde(default = "default_true")]
    pub pressure_size: bool,
    /// Scale opacity by stylus pressure.
    #[serde(default = "default_true")]
    pub pressure_opacity: bool,
}

const fn default_hardness() -> f32 {
    1.0
}

const fn default_true() -> bool {
    true
}

impl Default for BrushSettings {
    fn default() -> Self {
        Self {
            size: 16.0,
            opacity: 1.0,
            color: ColorRgba8::new(24, 24, 28, 255),
            spacing: 0.25,
            hardness: 1.0,
            pressure_size: true,
            pressure_opacity: true,
        }
    }
}

/// Tracks an in-progress stroke for smooth continuous interpolation.
#[derive(Debug, Default)]
pub struct StrokeState {
    last_pos: Option<Vec2>,
    remainder_dist: f32,
}

impl StrokeState {
    /// Reset stroke state when pointer is released.
    pub fn end_stroke(&mut self) {
        self.last_pos = None;
        self.remainder_dist = 0.0;
    }

    /// Apply a pointer sample to `grid` for Brush, Eraser, Blur, or Smudge tools (`None` = infinite canvas).
    pub fn apply_tool_sample_bounded(
        &mut self,
        grid: &mut TileGrid,
        canvas: Option<CanvasSize>,
        sample: PointerSample,
        settings: BrushSettings,
        tool: ToolKind,
    ) -> HashSet<TileCoord> {
        let mut touched = HashSet::new();
        let size_scale = if settings.pressure_size {
            sample.pressure.clamp(0.15, 1.0)
        } else {
            1.0
        };
        let opacity_scale = if settings.pressure_opacity {
            sample.pressure.clamp(0.05, 1.0)
        } else {
            1.0
        };
        let radius = (settings.size * 0.5 * size_scale).max(0.5);
        let step_dist = (settings.size * settings.spacing).max(1.0);
        let effective_opacity = (settings.opacity * opacity_scale).clamp(0.0, 1.0);

        let stamp_at =
            |grid: &mut TileGrid, prev_pt: Vec2, pt: Vec2, touched: &mut HashSet<TileCoord>| {
                let dirty = match tool {
                    ToolKind::Brush => grid.stamp_brush_dab_bounded(
                        canvas,
                        pt.x,
                        pt.y,
                        radius,
                        settings.hardness,
                        settings.color,
                        effective_opacity,
                        false,
                    ),
                    ToolKind::Eraser => grid.stamp_brush_dab_bounded(
                        canvas,
                        pt.x,
                        pt.y,
                        radius,
                        settings.hardness,
                        settings.color,
                        effective_opacity,
                        true,
                    ),
                    ToolKind::Blur => {
                        grid.stamp_blur_dab(canvas, pt.x, pt.y, radius, effective_opacity)
                    }
                    ToolKind::Smudge => grid.stamp_smudge_dab(
                        canvas,
                        prev_pt.x,
                        prev_pt.y,
                        pt.x,
                        pt.y,
                        radius,
                        effective_opacity,
                    ),
                    _ => None,
                };
                if let Some(d) = dirty {
                    touched.extend(d.touched_tiles());
                }
            };

        let Some(prev) = self.last_pos else {
            stamp_at(grid, sample.canvas_pos, sample.canvas_pos, &mut touched);
            self.last_pos = Some(sample.canvas_pos);
            self.remainder_dist = 0.0;
            return touched;
        };

        let delta = sample.canvas_pos - prev;
        let dist = delta.length();
        if dist < 0.001 {
            return touched;
        }

        let dir = delta / dist;
        let mut traveled = step_dist - self.remainder_dist;
        let mut last_step = prev;
        while traveled <= dist {
            let pos = prev + dir * traveled;
            stamp_at(grid, last_step, pos, &mut touched);
            last_step = pos;
            traveled += step_dist;
        }

        self.remainder_dist = dist - (traveled - step_dist);
        self.last_pos = Some(sample.canvas_pos);
        touched
    }

    /// Apply a pointer sample to `grid` for Brush, Eraser, Blur, or Smudge tools.
    pub fn apply_tool_sample(
        &mut self,
        grid: &mut TileGrid,
        canvas: CanvasSize,
        sample: PointerSample,
        settings: BrushSettings,
        tool: ToolKind,
    ) -> HashSet<TileCoord> {
        self.apply_tool_sample_bounded(grid, Some(canvas), sample, settings, tool)
    }

    /// Apply a pointer sample to `grid`, returning all [`TileCoord`]s touched by this step.
    pub fn apply_sample(
        &mut self,
        grid: &mut TileGrid,
        canvas: CanvasSize,
        sample: PointerSample,
        settings: BrushSettings,
        erase: bool,
    ) -> HashSet<TileCoord> {
        let tool = if erase {
            ToolKind::Eraser
        } else {
            ToolKind::Brush
        };
        self.apply_tool_sample(grid, canvas, sample, settings, tool)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuous_stroke_interpolates_across_tiles() {
        let canvas = CanvasSize::new(1024, 512).unwrap();
        let mut grid = TileGrid::new();
        let mut stroke = StrokeState::default();
        let settings = BrushSettings::default();

        let t1 = stroke.apply_sample(
            &mut grid,
            canvas,
            PointerSample::from_mouse(Vec2::new(240.0, 100.0)),
            settings,
            false,
        );
        assert!(t1.contains(&TileCoord { x: 0, y: 0 }));

        let t2 = stroke.apply_sample(
            &mut grid,
            canvas,
            PointerSample::from_mouse(Vec2::new(280.0, 100.0)),
            settings,
            false,
        );
        assert!(t2.contains(&TileCoord { x: 1, y: 0 }));
    }
}
