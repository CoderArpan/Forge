//! Native `.forge` ZIP container persistence and PNG export.
//!
//! Container layout:
//! - `manifest.json`
//! - `document.json`
//! - `assets/tiles/<layer_id>/<x>_<y>.rgba`
//! - `thumbnails/preview.png`

pub mod ora;
pub mod psd;
pub mod video;

pub use ora::{export_ora, import_ora};
pub use psd::export_psd;
pub use video::export_mp4;

use forge_compositor::composite_document_rgba8;
use forge_core::{EntityId, ForgeError, ForgeResult, TileCoord};
use forge_document::{DOCUMENT_SCHEMA_VERSION, Document, LayerContent};
use forge_raster::TILE_BYTE_LEN;
use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, ImageBuffer, Rgba};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Archive manifest stored at `manifest.json` inside `.forge` files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeManifest {
    pub format: String,
    pub schema_version: u32,
    pub document_id: EntityId,
    pub document_name: String,
}

/// Save a [`Document`] to a ZIP-based `.forge` archive.
pub fn save_forge_project(doc: &Document, path: &Path) -> ForgeResult<()> {
    let file = File::create(path)?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let manifest = ForgeManifest {
        format: "forge-project".to_owned(),
        schema_version: DOCUMENT_SCHEMA_VERSION,
        document_id: doc.id,
        document_name: doc.name.clone(),
    };
    zip.start_file("manifest.json", options)
        .map_err(|e| ForgeError::Serialization(e.to_string()))?;
    let manifest_json = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| ForgeError::Serialization(e.to_string()))?;
    zip.write_all(&manifest_json)?;

    // Strip raster pixel payloads from document.json so large binary assets stay in assets/
    let mut metadata_doc = doc.clone();
    for layer in &mut metadata_doc.layers {
        match &layer.content {
            LayerContent::Raster(grid) => {
                let layer_id = layer.id;
                for (coord, tile) in grid.iter_tiles() {
                    let entry_path =
                        format!("assets/tiles/{layer_id}/{}_{}.rgba", coord.x, coord.y);
                    zip.start_file(&entry_path, options)
                        .map_err(|e| ForgeError::Serialization(e.to_string()))?;
                    zip.write_all(&tile.pixels)?;
                }
                layer.content = LayerContent::Raster(Default::default());
            }
            LayerContent::Animation(track) => {
                let layer_id = layer.id;
                for (&frame_idx, grid) in track.iter_frames() {
                    for (coord, tile) in grid.iter_tiles() {
                        let entry_path = format!(
                            "assets/anim/{layer_id}/{frame_idx}/{}_{}.rgba",
                            coord.x, coord.y
                        );
                        zip.start_file(&entry_path, options)
                            .map_err(|e| ForgeError::Serialization(e.to_string()))?;
                        zip.write_all(&tile.pixels)?;
                    }
                }
                layer.content = LayerContent::Animation(Default::default());
            }
            LayerContent::Vector(_) | LayerContent::Scene3D(_) => {}
        }
    }

    zip.start_file("document.json", options)
        .map_err(|e| ForgeError::Serialization(e.to_string()))?;
    let doc_json = serde_json::to_vec_pretty(&metadata_doc)
        .map_err(|e| ForgeError::Serialization(e.to_string()))?;
    zip.write_all(&doc_json)?;

    // Write preview thumbnail
    let composited = composite_document_rgba8(doc);
    let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
        ImageBuffer::from_raw(doc.size.width, doc.size.height, composited).ok_or_else(|| {
            ForgeError::Serialization("failed to construct preview image buffer".to_owned())
        })?;
    let thumb = image::imageops::thumbnail(&img, 256, 256);
    let mut png_bytes = Vec::new();
    thumb
        .write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .map_err(|e| ForgeError::Serialization(e.to_string()))?;
    zip.start_file("thumbnails/preview.png", options)
        .map_err(|e| ForgeError::Serialization(e.to_string()))?;
    zip.write_all(&png_bytes)?;

    zip.finish()
        .map_err(|e| ForgeError::Serialization(e.to_string()))?;
    Ok(())
}

/// Load a [`Document`] from a `.forge` ZIP archive.
pub fn load_forge_project(path: &Path) -> ForgeResult<Document> {
    let file = File::open(path)?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| ForgeError::Serialization(e.to_string()))?;

    let manifest: ForgeManifest = {
        let mut entry = archive
            .by_name("manifest.json")
            .map_err(|e| ForgeError::Serialization(e.to_string()))?;
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf)?;
        serde_json::from_slice(&buf).map_err(|e| ForgeError::Serialization(e.to_string()))?
    };

    if manifest.schema_version > DOCUMENT_SCHEMA_VERSION {
        return Err(ForgeError::UnsupportedSchema {
            found: manifest.schema_version,
            supported: DOCUMENT_SCHEMA_VERSION,
        });
    }

    let mut doc: Document = {
        let mut entry = archive
            .by_name("document.json")
            .map_err(|e| ForgeError::Serialization(e.to_string()))?;
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf)?;
        serde_json::from_slice(&buf).map_err(|e| ForgeError::Serialization(e.to_string()))?
    };

    // Load binary tiles from assets/tiles/<layer_id>/<x>_<y>.rgba
    let file_names: Vec<String> = (0..archive.len())
        .filter_map(|i| archive.by_index(i).ok().map(|f| f.name().to_owned()))
        .collect();

    for name in file_names {
        if let Some(rest) = name.strip_prefix("assets/anim/") {
            let parts: Vec<&str> = rest.split('/').collect();
            if parts.len() == 3
                && let Ok(frame_idx) = parts[1].parse::<u32>()
                && let Some(coord_stem) = parts[2].strip_suffix(".rgba")
                && let Some((xs, ys)) = coord_stem.split_once('_')
                && let (Ok(tx), Ok(ty)) = (xs.parse::<i32>(), ys.parse::<i32>())
                && let Some(layer) = doc.layers.iter_mut().find(|l| l.id.to_string() == parts[0])
                && let Some(track) = layer.as_animation_mut()
            {
                let mut entry = archive
                    .by_name(&name)
                    .map_err(|e| ForgeError::Serialization(e.to_string()))?;
                let mut pixels = Vec::with_capacity(TILE_BYTE_LEN);
                entry.read_to_end(&mut pixels)?;
                if pixels.len() == TILE_BYTE_LEN {
                    let tile = track
                        .get_or_alloc_frame_mut(frame_idx)
                        .get_or_alloc_tile_mut(TileCoord { x: tx, y: ty });
                    tile.pixels = pixels;
                }
            }
            continue;
        }
        let Some(rest) = name.strip_prefix("assets/tiles/") else {
            continue;
        };
        let Some((layer_str, coord_str)) = rest.split_once('/') else {
            continue;
        };
        let Some(coord_stem) = coord_str.strip_suffix(".rgba") else {
            continue;
        };
        let Some((xs, ys)) = coord_stem.split_once('_') else {
            continue;
        };
        let Ok(tx) = xs.parse::<i32>() else {
            continue;
        };
        let Ok(ty) = ys.parse::<i32>() else {
            continue;
        };

        if let Some(layer) = doc
            .layers
            .iter_mut()
            .find(|l| l.id.to_string() == layer_str)
            && let Some(grid) = layer.as_raster_mut()
        {
            let mut entry = archive
                .by_name(&name)
                .map_err(|e| ForgeError::Serialization(e.to_string()))?;
            let mut pixels = Vec::with_capacity(TILE_BYTE_LEN);
            entry.read_to_end(&mut pixels)?;
            if pixels.len() == TILE_BYTE_LEN {
                let tile = grid.get_or_alloc_tile_mut(TileCoord { x: tx, y: ty });
                tile.pixels = pixels;
            }
        }
    }

    doc.modified = false;
    Ok(doc)
}

/// Export the flattened [`Document`] as a PNG image.
pub fn export_png(doc: &Document, path: &Path) -> ForgeResult<()> {
    let rgba = composite_document_rgba8(doc);
    let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
        ImageBuffer::from_raw(doc.size.width, doc.size.height, rgba).ok_or_else(|| {
            ForgeError::Serialization("failed to construct export image buffer".to_owned())
        })?;
    img.save(path)
        .map_err(|e| ForgeError::Serialization(e.to_string()))?;
    Ok(())
}

/// Export every animation frame (`0..frame_count`) as a numbered PNG sequence in `dir`.
pub fn export_png_sequence(doc: &Document, dir: &Path) -> ForgeResult<u32> {
    std::fs::create_dir_all(dir)?;
    let mut frame_doc = doc.clone();
    frame_doc.timeline.is_playing = true;
    frame_doc.timeline.onion_skin_enabled = false;
    let count = frame_doc.timeline.frame_count.max(1);
    for f in 0..count {
        frame_doc.timeline.current_frame = f;
        let out_path = dir.join(format!("frame_{:04}.png", f + 1));
        export_png(&frame_doc, &out_path)?;
    }
    Ok(count)
}

/// Export all animation frames (`0..frame_count`) as a looping animated GIF.
pub fn export_gif(doc: &Document, path: &Path) -> ForgeResult<()> {
    let file = File::create(path)?;
    let mut encoder = GifEncoder::new(file);
    encoder
        .set_repeat(Repeat::Infinite)
        .map_err(|e| ForgeError::Serialization(e.to_string()))?;

    let mut frame_doc = doc.clone();
    frame_doc.timeline.is_playing = true;
    frame_doc.timeline.onion_skin_enabled = false;
    let count = frame_doc.timeline.frame_count.max(1);
    let delay_ms = (1000.0 / frame_doc.timeline.fps.clamp(1.0, 60.0)).round() as u32;
    let delay = Delay::from_numer_denom_ms(delay_ms.max(16), 1);

    for f in 0..count {
        frame_doc.timeline.current_frame = f;
        let rgba = composite_document_rgba8(&frame_doc);
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_raw(frame_doc.size.width, frame_doc.size.height, rgba).ok_or_else(
                || ForgeError::Serialization("failed to construct GIF frame buffer".to_owned()),
            )?;
        encoder
            .encode_frame(Frame::from_parts(img, 0, 0, delay))
            .map_err(|e| ForgeError::Serialization(e.to_string()))?;
    }
    Ok(())
}

/// Default crash-recovery autosave path in the system temp directory.
#[must_use]
pub fn default_autosave_path() -> std::path::PathBuf {
    std::env::temp_dir().join("forge_recovery.forge.autosave")
}

/// Atomically write a crash-recovery autosave archive.
pub fn write_autosave(doc: &Document, autosave_path: &Path) -> ForgeResult<()> {
    let tmp = autosave_path.with_extension("autosave.tmp");
    save_forge_project(doc, &tmp)?;
    if autosave_path.exists() {
        let _ = std::fs::remove_file(autosave_path);
    }
    std::fs::rename(&tmp, autosave_path)?;
    Ok(())
}

/// Remove the crash-recovery autosave file if it exists.
pub fn clear_autosave(autosave_path: &Path) {
    if autosave_path.exists() {
        let _ = std::fs::remove_file(autosave_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forge_color::ColorRgba8;

    #[test]
    fn save_and_load_roundtrip() {
        let mut doc = Document::new("Roundtrip", 512, 512).unwrap();
        let size = doc.size;
        let layer = doc.active_layer_mut().unwrap();
        layer.as_raster_mut().unwrap().stamp_brush_dab(
            size,
            128.0,
            128.0,
            12.0,
            ColorRgba8::new(20, 120, 220, 255),
            1.0,
            false,
        );

        let tmp = std::env::temp_dir().join("forge_roundtrip_test.forge");
        save_forge_project(&doc, &tmp).unwrap();
        let loaded = load_forge_project(&tmp).unwrap();
        assert_eq!(loaded.name, "Roundtrip");
        assert_eq!(loaded.size, doc.size);
        assert_eq!(
            loaded.layers[0].as_raster().unwrap().allocated_tile_count(),
            1
        );
        let _ = std::fs::remove_file(&tmp);
    }
}
