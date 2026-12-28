//! Shape, gradient, and image-blit rasterizers operating directly on [`TileGrid`].

use crate::{TileGrid, blend_over_straight};
use forge_color::ColorRgba8;
use forge_core::{CanvasSize, TILE_SIZE, TILE_SIZE_I32, TileCoord};

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    let fa = f32::from(a);
    let fb = f32::from(b);
    (fa + (fb - fa) * t).clamp(0.0, 255.0).round() as u8
}

fn lerp_color(a: ColorRgba8, b: ColorRgba8, t: f32) -> ColorRgba8 {
    let t = t.clamp(0.0, 1.0);
    ColorRgba8::new(
        lerp_u8(a.r, b.r, t),
        lerp_u8(a.g, b.g, t),
        lerp_u8(a.b, b.b, t),
        lerp_u8(a.a, b.a, t),
    )
}

impl TileGrid {
    /// Fill the canvas with a smooth linear gradient from `from` to `to`.
    pub fn fill_linear_gradient(
        &mut self,
        canvas: CanvasSize,
        from: [f32; 2],
        to: [f32; 2],
        color_start: ColorRgba8,
        color_end: ColorRgba8,
    ) {
        let dx = to[0] - from[0];
        let dy = to[1] - from[1];
        let len2 = (dx * dx + dy * dy).max(1e-6);

        let tx_count = canvas.width.div_ceil(TILE_SIZE) as i32;
        let ty_count = canvas.height.div_ceil(TILE_SIZE) as i32;
        for ty in 0..ty_count {
            for tx in 0..tx_count {
                let coord = TileCoord { x: tx, y: ty };
                let tile = self.get_or_alloc_tile_mut(coord);
                let x_start = tx * TILE_SIZE_I32;
                let y_start = ty * TILE_SIZE_I32;
                let x_end = (x_start + TILE_SIZE_I32).min(canvas.width as i32);
                let y_end = (y_start + TILE_SIZE_I32).min(canvas.height as i32);

                for py in y_start..y_end {
                    let ly = (py - y_start) as u32;
                    let py_f = py as f32 + 0.5;
                    for px in x_start..x_end {
                        let lx = (px - x_start) as u32;
                        let px_f = px as f32 + 0.5;
                        let t = (((px_f - from[0]) * dx + (py_f - from[1]) * dy) / len2)
                            .clamp(0.0, 1.0);
                        let src = lerp_color(color_start, color_end, t);
                        let dst = tile.get_pixel(lx, ly);
                        tile.set_pixel(lx, ly, blend_over_straight(dst, src, 1.0));
                    }
                }
            }
        }
    }

    /// Stamp a smooth radial gradient / soft glow centered at `(cx, cy)`.
    pub fn fill_radial_gradient(
        &mut self,
        canvas: CanvasSize,
        cx: f32,
        cy: f32,
        radius: f32,
        inner_color: ColorRgba8,
        outer_color: ColorRgba8,
    ) {
        let r = radius.max(1.0);
        let min_x = ((cx - r).floor() as i32).max(0);
        let max_x = ((cx + r).ceil() as i32).min(canvas.width as i32 - 1);
        let min_y = ((cy - r).floor() as i32).max(0);
        let max_y = ((cy + r).ceil() as i32).min(canvas.height as i32 - 1);
        if min_x > max_x || min_y > max_y {
            return;
        }

        let tx0 = min_x.div_euclid(TILE_SIZE_I32);
        let tx1 = max_x.div_euclid(TILE_SIZE_I32);
        let ty0 = min_y.div_euclid(TILE_SIZE_I32);
        let ty1 = max_y.div_euclid(TILE_SIZE_I32);

        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                let coord = TileCoord { x: tx, y: ty };
                let tile = self.get_or_alloc_tile_mut(coord);
                let x_start = (tx * TILE_SIZE_I32).max(min_x);
                let x_end = (tx * TILE_SIZE_I32 + TILE_SIZE_I32 - 1).min(max_x);
                let y_start = (ty * TILE_SIZE_I32).max(min_y);
                let y_end = (ty * TILE_SIZE_I32 + TILE_SIZE_I32 - 1).min(max_y);

                for py in y_start..=y_end {
                    let ly = (py - ty * TILE_SIZE_I32) as u32;
                    let dy = (py as f32 + 0.5) - cy;
                    for px in x_start..=x_end {
                        let dx = (px as f32 + 0.5) - cx;
                        let dist = (dx * dx + dy * dy).sqrt();
                        if dist <= r {
                            let t = dist / r;
                            let src = lerp_color(inner_color, outer_color, t);
                            let lx = (px - tx * TILE_SIZE_I32) as u32;
                            let dst = tile.get_pixel(lx, ly);
                            tile.set_pixel(lx, ly, blend_over_straight(dst, src, 1.0));
                        }
                    }
                }
            }
        }
    }

    /// Draw a crisp axis-aligned rectangle (filled or outlined).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_rect(
        &mut self,
        canvas: CanvasSize,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        color: ColorRgba8,
        filled: bool,
        stroke_width: f32,
    ) {
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        let x0 = x.floor() as i32;
        let y0 = y.floor() as i32;
        let x1 = (x + width).ceil() as i32;
        let y1 = (y + height).ceil() as i32;

        let cx0 = x0.max(0);
        let cy0 = y0.max(0);
        let cx1 = x1.min(canvas.width as i32);
        let cy1 = y1.min(canvas.height as i32);
        if cx0 >= cx1 || cy0 >= cy1 {
            return;
        }

        let sw = stroke_width.max(1.0).ceil() as i32;
        for py in cy0..cy1 {
            for px in cx0..cx1 {
                let inside_stroke =
                    filled || px < x0 + sw || px >= x1 - sw || py < y0 + sw || py >= y1 - sw;
                if inside_stroke {
                    let coord = TileCoord {
                        x: px.div_euclid(TILE_SIZE_I32),
                        y: py.div_euclid(TILE_SIZE_I32),
                    };
                    let lx = px.rem_euclid(TILE_SIZE_I32) as u32;
                    let ly = py.rem_euclid(TILE_SIZE_I32) as u32;
                    let tile = self.get_or_alloc_tile_mut(coord);
                    let dst = tile.get_pixel(lx, ly);
                    tile.set_pixel(lx, ly, blend_over_straight(dst, color, 1.0));
                }
            }
        }
    }

    /// Draw a filled or outlined polygon using scanline even-odd rasterization.
    pub fn draw_polygon(
        &mut self,
        canvas: CanvasSize,
        points: &[[f32; 2]],
        color: ColorRgba8,
        filled: bool,
        stroke_width: f32,
    ) {
        if points.len() < 2 {
            return;
        }
        if !filled || points.len() < 3 {
            let radius = (stroke_width * 0.5).max(0.5);
            for i in 0..points.len() {
                let a = points[i];
                let b = points[(i + 1) % points.len()];
                if !filled && i + 1 == points.len() && points.len() == 2 {
                    break;
                }
                let dist = ((b[0] - a[0]).hypot(b[1] - a[1])).max(1.0);
                let steps = (dist / (radius * 0.5).max(0.5)).ceil() as usize;
                for s in 0..=steps {
                    let t = s as f32 / steps.max(1) as f32;
                    self.stamp_brush_dab(
                        canvas,
                        a[0] + (b[0] - a[0]) * t,
                        a[1] + (b[1] - a[1]) * t,
                        radius,
                        color,
                        1.0,
                        false,
                    );
                }
            }
            return;
        }

        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &[px, py] in points {
            min_x = min_x.min(px);
            max_x = max_x.max(px);
            min_y = min_y.min(py);
            max_y = max_y.max(py);
        }

        let y0 = (min_y.floor() as i32).max(0);
        let y1 = (max_y.ceil() as i32).min(canvas.height as i32 - 1);
        let x_min_clamp = (min_x.floor() as i32).max(0);
        let x_max_clamp = (max_x.ceil() as i32).min(canvas.width as i32 - 1);

        let mut intersections = Vec::with_capacity(points.len());
        for py in y0..=y1 {
            let sy = py as f32 + 0.5;
            intersections.clear();
            for i in 0..points.len() {
                let p1 = points[i];
                let p2 = points[(i + 1) % points.len()];
                if (p1[1] <= sy && p2[1] > sy) || (p2[1] <= sy && p1[1] > sy) {
                    let t = (sy - p1[1]) / (p2[1] - p1[1]);
                    intersections.push(p1[0] + t * (p2[0] - p1[0]));
                }
            }
            intersections.sort_by(f32::total_cmp);
            for pair in intersections.as_chunks::<2>().0 {
                let sx0 = (pair[0].ceil() as i32).max(x_min_clamp);
                let sx1 = (pair[1].floor() as i32).min(x_max_clamp);
                for px in sx0..=sx1 {
                    let coord = TileCoord {
                        x: px.div_euclid(TILE_SIZE_I32),
                        y: py.div_euclid(TILE_SIZE_I32),
                    };
                    let lx = px.rem_euclid(TILE_SIZE_I32) as u32;
                    let ly = py.rem_euclid(TILE_SIZE_I32) as u32;
                    let tile = self.get_or_alloc_tile_mut(coord);
                    let dst = tile.get_pixel(lx, ly);
                    tile.set_pixel(lx, ly, blend_over_straight(dst, color, 1.0));
                }
            }
        }
    }

    /// Blit an RGBA8 image buffer into the tile grid, clipped to `canvas`.
    pub fn blit_rgba8(&mut self, canvas: CanvasSize, src_rgba: &[u8], src_w: u32, src_h: u32) {
        let w = src_w.min(canvas.width);
        let h = src_h.min(canvas.height);
        for ty in 0..h.div_ceil(256) {
            for tx in 0..w.div_ceil(256) {
                let tile = self.get_or_alloc_tile_mut(TileCoord {
                    x: tx as i32,
                    y: ty as i32,
                });
                let y_end = ((ty + 1) * 256).min(h);
                let x_end = ((tx + 1) * 256).min(w);
                for y in (ty * 256)..y_end {
                    for x in (tx * 256)..x_end {
                        let idx = ((y * src_w + x) * 4) as usize;
                        if idx + 3 < src_rgba.len() {
                            tile.set_pixel(
                                x % 256,
                                y % 256,
                                ColorRgba8::new(
                                    src_rgba[idx],
                                    src_rgba[idx + 1],
                                    src_rgba[idx + 2],
                                    src_rgba[idx + 3],
                                ),
                            );
                        }
                    }
                }
            }
        }
    }

    /// Bounded contiguous flood fill (Paint Bucket) within `[0..canvas.width, 0..canvas.height]`.
    pub fn flood_fill(
        &mut self,
        canvas: CanvasSize,
        start_x: i32,
        start_y: i32,
        fill_color: ColorRgba8,
        tolerance: u8,
    ) {
        if start_x < 0
            || start_y < 0
            || start_x >= canvas.width as i32
            || start_y >= canvas.height as i32
        {
            return;
        }
        let target = self.get_pixel_canvas_signed(start_x, start_y);
        if target == fill_color {
            return;
        }
        let w = canvas.width as usize;
        let h = canvas.height as usize;
        let mut visited = vec![false; w * h];
        let mut stack = vec![(start_x as usize, start_y as usize)];
        visited[start_y as usize * w + start_x as usize] = true;

        let tol = i16::from(tolerance);
        let matches = |c: ColorRgba8| -> bool {
            (i16::from(c.r) - i16::from(target.r)).abs() <= tol
                && (i16::from(c.g) - i16::from(target.g)).abs() <= tol
                && (i16::from(c.b) - i16::from(target.b)).abs() <= tol
                && (i16::from(c.a) - i16::from(target.a)).abs() <= tol
        };

        while let Some((x, y)) = stack.pop() {
            let coord = TileCoord {
                x: (x as i32).div_euclid(TILE_SIZE_I32),
                y: (y as i32).div_euclid(TILE_SIZE_I32),
            };
            let lx = (x as i32).rem_euclid(TILE_SIZE_I32) as u32;
            let ly = (y as i32).rem_euclid(TILE_SIZE_I32) as u32;
            self.get_or_alloc_tile_mut(coord)
                .set_pixel(lx, ly, fill_color);

            let neighbors = [
                (x.wrapping_sub(1), y, x > 0),
                (x + 1, y, x + 1 < w),
                (x, y.wrapping_sub(1), y > 0),
                (x, y + 1, y + 1 < h),
            ];
            for (nx, ny, ok) in neighbors {
                if ok {
                    let nidx = ny * w + nx;
                    if !visited[nidx] && matches(self.get_pixel_canvas(nx as u32, ny as u32)) {
                        visited[nidx] = true;
                        stack.push((nx, ny));
                    }
                }
            }
        }
    }

    /// Reference-aware flood fill (samples boundaries from `ref_rgba` and writes into `self`).
    pub fn flood_fill_with_reference(
        &mut self,
        canvas: CanvasSize,
        ref_rgba: &[u8],
        start_x: i32,
        start_y: i32,
        fill_color: ColorRgba8,
        tolerance: u8,
    ) {
        if start_x < 0
            || start_y < 0
            || start_x >= canvas.width as i32
            || start_y >= canvas.height as i32
        {
            return;
        }
        let w = canvas.width as usize;
        let h = canvas.height as usize;
        if ref_rgba.len() < w * h * 4 {
            self.flood_fill(canvas, start_x, start_y, fill_color, tolerance);
            return;
        }
        let s_idx = (start_y as usize * w + start_x as usize) * 4;
        let target = ColorRgba8::new(
            ref_rgba[s_idx],
            ref_rgba[s_idx + 1],
            ref_rgba[s_idx + 2],
            ref_rgba[s_idx + 3],
        );
        let tol = i16::from(tolerance);
        let matches = |idx: usize| -> bool {
            let b = idx * 4;
            (i16::from(ref_rgba[b]) - i16::from(target.r)).abs() <= tol
                && (i16::from(ref_rgba[b + 1]) - i16::from(target.g)).abs() <= tol
                && (i16::from(ref_rgba[b + 2]) - i16::from(target.b)).abs() <= tol
                && (i16::from(ref_rgba[b + 3]) - i16::from(target.a)).abs() <= tol
        };

        let mut visited = vec![false; w * h];
        let mut stack = vec![(start_x as usize, start_y as usize)];
        visited[start_y as usize * w + start_x as usize] = true;

        while let Some((x, y)) = stack.pop() {
            let coord = TileCoord {
                x: (x as i32).div_euclid(TILE_SIZE_I32),
                y: (y as i32).div_euclid(TILE_SIZE_I32),
            };
            let lx = (x as i32).rem_euclid(TILE_SIZE_I32) as u32;
            let ly = (y as i32).rem_euclid(TILE_SIZE_I32) as u32;
            self.get_or_alloc_tile_mut(coord)
                .set_pixel(lx, ly, fill_color);

            let neighbors = [
                (x.wrapping_sub(1), y, x > 0),
                (x + 1, y, x + 1 < w),
                (x, y.wrapping_sub(1), y > 0),
                (x, y + 1, y + 1 < h),
            ];
            for (nx, ny, ok) in neighbors {
                if ok {
                    let nidx = ny * w + nx;
                    if !visited[nidx] && matches(nidx) {
                        visited[nidx] = true;
                        stack.push((nx, ny));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradients_rect_and_polygon_rasterize_cleanly() {
        let canvas = CanvasSize::new(256, 256).unwrap();
        let mut grid = TileGrid::new();
        grid.fill_linear_gradient(
            canvas,
            [0.0, 0.0],
            [0.0, 256.0],
            ColorRgba8::new(10, 20, 60, 255),
            ColorRgba8::new(240, 120, 60, 255),
        );
        grid.fill_radial_gradient(
            canvas,
            128.0,
            64.0,
            48.0,
            ColorRgba8::new(255, 255, 200, 200),
            ColorRgba8::new(255, 200, 100, 0),
        );
        grid.draw_rect(
            canvas,
            40.0,
            150.0,
            60.0,
            80.0,
            ColorRgba8::new(25, 25, 35, 255),
            true,
            1.0,
        );
        grid.draw_polygon(
            canvas,
            &[[120.0, 180.0], [180.0, 140.0], [220.0, 210.0]],
            ColorRgba8::new(230, 180, 40, 255),
            true,
            1.0,
        );

        assert_eq!(
            grid.get_pixel_canvas(50, 180),
            ColorRgba8::new(25, 25, 35, 255)
        );
        assert_eq!(
            grid.get_pixel_canvas(175, 175),
            ColorRgba8::new(230, 180, 40, 255)
        );
        assert_ne!(
            grid.get_pixel_canvas(10, 10),
            grid.get_pixel_canvas(10, 250)
        );
    }
}
