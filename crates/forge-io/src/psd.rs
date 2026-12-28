//! Pure-Rust Adobe Photoshop (`.psd`) exporter for FORGE documents.
//!
//! Writes a standard big-endian PSD v1 file (`8BPS`) with 4 channels (R, G, B, A),
//! 8 bits per channel, and uncompressed planar composite image data.

use forge_compositor::composite_document_rgba8;
use forge_core::{ForgeError, ForgeResult};
use forge_document::Document;
use std::fs::File;
use std::io::Write;
use std::path::Path;

/// Export a [`Document`] as an 8-bit RGBA Adobe Photoshop `.psd` file.
pub fn export_psd(doc: &Document, path: &Path) -> ForgeResult<()> {
    let w = doc.size.width;
    let h = doc.size.height;
    if w == 0 || h == 0 || w > 30_000 || h > 30_000 {
        return Err(ForgeError::InvalidDimensions {
            width: w,
            height: h,
            reason: "PSD supports dimensions up to 30000x30000",
        });
    }

    let rgba = composite_document_rgba8(doc);
    let pixel_count = (w as usize) * (h as usize);
    if rgba.len() < pixel_count * 4 {
        return Err(ForgeError::Io(std::io::Error::other(
            "composited buffer smaller than canvas dimensions",
        )));
    }

    let mut file = File::create(path)?;

    // 1. File Header (26 bytes)
    file.write_all(b"8BPS")?; // Signature
    file.write_all(&1u16.to_be_bytes())?; // Version = 1 (PSD)
    file.write_all(&[0u8; 6])?; // Reserved (6 zero bytes)
    file.write_all(&4u16.to_be_bytes())?; // Channels = 4 (R, G, B, A)
    file.write_all(&h.to_be_bytes())?; // Height
    file.write_all(&w.to_be_bytes())?; // Width
    file.write_all(&8u16.to_be_bytes())?; // Depth = 8 bits/channel
    file.write_all(&3u16.to_be_bytes())?; // Color Mode = 3 (RGB)

    // 2. Color Mode Data Section (empty for RGB)
    file.write_all(&0u32.to_be_bytes())?;

    // 3. Image Resources Section (empty)
    file.write_all(&0u32.to_be_bytes())?;

    // 4. Layer and Mask Information Section (empty)
    file.write_all(&0u32.to_be_bytes())?;

    // 5. Image Data Section: Compression = 0 (Raw), followed by planar R, G, B, A
    file.write_all(&0u16.to_be_bytes())?;

    let mut plane = Vec::with_capacity(pixel_count);
    for ch in 0..4usize {
        plane.clear();
        for px in rgba.as_chunks::<4>().0.iter().take(pixel_count) {
            plane.push(px[ch]);
        }
        file.write_all(&plane)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use forge_color::ColorRgba8;

    #[test]
    fn psd_export_writes_valid_8bps_header_and_planar_data() {
        let mut doc = Document::new("PsdTest", 16, 12).unwrap();
        let size = doc.size;
        doc.active_layer_mut()
            .unwrap()
            .as_raster_mut()
            .unwrap()
            .stamp_brush_dab(
                size,
                8.0,
                6.0,
                4.0,
                ColorRgba8::new(255, 0, 0, 255),
                1.0,
                false,
            );

        let path = std::env::temp_dir().join(format!("forge_test_{}.psd", std::process::id()));
        export_psd(&doc, &path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);

        assert_eq!(&bytes[0..4], b"8BPS");
        // Header (26) + 3 section lengths (12) + compression (2) + 4 planes * 16 * 12 = 40 + 768 = 808
        assert_eq!(bytes.len(), 40 + 16 * 12 * 4);
    }
}
