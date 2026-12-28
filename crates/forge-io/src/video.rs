//! MP4 video export for FORGE animation timelines.
//!
//! Renders each frame as PNG into a temporary directory and invokes `ffmpeg` when available
//! on PATH to encode an H.264 `.mp4` (yuv420p) file.

use crate::export_png_sequence;
use forge_core::{ForgeError, ForgeResult};
use forge_document::Document;
use std::path::Path;
use std::process::Command;

/// Export the document's animation timeline as an `.mp4` video using `ffmpeg`.
///
/// If `ffmpeg` is not installed on the host system, returns a clear `ForgeError::Io`
/// explaining how to install `ffmpeg` while leaving no broken partial `.mp4` file behind.
pub fn export_mp4(doc: &Document, output_path: &Path) -> ForgeResult<()> {
    let temp_dir = std::env::temp_dir().join(format!("forge_mp4_frames_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir)?;

    let frame_count = export_png_sequence(doc, &temp_dir)?;
    if frame_count == 0 {
        let _ = std::fs::remove_dir_all(&temp_dir);
        return Err(ForgeError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "timeline has 0 frames to export",
        )));
    }

    let fps = doc.timeline.fps.max(1.0);
    let input_pattern = temp_dir.join("frame_%04d.png");

    let status = Command::new("ffmpeg")
        .arg("-y")
        .arg("-framerate")
        .arg(format!("{fps:.2}"))
        .arg("-i")
        .arg(&input_pattern)
        .arg("-c:v")
        .arg("libx264")
        .arg("-pix_fmt")
        .arg("yuv420p")
        .arg(output_path)
        .status();

    let _ = std::fs::remove_dir_all(&temp_dir);

    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(ForgeError::Io(std::io::Error::other(format!(
            "ffmpeg exited with status {s}"
        )))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(ForgeError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "ffmpeg not found on PATH; install ffmpeg to export .mp4 (or use PNG Sequence / GIF export)",
            )))
        }
        Err(e) => Err(ForgeError::Io(e)),
    }
}
