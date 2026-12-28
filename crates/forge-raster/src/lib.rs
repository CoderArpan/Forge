//! 256x256 lazy-allocated tiled raster storage and CPU reference brush/compositing.

pub mod shapes;
pub mod swap;

use forge_color::{BlendMode, ColorRgba8};
use forge_core::{CanvasSize, DirtyRect, TILE_SIZE, TILE_SIZE_I32, TileCoord};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub use swap::TileSwapCache;

/// Byte length of one uncompressed 256x256 RGBA8 tile.
pub const TILE_BYTE_LEN: usize = (TILE_SIZE as usize) * (TILE_SIZE as usize) * 4;

/// A single 256x256 RGBA8 tile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RasterTile {
    /// Row-major RGBA8 pixel buffer (`256 * 256 * 4` bytes).
    pub pixels: Vec<u8>,
}

impl RasterTile {
    /// Allocate a new transparent tile.
    #[must_use]
    pub fn new_transparent() -> Self {
        Self {
            pixels: vec![0; TILE_BYTE_LEN],
        }
    }

    /// Read a pixel at local tile coordinates `(lx, ly)` in `0..256`.
    #[must_use]
    pub fn get_pixel(&self, lx: u32, ly: u32) -> ColorRgba8 {
        let idx = ((ly * TILE_SIZE + lx) * 4) as usize;
        ColorRgba8::new(
            self.pixels[idx],
            self.pixels[idx + 1],
            self.pixels[idx + 2],
            self.pixels[idx + 3],
        )
    }

    /// Write a pixel at local tile coordinates `(lx, ly)` in `0..256`.
    pub fn set_pixel(&mut self, lx: u32, ly: u32, color: ColorRgba8) {
        let idx = ((ly * TILE_SIZE + lx) * 4) as usize;
        self.pixels[idx] = color.r;
        self.pixels[idx + 1] = color.g;
        self.pixels[idx + 2] = color.b;
        self.pixels[idx + 3] = color.a;
    }

    /// Returns `true` if every pixel in this tile has zero alpha.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pixels.as_chunks::<4>().0.iter().all(|px| px[3] == 0)
    }
}

/// Sparse 256x256 tile grid for a raster layer.
///
/// Blank tiles are not allocated until written, keeping RAM usage minimal on low-end hardware.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TileGrid {
    tiles: HashMap<TileCoord, RasterTile>,
    #[serde(skip)]
    dirty_tiles: HashSet<TileCoord>,
}

impl TileGrid {
    /// Create an empty sparse tile grid.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of currently allocated tiles in RAM.
    #[must_use]
    pub fn allocated_tile_count(&self) -> usize {
        self.tiles.len()
    }

    /// Approximate resident heap memory in bytes.
    #[must_use]
    pub fn resident_bytes(&self) -> usize {
        self.tiles.len() * TILE_BYTE_LEN
    }

    /// Read-only access to an allocated tile.
    #[must_use]
    pub fn get_tile(&self, coord: TileCoord) -> Option<&RasterTile> {
        self.tiles.get(&coord)
    }

    /// Remove and return a tile from RAM (used by [`TileSwapCache`] when spilling cold tiles).
    pub fn remove_tile(&mut self, coord: TileCoord) -> Option<RasterTile> {
        self.tiles.remove(&coord)
    }

    /// Mutable access to a tile, allocating it lazily if missing, and marking it dirty.
    pub fn get_or_alloc_tile_mut(&mut self, coord: TileCoord) -> &mut RasterTile {
        self.dirty_tiles.insert(coord);
        self.tiles
            .entry(coord)
            .or_insert_with(RasterTile::new_transparent)
    }

    /// Iterate over all allocated tiles.
    pub fn iter_tiles(&self) -> impl Iterator<Item = (&TileCoord, &RasterTile)> {
        self.tiles.iter()
    }

    /// Drain and return all dirty tile coordinates since the last render sync.
    pub fn take_dirty_tiles(&mut self) -> Vec<TileCoord> {
        self.dirty_tiles.drain().collect()
    }

    /// Mark all allocated tiles as dirty (e.g. after document load).
    pub fn mark_all_dirty(&mut self) {
        self.dirty_tiles.extend(self.tiles.keys().copied());
    }

    /// Reclaim memory by dropping tiles that became completely transparent (e.g. after erasing).
    pub fn prune_empty_tiles(&mut self) -> usize {
        let before = self.tiles.len();
        self.tiles.retain(|coord, tile| {
            let keep = !tile.is_empty();
            if !keep {
                self.dirty_tiles.insert(*coord);
            }
            keep
        });
        before - self.tiles.len()
    }

    /// Read a pixel at global signed canvas coordinates `(px, py)` if allocated.
    #[must_use]
    pub fn get_pixel_canvas_signed(&self, px: i32, py: i32) -> ColorRgba8 {
        let coord = TileCoord::from_pixel_signed(px, py);
        let Some(tile) = self.tiles.get(&coord) else {
            return ColorRgba8::TRANSPARENT;
        };
        let (ox, oy) = coord.pixel_origin_signed();
        tile.get_pixel((px - ox) as u32, (py - oy) as u32)
    }

    /// Read a pixel at global unsigned canvas coordinates `(px, py)` if allocated.
    #[must_use]
    pub fn get_pixel_canvas(&self, px: u32, py: u32) -> ColorRgba8 {
        self.get_pixel_canvas_signed(px as i32, py as i32)
    }

    /// Stamp a circular soft/hard brush dab in CPU reference mode.
    #[allow(clippy::too_many_arguments)]
    pub fn stamp_brush_dab(
        &mut self,
        canvas: CanvasSize,
        cx: f32,
        cy: f32,
        radius: f32,
        color: ColorRgba8,
        opacity: f32,
        erase: bool,
    ) -> Option<DirtyRect> {
        self.stamp_brush_dab_with_hardness(canvas, cx, cy, radius, 1.0, color, opacity, erase)
    }

    /// Stamp a circular brush dab with configurable `hardness` (`0.0`..`1.0`) on finite or infinite (`None`) canvas.
    #[allow(clippy::too_many_arguments)]
    pub fn stamp_brush_dab_bounded(
        &mut self,
        canvas: Option<CanvasSize>,
        cx: f32,
        cy: f32,
        radius: f32,
        hardness: f32,
        color: ColorRgba8,
        opacity: f32,
        erase: bool,
    ) -> Option<DirtyRect> {
        let r = radius.max(0.5);
        let hard = hardness.clamp(0.0, 1.0);
        let min_x = (cx - r).floor() as i32;
        let min_y = (cy - r).floor() as i32;
        let max_x = (cx + r).ceil() as i32 + 1;
        let max_y = (cy + r).ceil() as i32 + 1;
        let dirty = match canvas {
            Some(c) => DirtyRect::clamped(min_x, min_y, max_x, max_y, c)?,
            None => DirtyRect::unbounded(min_x, min_y, max_x, max_y)?,
        };
        let r2 = r * r;
        let base_alpha = (f32::from(color.a) / 255.0) * opacity.clamp(0.0, 1.0);

        for coord in dirty.touched_tiles() {
            let (ox, oy) = coord.pixel_origin_signed();
            let x0 = dirty.min_x.max(ox);
            let y0 = dirty.min_y.max(oy);
            let x1 = dirty.max_x.min(ox + TILE_SIZE_I32);
            let y1 = dirty.max_y.min(oy + TILE_SIZE_I32);

            if erase && !self.tiles.contains_key(&coord) {
                continue;
            }

            let tile = self.get_or_alloc_tile_mut(coord);
            for py in y0..y1 {
                let dy = (py as f32 + 0.5) - cy;
                for px in x0..x1 {
                    let dx = (px as f32 + 0.5) - cx;
                    let dist2 = dx * dx + dy * dy;
                    if dist2 > r2 {
                        continue;
                    }
                    let dist = dist2.sqrt();
                    let norm = dist / r;
                    let edge = if hard >= 0.99 {
                        ((r - dist) / 1.0).clamp(0.0, 1.0)
                    } else {
                        let inner = hard;
                        if norm <= inner {
                            1.0
                        } else {
                            let t = ((norm - inner) / (1.0 - inner)).clamp(0.0, 1.0);
                            1.0 - t * t * (3.0 - 2.0 * t)
                        }
                    };
                    let strength = base_alpha * edge;
                    if strength <= 0.0 {
                        continue;
                    }

                    let lx = (px - ox) as u32;
                    let ly = (py - oy) as u32;
                    let dst = tile.get_pixel(lx, ly);
                    let out = if erase {
                        let new_a = ((f32::from(dst.a) / 255.0) * (1.0 - strength)).clamp(0.0, 1.0);
                        ColorRgba8::new(dst.r, dst.g, dst.b, (new_a * 255.0).round() as u8)
                    } else {
                        blend_over_straight(dst, color, strength)
                    };
                    tile.set_pixel(lx, ly, out);
                }
            }
        }

        Some(dirty)
    }

    /// Stamp a circular brush dab with configurable `hardness` (`0.0` soft airbrush .. `1.0` crisp).
    #[allow(clippy::too_many_arguments)]
    pub fn stamp_brush_dab_with_hardness(
        &mut self,
        canvas: CanvasSize,
        cx: f32,
        cy: f32,
        radius: f32,
        hardness: f32,
        color: ColorRgba8,
        opacity: f32,
        erase: bool,
    ) -> Option<DirtyRect> {
        self.stamp_brush_dab_bounded(
            Some(canvas),
            cx,
            cy,
            radius,
            hardness,
            color,
            opacity,
            erase,
        )
    }

    /// Apply a local 3x3 box blur dab within radius `r` around `(cx, cy)`.
    pub fn stamp_blur_dab(
        &mut self,
        canvas: Option<CanvasSize>,
        cx: f32,
        cy: f32,
        radius: f32,
        strength: f32,
    ) -> Option<DirtyRect> {
        let r = radius.max(1.0);
        let min_x = (cx - r).floor() as i32;
        let min_y = (cy - r).floor() as i32;
        let max_x = (cx + r).ceil() as i32 + 1;
        let max_y = (cy + r).ceil() as i32 + 1;
        let dirty = match canvas {
            Some(c) => DirtyRect::clamped(min_x, min_y, max_x, max_y, c)?,
            None => DirtyRect::unbounded(min_x, min_y, max_x, max_y)?,
        };
        let r2 = r * r;
        let mix = strength.clamp(0.05, 1.0);

        let w = (dirty.max_x - dirty.min_x) as usize;
        let h = (dirty.max_y - dirty.min_y) as usize;
        let mut blurred = vec![ColorRgba8::TRANSPARENT; w * h];

        for py in dirty.min_y..dirty.max_y {
            let dy = (py as f32 + 0.5) - cy;
            for px in dirty.min_x..dirty.max_x {
                let dx = (px as f32 + 0.5) - cx;
                if dx * dx + dy * dy > r2 {
                    continue;
                }
                let mut sum = [0u32; 4];
                let mut count = 0u32;
                for oy in -1i32..=1 {
                    for ox in -1i32..=1 {
                        let sx = match canvas {
                            Some(c) => (px + ox).clamp(0, c.width as i32 - 1),
                            None => px + ox,
                        };
                        let sy = match canvas {
                            Some(c) => (py + oy).clamp(0, c.height as i32 - 1),
                            None => py + oy,
                        };
                        let c = self.get_pixel_canvas_signed(sx, sy);
                        sum[0] += u32::from(c.r);
                        sum[1] += u32::from(c.g);
                        sum[2] += u32::from(c.b);
                        sum[3] += u32::from(c.a);
                        count += 1;
                    }
                }
                let orig = self.get_pixel_canvas_signed(px, py);
                let avg = ColorRgba8::new(
                    (sum[0] / count) as u8,
                    (sum[1] / count) as u8,
                    (sum[2] / count) as u8,
                    (sum[3] / count) as u8,
                );
                let lerp_ch = |a: u8, b: u8| -> u8 {
                    (f32::from(a) + (f32::from(b) - f32::from(a)) * mix).round() as u8
                };
                blurred[((py - dirty.min_y) as usize) * w + (px - dirty.min_x) as usize] =
                    ColorRgba8::new(
                        lerp_ch(orig.r, avg.r),
                        lerp_ch(orig.g, avg.g),
                        lerp_ch(orig.b, avg.b),
                        lerp_ch(orig.a, avg.a),
                    );
            }
        }

        for py in dirty.min_y..dirty.max_y {
            let dy = (py as f32 + 0.5) - cy;
            for px in dirty.min_x..dirty.max_x {
                let dx = (px as f32 + 0.5) - cx;
                if dx * dx + dy * dy > r2 {
                    continue;
                }
                let out = blurred[((py - dirty.min_y) as usize) * w + (px - dirty.min_x) as usize];
                if out.a == 0 && self.get_pixel_canvas_signed(px, py).a == 0 {
                    continue;
                }
                let coord = TileCoord::from_pixel_signed(px, py);
                let (ox, oy) = coord.pixel_origin_signed();
                let tile = self.get_or_alloc_tile_mut(coord);
                tile.set_pixel((px - ox) as u32, (py - oy) as u32, out);
            }
        }

        Some(dirty)
    }

    /// Smudge pixels along `(prev_x, prev_y) -> (cx, cy)` within radius `r`.
    #[allow(clippy::too_many_arguments)]
    pub fn stamp_smudge_dab(
        &mut self,
        canvas: Option<CanvasSize>,
        prev_x: f32,
        prev_y: f32,
        cx: f32,
        cy: f32,
        radius: f32,
        strength: f32,
    ) -> Option<DirtyRect> {
        let r = radius.max(1.0);
        let min_x = (cx - r).floor() as i32;
        let min_y = (cy - r).floor() as i32;
        let max_x = (cx + r).ceil() as i32 + 1;
        let max_y = (cy + r).ceil() as i32 + 1;
        let dirty = match canvas {
            Some(c) => DirtyRect::clamped(min_x, min_y, max_x, max_y, c)?,
            None => DirtyRect::unbounded(min_x, min_y, max_x, max_y)?,
        };
        let r2 = r * r;
        let mix = strength.clamp(0.05, 0.95);
        let shift_x = (prev_x - cx).round() as i32;
        let shift_y = (prev_y - cy).round() as i32;

        let w = (dirty.max_x - dirty.min_x) as usize;
        let h = (dirty.max_y - dirty.min_y) as usize;
        let mut out_buf = vec![ColorRgba8::TRANSPARENT; w * h];

        for py in dirty.min_y..dirty.max_y {
            let dy = (py as f32 + 0.5) - cy;
            for px in dirty.min_x..dirty.max_x {
                let dx = (px as f32 + 0.5) - cx;
                if dx * dx + dy * dy > r2 {
                    continue;
                }
                let sx = match canvas {
                    Some(c) => (px + shift_x).clamp(0, c.width as i32 - 1),
                    None => px + shift_x,
                };
                let sy = match canvas {
                    Some(c) => (py + shift_y).clamp(0, c.height as i32 - 1),
                    None => py + shift_y,
                };
                let src = self.get_pixel_canvas_signed(sx, sy);
                let dst = self.get_pixel_canvas_signed(px, py);
                let lerp_ch = |a: u8, b: u8| -> u8 {
                    (f32::from(a) + (f32::from(b) - f32::from(a)) * mix).round() as u8
                };
                out_buf[((py - dirty.min_y) as usize) * w + (px - dirty.min_x) as usize] =
                    ColorRgba8::new(
                        lerp_ch(dst.r, src.r),
                        lerp_ch(dst.g, src.g),
                        lerp_ch(dst.b, src.b),
                        lerp_ch(dst.a, src.a),
                    );
            }
        }

        for py in dirty.min_y..dirty.max_y {
            let dy = (py as f32 + 0.5) - cy;
            for px in dirty.min_x..dirty.max_x {
                let dx = (px as f32 + 0.5) - cx;
                if dx * dx + dy * dy > r2 {
                    continue;
                }
                let out = out_buf[((py - dirty.min_y) as usize) * w + (px - dirty.min_x) as usize];
                if out.a == 0 && self.get_pixel_canvas_signed(px, py).a == 0 {
                    continue;
                }
                let coord = TileCoord::from_pixel_signed(px, py);
                let (ox, oy) = coord.pixel_origin_signed();
                let tile = self.get_or_alloc_tile_mut(coord);
                tile.set_pixel((px - ox) as u32, (py - oy) as u32, out);
            }
        }

        Some(dirty)
    }
}

/// CPU reference Porter-Duff "source over" blend for straight-alpha RGBA8 pixels.
#[must_use]
pub fn blend_over_straight(dst: ColorRgba8, src: ColorRgba8, src_alpha_scale: f32) -> ColorRgba8 {
    blend_with_mode(dst, src, src_alpha_scale, BlendMode::Normal)
}

/// Blend `src` over `dst` using the specified [`BlendMode`].
#[must_use]
pub fn blend_with_mode(
    dst: ColorRgba8,
    src: ColorRgba8,
    src_alpha_scale: f32,
    mode: BlendMode,
) -> ColorRgba8 {
    let sa = (f32::from(src.a) / 255.0) * src_alpha_scale.clamp(0.0, 1.0);
    let da = f32::from(dst.a) / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-6 {
        return ColorRgba8::TRANSPARENT;
    }

    let inv_out_a = 1.0 / out_a;
    let blend_ch = |d: u8, s: u8| -> u8 {
        let df = f32::from(d) / 255.0;
        let sf = f32::from(s) / 255.0;
        let mixed = match mode {
            BlendMode::Normal => sf,
            BlendMode::Multiply => df * sf,
            BlendMode::Screen => 1.0 - (1.0 - df) * (1.0 - sf),
            BlendMode::Overlay => {
                if df < 0.5 {
                    2.0 * df * sf
                } else {
                    1.0 - 2.0 * (1.0 - df) * (1.0 - sf)
                }
            }
            BlendMode::Add => (df + sf).min(1.0),
        };
        let blended = sf * (1.0 - da) + mixed * da;
        let out = (blended * sa + df * da * (1.0 - sa)) * inv_out_a;
        (out.clamp(0.0, 1.0) * 255.0).round() as u8
    };

    ColorRgba8::new(
        blend_ch(dst.r, src.r),
        blend_ch(dst.g, src.g),
        blend_ch(dst.b, src.b),
        (out_a.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazy_tile_allocation_and_brush_dab() {
        let canvas = CanvasSize::new(1024, 1024).unwrap();
        let mut grid = TileGrid::new();
        assert_eq!(grid.allocated_tile_count(), 0);

        let dirty = grid.stamp_brush_dab(
            canvas,
            100.0,
            100.0,
            10.0,
            ColorRgba8::new(255, 0, 0, 255),
            1.0,
            false,
        );
        assert!(dirty.is_some());
        assert_eq!(grid.allocated_tile_count(), 1);
        let tile = grid.get_tile(TileCoord { x: 0, y: 0 }).unwrap();
        assert_eq!(tile.get_pixel(100, 100), ColorRgba8::new(255, 0, 0, 255));
    }
}
