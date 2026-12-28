//! OpenRaster (`.ora`) layered 2D import/export compatible with Krita, GIMP, and MyPaint.

use forge_compositor::composite_document_rgba8;
use forge_core::{ForgeError, ForgeResult, TILE_SIZE, TileCoord};
use forge_document::{Document, LayerContent};
use forge_raster::TileGrid;
use forge_vector::rasterize_vector_to_grid;
use image::{ImageBuffer, Rgba};
use std::fmt::Write as _;
use std::fs::File;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Export a [`Document`] as an OpenRaster (`.ora`) layered archive.
pub fn export_ora(doc: &Document, path: &Path) -> ForgeResult<()> {
    let file = File::create(path)?;
    let mut zip = ZipWriter::new(file);

    // Per OpenRaster spec, `mimetype` must be stored uncompressed first
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("mimetype", stored)
        .map_err(|e| ForgeError::Serialization(e.to_string()))?;
    zip.write_all(b"image/openraster")?;

    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut stack_xml = format!(
        "<?xml version='1.0' encoding='UTF-8'?>\n<image w=\"{}\" h=\"{}\">\n  <stack>\n",
        doc.size.width, doc.size.height
    );

    let w = doc.size.width;
    let h = doc.size.height;

    for (idx, layer) in doc.layers.iter().rev().enumerate() {
        let png_path = format!("data/layer_{idx}.png");
        let vis = if layer.visible { "visible" } else { "hidden" };
        let _ = writeln!(
            stack_xml,
            "    <layer name=\"{}\" src=\"{}\" opacity=\"{:.3}\" visibility=\"{}\"/>",
            escape_xml(&layer.name),
            png_path,
            layer.opacity,
            vis
        );

        let mut layer_rgba = vec![0u8; (w as usize) * (h as usize) * 4];
        match &layer.content {
            LayerContent::Raster(grid) => copy_grid_to_rgba(grid, &mut layer_rgba, w, h),
            LayerContent::Vector(vec) => {
                let grid = rasterize_vector_to_grid(vec, doc.size);
                copy_grid_to_rgba(&grid, &mut layer_rgba, w, h);
            }
            LayerContent::Animation(track) => {
                if let Some(grid) = track.get_frame(doc.timeline.current_frame) {
                    copy_grid_to_rgba(grid, &mut layer_rgba, w, h);
                }
            }
            LayerContent::Scene3D(scene) => {
                let grid = forge_3d::render_scene3d_to_grid(scene, doc.size);
                copy_grid_to_rgba(&grid, &mut layer_rgba, w, h);
            }
        }

        let img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_raw(w, h, layer_rgba)
            .ok_or_else(|| ForgeError::Serialization("failed to build layer PNG".to_owned()))?;
        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .map_err(|e| ForgeError::Serialization(e.to_string()))?;

        zip.start_file(&png_path, deflated)
            .map_err(|e| ForgeError::Serialization(e.to_string()))?;
        zip.write_all(&png_bytes)?;
    }

    stack_xml.push_str("  </stack>\n</image>\n");
    zip.start_file("stack.xml", deflated)
        .map_err(|e| ForgeError::Serialization(e.to_string()))?;
    zip.write_all(stack_xml.as_bytes())?;

    // Write mergedimage.png preview
    let merged = composite_document_rgba8(doc);
    let merged_img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_raw(w, h, merged)
        .ok_or_else(|| ForgeError::Serialization("failed to build mergedimage.png".to_owned()))?;
    let mut merged_bytes = Vec::new();
    merged_img
        .write_to(&mut Cursor::new(&mut merged_bytes), image::ImageFormat::Png)
        .map_err(|e| ForgeError::Serialization(e.to_string()))?;
    zip.start_file("mergedimage.png", deflated)
        .map_err(|e| ForgeError::Serialization(e.to_string()))?;
    zip.write_all(&merged_bytes)?;

    zip.finish()
        .map_err(|e| ForgeError::Serialization(e.to_string()))?;
    Ok(())
}

/// Import an OpenRaster (`.ora`) layered archive into a FORGE [`Document`].
pub fn import_ora(path: &Path) -> ForgeResult<Document> {
    let file = File::open(path)?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| ForgeError::Serialization(e.to_string()))?;

    let stack_xml = {
        let mut entry = archive
            .by_name("stack.xml")
            .map_err(|e| ForgeError::Serialization(e.to_string()))?;
        let mut s = String::new();
        entry.read_to_string(&mut s)?;
        s
    };

    let w = extract_xml_attr(&stack_xml, "w")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(1280);
    let h = extract_xml_attr(&stack_xml, "h")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(720);

    let title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported ORA");
    let mut doc = Document::new(title, w, h)?;
    doc.layers.clear();

    let mut layer_entries = Vec::new();
    let mut rest = stack_xml.as_str();
    while let Some(idx) = rest.find("<layer ") {
        rest = &rest[idx + 7..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let attrs = &rest[..end];
        rest = &rest[end + 1..];
        let Some(src) = extract_xml_attr(attrs, "src") else {
            continue;
        };
        let name = extract_xml_attr(attrs, "name")
            .unwrap_or("Layer")
            .to_owned();
        let opacity = extract_xml_attr(attrs, "opacity")
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(1.0);
        let visible = extract_xml_attr(attrs, "visibility").is_none_or(|v| v != "hidden");
        layer_entries.push((name, src.to_owned(), opacity, visible));
    }

    // OpenRaster stack.xml lists top layer first; FORGE stores bottom layer first
    for (name, src, opacity, visible) in layer_entries.into_iter().rev() {
        let id = doc.add_raster_layer(name);
        let _ = doc.set_layer_opacity(id, opacity);
        let _ = doc.set_layer_visibility(id, visible);
        if let Ok(mut entry) = archive.by_name(&src) {
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            if let Ok(img) = image::load_from_memory(&buf) {
                let rgba = img.to_rgba8();
                if let Some(layer) = doc.layers.iter_mut().find(|l| l.id == id)
                    && let Some(grid) = layer.as_raster_mut()
                {
                    let cw = rgba.width().min(w);
                    let ch = rgba.height().min(h);
                    for py in 0..ch {
                        for px in 0..cw {
                            let p = rgba.get_pixel(px, py);
                            if p[3] == 0 {
                                continue;
                            }
                            let coord = TileCoord::from_pixel(px, py);
                            let (ox, oy) = coord.pixel_origin();
                            grid.get_or_alloc_tile_mut(coord).set_pixel(
                                px - ox,
                                py - oy,
                                forge_color::ColorRgba8::new(p[0], p[1], p[2], p[3]),
                            );
                        }
                    }
                }
            }
        }
    }

    if doc.layers.is_empty() {
        doc.add_raster_layer("Layer 1");
    }
    doc.modified = false;
    Ok(doc)
}

fn copy_grid_to_rgba(grid: &TileGrid, out: &mut [u8], w: u32, h: u32) {
    for (coord, tile) in grid.iter_tiles() {
        let (ox, oy) = coord.pixel_origin_signed();
        if ox + 256 <= 0 || oy + 256 <= 0 || ox >= w as i32 || oy >= h as i32 {
            continue;
        }
        let min_lx = (-ox).max(0) as u32;
        let min_ly = (-oy).max(0) as u32;
        let max_lx = (w as i32 - ox).min(TILE_SIZE as i32).max(0) as u32;
        let max_ly = (h as i32 - oy).min(TILE_SIZE as i32).max(0) as u32;
        for ly in min_ly..max_ly {
            let py = (oy + ly as i32) as usize;
            for lx in min_lx..max_lx {
                let c = tile.get_pixel(lx, ly);
                if c.a == 0 {
                    continue;
                }
                let px = (ox + lx as i32) as usize;
                let idx = (py * (w as usize) + px) * 4;
                out[idx] = c.r;
                out[idx + 1] = c.g;
                out[idx + 2] = c.b;
                out[idx + 3] = c.a;
            }
        }
    }
}

fn extract_xml_attr<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=\"");
    let start = xml.find(&needle)? + needle.len();
    let end = xml[start..].find('"')?;
    Some(&xml[start..start + end])
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use forge_color::ColorRgba8;

    #[test]
    fn ora_export_and_import_roundtrip() {
        let mut doc = Document::new("OraTest", 256, 256).unwrap();
        let size = doc.size;
        doc.active_layer_mut()
            .unwrap()
            .as_raster_mut()
            .unwrap()
            .stamp_brush_dab(size, 64.0, 64.0, 8.0, ColorRgba8::BLACK, 1.0, false);

        let path = std::env::temp_dir().join("forge_ora_test.ora");
        export_ora(&doc, &path).unwrap();
        let loaded = import_ora(&path).unwrap();
        assert_eq!(loaded.layers.len(), 1);
        assert_eq!(
            loaded.layers[0].as_raster().unwrap().allocated_tile_count(),
            1
        );
        let _ = std::fs::remove_file(&path);
    }
}
