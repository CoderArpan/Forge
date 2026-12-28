//! Image-to-Anime vector tracing: converts raster photos or sketches into clean,
//! simplified [`VectorPath`] ink contours using Gaussian smoothing, multi-channel Sobel,
//! non-maximum suppression, hysteresis thresholding, and RDP simplification.

use crate::{PathSegment, VectorContent, VectorPath};
use forge_color::ColorRgba8;
use glam::Vec2;

/// Configuration for Image-to-Anime vector tracing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraceOptions {
    /// High gradient threshold in `[0.04, 0.9]` for strong anime ink edges.
    pub edge_threshold: f32,
    /// Output vector ink stroke width in canvas pixels.
    pub stroke_width: f32,
    /// Ramer-Douglas-Peucker simplification tolerance in pixels.
    pub simplify_tolerance: f32,
    /// Minimum polyline point count to keep (filters tiny noise speckles).
    pub min_points: usize,
}

impl Default for TraceOptions {
    fn default() -> Self {
        Self {
            edge_threshold: 0.11,
            stroke_width: 1.6,
            simplify_tolerance: 1.1,
            min_points: 6,
        }
    }
}

/// Trace an RGBA8 image into crisp anime-style vector ink outlines ([`VectorContent`]).
#[must_use]
pub fn trace_rgba8_to_anime_vectors(
    rgba: &[u8],
    width: u32,
    height: u32,
    options: TraceOptions,
) -> VectorContent {
    let mut content = VectorContent::default();
    if width < 5 || height < 5 || rgba.len() < (width * height * 4) as usize {
        return content;
    }

    let w = width as usize;
    let h = height as usize;

    // 1. Extract RGB + perceptual luminance (blended over white for transparent areas)
    let mut r_buf = vec![1.0_f32; w * h];
    let mut g_buf = vec![1.0_f32; w * h];
    let mut b_buf = vec![1.0_f32; w * h];
    let mut lum = vec![1.0_f32; w * h];

    for (i, px) in rgba.as_chunks::<4>().0.iter().take(w * h).enumerate() {
        let a = f32::from(px[3]) / 255.0;
        let r = (f32::from(px[0]) / 255.0) * a + (1.0 - a);
        let g = (f32::from(px[1]) / 255.0) * a + (1.0 - a);
        let b = (f32::from(px[2]) / 255.0) * a + (1.0 - a);
        r_buf[i] = r;
        g_buf[i] = g;
        b_buf[i] = b;
        // Gamma-boosted luminance lifts dark-scene contrast (night/shadow anime details)
        let l = 0.299 * r + 0.587 * g + 0.114 * b;
        lum[i] = l.sqrt();
    }

    // 2. 3x3 Gaussian blur on luminance & chroma to suppress JPEG compression noise
    let lum_s = gaussian_3x3(&lum, w, h);
    let r_s = gaussian_3x3(&r_buf, w, h);
    let g_s = gaussian_3x3(&g_buf, w, h);
    let b_s = gaussian_3x3(&b_buf, w, h);

    // 3. Multi-channel Sobel gradient (max of perceptual lum & RGB channels)
    let mut mag = vec![0.0_f32; w * h];
    let mut gx_arr = vec![0.0_f32; w * h];
    let mut gy_arr = vec![0.0_f32; w * h];

    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let (gx_l, gy_l) = sobel_at(&lum_s, w, x, y);
            let (gx_r, gy_r) = sobel_at(&r_s, w, x, y);
            let (gx_g, gy_g) = sobel_at(&g_s, w, x, y);
            let (gx_b, gy_b) = sobel_at(&b_s, w, x, y);

            let m_l = gx_l.hypot(gy_l);
            let m_c = gx_r.hypot(gy_r).max(gx_g.hypot(gy_g)).max(gx_b.hypot(gy_b));
            let idx = y * w + x;
            if m_l >= m_c {
                mag[idx] = m_l * 0.25;
                gx_arr[idx] = gx_l;
                gy_arr[idx] = gy_l;
            } else {
                mag[idx] = m_c * 0.25;
                gx_arr[idx] = gx_r + gx_g + gx_b;
                gy_arr[idx] = gy_r + gy_g + gy_b;
            }
        }
    }

    // 4. Non-Maximum Suppression (1px thin anime lines)
    let mut nms = vec![0.0_f32; w * h];
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let idx = y * w + x;
            let m = mag[idx];
            if m <= 1e-4 {
                continue;
            }
            let gx = gx_arr[idx];
            let gy = gy_arr[idx];
            let angle = gy.atan2(gx).to_degrees();
            let a = if angle < 0.0 { angle + 180.0 } else { angle };

            let (n1, n2) = if !(22.5..157.5).contains(&a) {
                (mag[y * w + (x - 1)], mag[y * w + (x + 1)])
            } else if (22.5..67.5).contains(&a) {
                (mag[(y - 1) * w + (x + 1)], mag[(y + 1) * w + (x - 1)])
            } else if (67.5..112.5).contains(&a) {
                (mag[(y - 1) * w + x], mag[(y + 1) * w + x])
            } else {
                (mag[(y - 1) * w + (x - 1)], mag[(y + 1) * w + (x + 1)])
            };

            if m >= n1 && m >= n2 {
                nms[idx] = m;
            }
        }
    }

    // 5. Hysteresis double thresholding (strong edges pull in connected weak edges)
    let high = options.edge_threshold.clamp(0.04, 0.9);
    let low = high * 0.42;
    let mut edges = vec![false; w * h];
    let mut stack = Vec::new();

    for y in 2..(h - 2) {
        for x in 2..(w - 2) {
            let idx = y * w + x;
            if nms[idx] >= high {
                edges[idx] = true;
                stack.push((x, y));
            }
        }
    }

    const DIRS: [(isize, isize); 8] = [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ];

    while let Some((cx, cy)) = stack.pop() {
        for &(dx, dy) in &DIRS {
            let nx = cx as isize + dx;
            let ny = cy as isize + dy;
            if nx >= 2 && nx < (w - 2) as isize && ny >= 2 && ny < (h - 2) as isize {
                let nidx = ny as usize * w + nx as usize;
                if !edges[nidx] && nms[nidx] >= low {
                    edges[nidx] = true;
                    stack.push((nx as usize, ny as usize));
                }
            }
        }
    }

    // 6. 8-connected contour tracing + RDP simplification
    let mut visited = vec![false; w * h];
    for start_y in 2..(h - 2) {
        for start_x in 2..(w - 2) {
            let start_idx = start_y * w + start_x;
            if !edges[start_idx] || visited[start_idx] {
                continue;
            }

            let mut chain = Vec::new();
            let mut cx = start_x;
            let mut cy = start_y;
            loop {
                let idx = cy * w + cx;
                visited[idx] = true;
                chain.push(Vec2::new(cx as f32 + 0.5, cy as f32 + 0.5));

                let mut next_pt = None;
                for &(dx, dy) in &DIRS {
                    let nx = cx as isize + dx;
                    let ny = cy as isize + dy;
                    if nx >= 2 && nx < (w - 2) as isize && ny >= 2 && ny < (h - 2) as isize {
                        let nidx = ny as usize * w + nx as usize;
                        if edges[nidx] && !visited[nidx] {
                            next_pt = Some((nx as usize, ny as usize));
                            break;
                        }
                    }
                }

                if let Some((nx, ny)) = next_pt {
                    cx = nx;
                    cy = ny;
                } else {
                    break;
                }
            }

            if chain.len() < options.min_points.max(2) {
                continue;
            }

            let simplified = rdp_simplify(&chain, options.simplify_tolerance.max(0.25));
            if simplified.len() < 2 {
                continue;
            }

            let mut path = VectorPath::new(Some(ColorRgba8::BLACK), options.stroke_width, None);
            path.segments.push(PathSegment::MoveTo(simplified[0]));
            for &pt in &simplified[1..] {
                path.segments.push(PathSegment::LineTo(pt));
            }
            if (simplified[0] - *simplified.last().unwrap_or(&simplified[0])).length() <= 4.0 {
                path.segments.push(PathSegment::Close);
            }
            content.paths.push(path);
        }
    }

    content
}

fn gaussian_3x3(src: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut dst = src.to_vec();
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let sum = src[(y - 1) * w + (x - 1)]
                + 2.0 * src[(y - 1) * w + x]
                + src[(y - 1) * w + (x + 1)]
                + 2.0 * src[y * w + (x - 1)]
                + 4.0 * src[y * w + x]
                + 2.0 * src[y * w + (x + 1)]
                + src[(y + 1) * w + (x - 1)]
                + 2.0 * src[(y + 1) * w + x]
                + src[(y + 1) * w + (x + 1)];
            dst[y * w + x] = sum / 16.0;
        }
    }
    dst
}

fn sobel_at(buf: &[f32], w: usize, x: usize, y: usize) -> (f32, f32) {
    let at = |xx: usize, yy: usize| buf[yy * w + xx];
    let gx = -at(x - 1, y - 1) + at(x + 1, y - 1) - 2.0 * at(x - 1, y) + 2.0 * at(x + 1, y)
        - at(x - 1, y + 1)
        + at(x + 1, y + 1);
    let gy = -at(x - 1, y - 1) - 2.0 * at(x, y - 1) - at(x + 1, y - 1)
        + at(x - 1, y + 1)
        + 2.0 * at(x, y + 1)
        + at(x + 1, y + 1);
    (gx, gy)
}

/// Cel-shade posterize an RGBA8 image into flat anime color bands.
#[must_use]
pub fn posterize_rgba8_cel_shade(rgba: &[u8], levels: u8) -> Vec<u8> {
    let levels = f32::from(levels.max(2));
    let mut out = rgba.to_vec();
    for px in out.as_chunks_mut::<4>().0.iter_mut() {
        for ch in &mut px[0..3] {
            let norm = f32::from(*ch) / 255.0;
            let quantized = (norm * levels).floor() / (levels - 1.0);
            *ch = (quantized.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    out
}

fn rdp_simplify(points: &[Vec2], eps: f32) -> Vec<Vec2> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let a = points[0];
    let b = points[points.len() - 1];
    let mut max_dist = 0.0_f32;
    let mut split_idx = 0;

    for (i, &p) in points.iter().enumerate().take(points.len() - 1).skip(1) {
        let d = point_segment_distance(p, a, b);
        if d > max_dist {
            max_dist = d;
            split_idx = i;
        }
    }

    if max_dist > eps {
        let mut left = rdp_simplify(&points[..=split_idx], eps);
        let right = rdp_simplify(&points[split_idx..], eps);
        left.pop();
        left.extend(right);
        left
    } else {
        vec![a, b]
    }
}

fn point_segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 <= 1e-6 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anime_tracer_extracts_square_contour() {
        let w = 64u32;
        let h = 64u32;
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        for y in 16..48 {
            for x in 16..48 {
                let idx = ((y * w + x) * 4) as usize;
                rgba[idx] = 30;
                rgba[idx + 1] = 30;
                rgba[idx + 2] = 40;
                rgba[idx + 3] = 255;
            }
        }
        let traced = trace_rgba8_to_anime_vectors(&rgba, w, h, TraceOptions::default());
        assert!(!traced.paths.is_empty(), "tracer should emit ink contours");
    }
}
