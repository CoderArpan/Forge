//! CPU reference layer compositing for export, thumbnails, onion skin, and CPU fallback.

use forge_3d::render_scene3d_to_grid;
use forge_color::{BlendMode, ColorRgba8};
use forge_core::{TILE_SIZE, TileCoord};
use forge_document::{Document, LayerContent};
use forge_raster::{TileGrid, blend_with_mode};
use forge_vector::rasterize_vector_to_grid;
use std::borrow::Cow;

/// Composite all visible layers of a [`Document`] into a flat RGBA8 buffer (`width * height * 4`).
#[must_use]
pub fn composite_document_rgba8(doc: &Document) -> Vec<u8> {
    let w = doc.size.width as usize;
    let h = doc.size.height as usize;
    let mut out = vec![0u8; w * h * 4];

    for px in out.as_chunks_mut::<4>().0 {
        px[0] = doc.background.r;
        px[1] = doc.background.g;
        px[2] = doc.background.b;
        px[3] = doc.background.a;
    }

    let mut prev_alpha_grid: Option<TileGrid> = None;

    for layer in &doc.layers {
        if !layer.visible || layer.opacity <= 0.0 {
            prev_alpha_grid = None;
            continue;
        }
        let clip_mask = if layer.clipped_to_below {
            prev_alpha_grid.as_ref()
        } else {
            None
        };
        let (offset, scale, rot_deg) = layer.transform_at_frame(doc.timeline.current_frame);
        let has_xform = offset[0].abs() > 0.01
            || offset[1].abs() > 0.01
            || (scale - 1.0).abs() > 0.001
            || rot_deg.abs() > 0.01;

        let curr_grid: Option<TileGrid> = match &layer.content {
            LayerContent::Raster(grid) => {
                if has_xform {
                    let xformed = transform_grid(grid, doc.size, offset, scale, rot_deg);
                    blend_grid_into_doc(
                        &mut out,
                        doc,
                        &xformed,
                        layer.opacity,
                        layer.blend_mode,
                        None,
                        clip_mask,
                    );
                    Some(xformed)
                } else {
                    blend_grid_into_doc(
                        &mut out,
                        doc,
                        grid,
                        layer.opacity,
                        layer.blend_mode,
                        None,
                        clip_mask,
                    );
                    Some(grid.clone())
                }
            }
            LayerContent::Vector(vec) => {
                let raw = rasterize_vector_to_grid(vec, doc.size);
                let grid = if has_xform {
                    transform_grid(&raw, doc.size, offset, scale, rot_deg)
                } else {
                    raw
                };
                blend_grid_into_doc(
                    &mut out,
                    doc,
                    &grid,
                    layer.opacity,
                    layer.blend_mode,
                    None,
                    clip_mask,
                );
                Some(grid)
            }
            LayerContent::Scene3D(scene) => {
                let grid = render_scene3d_to_grid(scene, doc.size);
                blend_grid_into_doc(
                    &mut out,
                    doc,
                    &grid,
                    layer.opacity,
                    layer.blend_mode,
                    None,
                    clip_mask,
                );
                Some(grid)
            }
            LayerContent::Animation(track) => {
                let f = doc.timeline.current_frame;
                if !doc.timeline.is_playing {
                    if let Some(pin) = doc.timeline.pinned_ref_frame
                        && pin != f
                        && let Some(ref_grid) = track.get_frame(pin)
                    {
                        blend_grid_into_doc(
                            &mut out,
                            doc,
                            ref_grid,
                            layer.opacity * 0.25,
                            BlendMode::Normal,
                            Some([255, 190, 60]),
                            None,
                        );
                    }
                    if doc.timeline.onion_skin_enabled {
                        if f > 0
                            && doc.timeline.pinned_ref_frame != Some(f - 1)
                            && let Some(prev) = track.get_frame(f - 1)
                        {
                            blend_grid_into_doc(
                                &mut out,
                                doc,
                                prev,
                                layer.opacity * 0.25,
                                BlendMode::Normal,
                                Some([70, 140, 255]),
                                None,
                            );
                        }
                        if f + 1 < doc.timeline.frame_count
                            && doc.timeline.pinned_ref_frame != Some(f + 1)
                            && let Some(next) = track.get_frame(f + 1)
                        {
                            blend_grid_into_doc(
                                &mut out,
                                doc,
                                next,
                                layer.opacity * 0.20,
                                BlendMode::Normal,
                                Some([70, 210, 120]),
                                None,
                            );
                        }
                    }
                }
                if let Some(curr) = track.get_frame(f) {
                    blend_grid_into_doc(
                        &mut out,
                        doc,
                        curr,
                        layer.opacity,
                        layer.blend_mode,
                        None,
                        clip_mask,
                    );
                    Some(curr.clone())
                } else {
                    None
                }
            }
        };
        if !layer.clipped_to_below {
            prev_alpha_grid = curr_grid;
        }
    }

    if !doc.timeline.camera_keyframes.is_empty() {
        let (pan, zoom) = doc.timeline.camera_at_frame(doc.timeline.current_frame);
        if pan[0].abs() > 0.01 || pan[1].abs() > 0.01 || (zoom - 1.0).abs() > 0.001 {
            let src = out.clone();
            let cx = w as f32 * 0.5;
            let cy = h as f32 * 0.5;
            let inv_z = 1.0 / zoom.max(0.1);
            for py in 0..h {
                let sy = ((py as f32 + 0.5 - cy) * inv_z + cy - pan[1]).floor() as i32;
                for px in 0..w {
                    let sx = ((px as f32 + 0.5 - cx) * inv_z + cx - pan[0]).floor() as i32;
                    let dst_idx = (py * w + px) * 4;
                    if sx >= 0 && sy >= 0 && sx < w as i32 && sy < h as i32 {
                        let src_idx = (sy as usize * w + sx as usize) * 4;
                        out[dst_idx..dst_idx + 4].copy_from_slice(&src[src_idx..src_idx + 4]);
                    } else {
                        out[dst_idx] = doc.background.r;
                        out[dst_idx + 1] = doc.background.g;
                        out[dst_idx + 2] = doc.background.b;
                        out[dst_idx + 3] = doc.background.a;
                    }
                }
            }
        }
    }

    out
}

fn blend_grid_into_doc(
    out: &mut [u8],
    doc: &Document,
    grid: &TileGrid,
    opacity: f32,
    mode: BlendMode,
    tint: Option<[u8; 3]>,
    clip_mask: Option<&TileGrid>,
) {
    let w = doc.size.width as usize;
    for (coord, tile) in grid.iter_tiles() {
        let mask_tile = clip_mask.and_then(|m| m.get_tile(*coord));
        if clip_mask.is_some() && mask_tile.is_none() {
            continue;
        }
        let (ox, oy) = coord.pixel_origin_signed();
        if ox + 256 <= 0
            || oy + 256 <= 0
            || ox >= doc.size.width as i32
            || oy >= doc.size.height as i32
        {
            continue;
        }
        let min_lx = (-ox).max(0) as u32;
        let min_ly = (-oy).max(0) as u32;
        let max_lx = (doc.size.width as i32 - ox).min(TILE_SIZE as i32).max(0) as u32;
        let max_ly = (doc.size.height as i32 - oy).min(TILE_SIZE as i32).max(0) as u32;
        for ly in min_ly..max_ly {
            let py = (oy + ly as i32) as usize;
            for lx in min_lx..max_lx {
                let mut src = tile.get_pixel(lx, ly);
                if src.a == 0 {
                    continue;
                }
                let mask_scale = mask_tile
                    .map(|mt| f32::from(mt.get_pixel(lx, ly).a) / 255.0)
                    .unwrap_or(1.0);
                if mask_scale <= 0.0 {
                    continue;
                }
                if let Some([tr, tg, tb]) = tint {
                    src.r = tr;
                    src.g = tg;
                    src.b = tb;
                }
                let px = (ox + lx as i32) as usize;
                let idx = (py * w + px) * 4;
                let dst = ColorRgba8::new(out[idx], out[idx + 1], out[idx + 2], out[idx + 3]);
                let blended = blend_with_mode(dst, src, opacity * mask_scale, mode);
                out[idx] = blended.r;
                out[idx + 1] = blended.g;
                out[idx + 2] = blended.b;
                out[idx + 3] = blended.a;
            }
        }
    }
}

/// Composite a single 256x256 tile across all visible layers (used for dirty-tile GPU uploads).
#[must_use]
pub fn composite_tile_rgba8(doc: &Document, coord: TileCoord) -> Vec<u8> {
    let mut out = vec![0u8; (TILE_SIZE as usize) * (TILE_SIZE as usize) * 4];
    for px in out.as_chunks_mut::<4>().0 {
        px[0] = doc.background.r;
        px[1] = doc.background.g;
        px[2] = doc.background.b;
        px[3] = doc.background.a;
    }

    for layer in &doc.layers {
        if !layer.visible || layer.opacity <= 0.0 {
            continue;
        }
        match &layer.content {
            LayerContent::Raster(grid) => {
                blend_tile_slice(
                    &mut out,
                    Cow::Borrowed(grid),
                    coord,
                    layer.opacity,
                    layer.blend_mode,
                    None,
                );
            }
            LayerContent::Vector(vec) => {
                let grid = rasterize_vector_to_grid(vec, doc.size);
                blend_tile_slice(
                    &mut out,
                    Cow::Owned(grid),
                    coord,
                    layer.opacity,
                    layer.blend_mode,
                    None,
                );
            }
            LayerContent::Scene3D(scene) => {
                let grid = render_scene3d_to_grid(scene, doc.size);
                blend_tile_slice(
                    &mut out,
                    Cow::Owned(grid),
                    coord,
                    layer.opacity,
                    layer.blend_mode,
                    None,
                );
            }
            LayerContent::Animation(track) => {
                let f = doc.timeline.current_frame;
                if !doc.timeline.is_playing {
                    if let Some(pin) = doc.timeline.pinned_ref_frame
                        && pin != f
                        && let Some(ref_grid) = track.get_frame(pin)
                    {
                        blend_tile_slice(
                            &mut out,
                            Cow::Borrowed(ref_grid),
                            coord,
                            layer.opacity * 0.25,
                            BlendMode::Normal,
                            Some([255, 190, 60]),
                        );
                    }
                    if doc.timeline.onion_skin_enabled {
                        if f > 0
                            && doc.timeline.pinned_ref_frame != Some(f - 1)
                            && let Some(prev) = track.get_frame(f - 1)
                        {
                            blend_tile_slice(
                                &mut out,
                                Cow::Borrowed(prev),
                                coord,
                                layer.opacity * 0.25,
                                BlendMode::Normal,
                                Some([70, 140, 255]),
                            );
                        }
                        if f + 1 < doc.timeline.frame_count
                            && doc.timeline.pinned_ref_frame != Some(f + 1)
                            && let Some(next) = track.get_frame(f + 1)
                        {
                            blend_tile_slice(
                                &mut out,
                                Cow::Borrowed(next),
                                coord,
                                layer.opacity * 0.20,
                                BlendMode::Normal,
                                Some([70, 210, 120]),
                            );
                        }
                    }
                }
                if let Some(curr) = track.get_frame(f) {
                    blend_tile_slice(
                        &mut out,
                        Cow::Borrowed(curr),
                        coord,
                        layer.opacity,
                        layer.blend_mode,
                        None,
                    );
                }
            }
        }
    }

    out
}

fn transform_grid(
    src: &TileGrid,
    canvas: forge_core::CanvasSize,
    offset: [f32; 2],
    scale: f32,
    rotation_deg: f32,
) -> TileGrid {
    let mut dst = TileGrid::new();
    let inv_scale = 1.0 / scale.max(0.05);
    let rad = -rotation_deg.to_radians();
    let (sin_r, cos_r) = rad.sin_cos();
    let cx = canvas.width as f32 * 0.5;
    let cy = canvas.height as f32 * 0.5;

    // Fast path: pure integer/float translation without rotation/scale
    if (scale - 1.0).abs() < 0.001 && rotation_deg.abs() < 0.01 {
        let dx = offset[0].round() as i32;
        let dy = offset[1].round() as i32;
        for (coord, tile) in src.iter_tiles() {
            let (ox, oy) = coord.pixel_origin_signed();
            for ly in 0..TILE_SIZE {
                let py = oy + ly as i32 + dy;
                if py < 0 || py >= canvas.height as i32 {
                    continue;
                }
                for lx in 0..TILE_SIZE {
                    let c = tile.get_pixel(lx, ly);
                    if c.a == 0 {
                        continue;
                    }
                    let px = ox + lx as i32 + dx;
                    if px < 0 || px >= canvas.width as i32 {
                        continue;
                    }
                    let dc = TileCoord {
                        x: px.div_euclid(TILE_SIZE as i32),
                        y: py.div_euclid(TILE_SIZE as i32),
                    };
                    let dlx = px.rem_euclid(TILE_SIZE as i32) as u32;
                    let dly = py.rem_euclid(TILE_SIZE as i32) as u32;
                    dst.get_or_alloc_tile_mut(dc).set_pixel(dlx, dly, c);
                }
            }
        }
        return dst;
    }

    for py in 0..canvas.height {
        let y_rel = py as f32 + 0.5 - cy - offset[1];
        for px in 0..canvas.width {
            let x_rel = px as f32 + 0.5 - cx - offset[0];
            let sx = (x_rel * cos_r - y_rel * sin_r) * inv_scale + cx;
            let sy = (x_rel * sin_r + y_rel * cos_r) * inv_scale + cy;
            let isx = sx.floor() as i32;
            let isy = sy.floor() as i32;
            if isx < 0 || isy < 0 || isx >= canvas.width as i32 || isy >= canvas.height as i32 {
                continue;
            }
            let c = src.get_pixel_canvas(isx as u32, isy as u32);
            if c.a != 0 {
                let dc = TileCoord {
                    x: (px as i32).div_euclid(TILE_SIZE as i32),
                    y: (py as i32).div_euclid(TILE_SIZE as i32),
                };
                dst.get_or_alloc_tile_mut(dc)
                    .set_pixel(px % TILE_SIZE, py % TILE_SIZE, c);
            }
        }
    }
    dst
}

fn blend_tile_slice(
    out: &mut [u8],
    grid: Cow<'_, TileGrid>,
    coord: TileCoord,
    opacity: f32,
    mode: BlendMode,
    tint: Option<[u8; 3]>,
) {
    let Some(tile) = grid.get_tile(coord) else {
        return;
    };
    for (i, dst_px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let s_idx = i * 4;
        let mut src = ColorRgba8::new(
            tile.pixels[s_idx],
            tile.pixels[s_idx + 1],
            tile.pixels[s_idx + 2],
            tile.pixels[s_idx + 3],
        );
        if src.a == 0 {
            continue;
        }
        if let Some([tr, tg, tb]) = tint {
            src.r = tr;
            src.g = tg;
            src.b = tb;
        }
        let dst = ColorRgba8::new(dst_px[0], dst_px[1], dst_px[2], dst_px[3]);
        let blended = blend_with_mode(dst, src, opacity, mode);
        dst_px[0] = blended.r;
        dst_px[1] = blended.g;
        dst_px[2] = blended.b;
        dst_px[3] = blended.a;
    }
}
