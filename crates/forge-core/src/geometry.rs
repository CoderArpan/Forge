//! Canvas geometry, 256x256 signed tile coordinates (supporting infinite canvas), dirty rectangles, and viewport transforms.

use crate::error::{ForgeError, ForgeResult};
use glam::Vec2;
use serde::{Deserialize, Serialize};

/// Standard tile edge length in pixels (256x256) for sparse raster storage.
pub const TILE_SIZE: u32 = 256;
pub const TILE_SIZE_I32: i32 = 256;

/// Pixel dimensions of a finite canvas (also used as the default viewport reference for infinite canvases).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanvasSize {
    pub width: u32,
    pub height: u32,
}

impl CanvasSize {
    /// Maximum supported finite canvas dimension per axis for MVP safety.
    pub const MAX_AXIS: u32 = 16_384;

    /// Validate and construct a new [`CanvasSize`].
    pub fn new(width: u32, height: u32) -> ForgeResult<Self> {
        if width == 0 || height == 0 {
            return Err(ForgeError::InvalidDimensions {
                width,
                height,
                reason: "width and height must be greater than zero",
            });
        }
        if width > Self::MAX_AXIS || height > Self::MAX_AXIS {
            return Err(ForgeError::InvalidDimensions {
                width,
                height,
                reason: "dimensions exceed maximum supported canvas size",
            });
        }
        Ok(Self { width, height })
    }

    /// Number of horizontal tiles needed to cover this finite canvas.
    #[must_use]
    pub const fn tiles_x(&self) -> u32 {
        self.width.div_ceil(TILE_SIZE)
    }

    /// Number of vertical tiles needed to cover this finite canvas.
    #[must_use]
    pub const fn tiles_y(&self) -> u32 {
        self.height.div_ceil(TILE_SIZE)
    }
}

/// Signed coordinates of a 256x256 tile in tile-grid space (supports negative coordinates for infinite canvases).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TileCoord {
    pub x: i32,
    pub y: i32,
}

impl TileCoord {
    /// Convert an unsigned pixel coordinate to the containing tile coordinate.
    #[must_use]
    pub const fn from_pixel(px: u32, py: u32) -> Self {
        Self {
            x: (px / TILE_SIZE) as i32,
            y: (py / TILE_SIZE) as i32,
        }
    }

    /// Convert a signed pixel coordinate (positive or negative) to the containing tile coordinate.
    #[must_use]
    pub const fn from_pixel_signed(px: i32, py: i32) -> Self {
        Self {
            x: px.div_euclid(TILE_SIZE_I32),
            y: py.div_euclid(TILE_SIZE_I32),
        }
    }

    /// Top-left pixel origin of this tile in canvas space (signed).
    #[must_use]
    pub const fn pixel_origin_signed(&self) -> (i32, i32) {
        (self.x * TILE_SIZE_I32, self.y * TILE_SIZE_I32)
    }

    /// Top-left pixel origin for finite non-negative tiles.
    #[must_use]
    pub const fn pixel_origin(&self) -> (u32, u32) {
        let ux = if self.x > 0 { self.x as u32 } else { 0 };
        let uy = if self.y > 0 { self.y as u32 } else { 0 };
        (ux * TILE_SIZE, uy * TILE_SIZE)
    }
}

/// Axis-aligned pixel bounding box for dirty-region tracking (supports negative coordinates).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirtyRect {
    pub min_x: i32,
    pub min_y: i32,
    /// Exclusive right edge.
    pub max_x: i32,
    /// Exclusive bottom edge.
    pub max_y: i32,
}

impl DirtyRect {
    /// Create an unbounded dirty rect for infinite canvas mode, returning `None` if empty.
    #[must_use]
    pub const fn unbounded(min_x: i32, min_y: i32, max_x: i32, max_y: i32) -> Option<Self> {
        if min_x >= max_x || min_y >= max_y {
            return None;
        }
        Some(Self {
            min_x,
            min_y,
            max_x,
            max_y,
        })
    }

    /// Create a dirty rect clamped to `canvas`, returning `None` if empty.
    #[must_use]
    pub fn clamped(
        min_x: i32,
        min_y: i32,
        max_x: i32,
        max_y: i32,
        canvas: CanvasSize,
    ) -> Option<Self> {
        let cx0 = min_x.max(0);
        let cy0 = min_y.max(0);
        let cx1 = max_x.min(canvas.width as i32);
        let cy1 = max_y.min(canvas.height as i32);
        if cx0 >= cx1 || cy0 >= cy1 {
            return None;
        }
        Some(Self {
            min_x: cx0,
            min_y: cy0,
            max_x: cx1,
            max_y: cy1,
        })
    }

    /// Iterate over all [`TileCoord`]s overlapped by this dirty rectangle.
    pub fn touched_tiles(&self) -> impl Iterator<Item = TileCoord> {
        let tx0 = self.min_x.div_euclid(TILE_SIZE_I32);
        let ty0 = self.min_y.div_euclid(TILE_SIZE_I32);
        let tx1 = (self.max_x - 1).div_euclid(TILE_SIZE_I32);
        let ty1 = (self.max_y - 1).div_euclid(TILE_SIZE_I32);
        (ty0..=ty1).flat_map(move |y| (tx0..=tx1).map(move |x| TileCoord { x, y }))
    }
}

/// Camera transform mapping between screen pixels and canvas pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ViewportTransform {
    /// Canvas center offset in screen pixels relative to the viewport center.
    pub pan: Vec2,
    /// Zoom factor (`1.0` = 100%, `0.05`..=`32.0`).
    pub zoom: f32,
}

impl Default for ViewportTransform {
    fn default() -> Self {
        Self {
            pan: Vec2::ZERO,
            zoom: 1.0,
        }
    }
}

impl ViewportTransform {
    pub const MIN_ZOOM: f32 = 0.05;
    pub const MAX_ZOOM: f32 = 32.0;

    /// Clamp zoom to a safe interactive range.
    pub fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(Self::MIN_ZOOM, Self::MAX_ZOOM);
    }

    /// Convert a screen-space point (relative to viewport center) to canvas coordinates.
    #[must_use]
    pub fn screen_to_canvas(&self, screen_from_center: Vec2, canvas: CanvasSize) -> Vec2 {
        let canvas_center = Vec2::new(canvas.width as f32 * 0.5, canvas.height as f32 * 0.5);
        (screen_from_center - self.pan) / self.zoom + canvas_center
    }

    /// Convert a canvas-space point to screen-space (relative to viewport center).
    #[must_use]
    pub fn canvas_to_screen(&self, canvas_pos: Vec2, canvas: CanvasSize) -> Vec2 {
        let canvas_center = Vec2::new(canvas.width as f32 * 0.5, canvas.height as f32 * 0.5);
        (canvas_pos - canvas_center) * self.zoom + self.pan
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirty_rect_enumerates_touched_tiles() {
        let canvas = CanvasSize::new(1024, 1024).unwrap();
        let rect = DirtyRect::clamped(250, 250, 260, 260, canvas).unwrap();
        let tiles: Vec<_> = rect.touched_tiles().collect();
        assert_eq!(
            tiles,
            vec![
                TileCoord { x: 0, y: 0 },
                TileCoord { x: 1, y: 0 },
                TileCoord { x: 0, y: 1 },
                TileCoord { x: 1, y: 1 },
            ]
        );
    }

    #[test]
    fn negative_coordinates_map_to_negative_tiles() {
        let rect = DirtyRect::unbounded(-10, -10, 10, 10).unwrap();
        let tiles: Vec<_> = rect.touched_tiles().collect();
        assert_eq!(
            tiles,
            vec![
                TileCoord { x: -1, y: -1 },
                TileCoord { x: 0, y: -1 },
                TileCoord { x: -1, y: 0 },
                TileCoord { x: 0, y: 0 },
            ]
        );
    }

    #[test]
    fn viewport_roundtrip() {
        let canvas = CanvasSize::new(1280, 720).unwrap();
        let vp = ViewportTransform {
            pan: Vec2::new(40.0, -25.0),
            zoom: 2.0,
        };
        let pt = Vec2::new(300.0, 180.0);
        let screen = vp.canvas_to_screen(pt, canvas);
        let back = vp.screen_to_canvas(screen, canvas);
        assert!((back - pt).length() < 1e-4);
    }
}
