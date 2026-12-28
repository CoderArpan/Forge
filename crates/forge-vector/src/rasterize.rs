//! CPU rasterization of vector paths into 256x256 sparse [`TileGrid`]s.

use crate::{VectorContent, VectorPath};
use forge_core::CanvasSize;
use forge_raster::TileGrid;
use glam::Vec2;

/// Rasterize all paths in `content` into a sparse [`TileGrid`].
#[must_use]
pub fn rasterize_vector_to_grid(content: &VectorContent, canvas: CanvasSize) -> TileGrid {
    let mut grid = TileGrid::new();
    for path in &content.paths {
        rasterize_path(&mut grid, path, canvas);
    }
    grid
}

fn rasterize_path(grid: &mut TileGrid, path: &VectorPath, canvas: CanvasSize) {
    let polylines = path.flatten_polylines(16);

    // Fill closed polygons using scanline even-odd rule when fill_color is set
    if let Some(fill) = path.fill_color {
        for (pts, closed) in &polylines {
            if !*closed || pts.len() < 3 {
                continue;
            }
            fill_polygon(grid, pts, canvas, fill);
        }
    }

    // Stroke polylines
    if let Some(stroke) = path.stroke_color {
        let radius = (path.stroke_width * 0.5).max(0.5);
        let step_dist = (radius * 0.5).max(1.0);
        for (pts, closed) in &polylines {
            if pts.len() < 2 {
                continue;
            }
            for win in pts.windows(2) {
                stroke_segment(grid, canvas, win[0], win[1], radius, step_dist, stroke);
            }
            if *closed && let (Some(&last), Some(&first)) = (pts.last(), pts.first()) {
                stroke_segment(grid, canvas, last, first, radius, step_dist, stroke);
            }
        }
    }
}

fn stroke_segment(
    grid: &mut TileGrid,
    canvas: CanvasSize,
    a: Vec2,
    b: Vec2,
    radius: f32,
    step_dist: f32,
    color: forge_color::ColorRgba8,
) {
    let delta = b - a;
    let dist = delta.length();
    let steps = (dist / step_dist).ceil().max(1.0) as u32;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let p = a + delta * t;
        grid.stamp_brush_dab(canvas, p.x, p.y, radius, color, 1.0, false);
    }
}

fn fill_polygon(
    grid: &mut TileGrid,
    pts: &[Vec2],
    canvas: CanvasSize,
    color: forge_color::ColorRgba8,
) {
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for p in pts {
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    let y0 = (min_y.floor() as i32).max(0) as u32;
    let y1 = ((max_y.ceil() as i32) + 1).min(canvas.height as i32).max(0) as u32;
    let n = pts.len();

    for py in y0..y1 {
        let sy = py as f32 + 0.5;
        let mut xs = Vec::new();
        for i in 0..n {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            if (a.y <= sy && b.y > sy) || (b.y <= sy && a.y > sy) {
                let t = (sy - a.y) / (b.y - a.y);
                xs.push(a.x + t * (b.x - a.x));
            }
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        for pair in xs.as_chunks::<2>().0 {
            let x0 = (pair[0].floor() as i32).max(0) as u32;
            let x1 = ((pair[1].ceil() as i32).min(canvas.width as i32)).max(0) as u32;
            for px in x0..x1 {
                let coord = forge_core::TileCoord::from_pixel(px, py);
                let (ox, oy) = coord.pixel_origin();
                let tile = grid.get_or_alloc_tile_mut(coord);
                tile.set_pixel(px - ox, py - oy, color);
            }
        }
    }
}
