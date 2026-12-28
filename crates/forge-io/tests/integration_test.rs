//! End-to-end integration tests for FORGE document lifecycle, layers, animation, and I/O.

use forge_color::{BlendMode, ColorRgba8};
use forge_compositor::composite_document_rgba8;
use forge_document::Document;
use forge_io::{
    export_gif, export_png, export_png_sequence, load_forge_project, save_forge_project,
};
use forge_vector::{PathSegment, VectorPath};
use glam::Vec2;

#[test]
fn full_document_raster_vector_animation_roundtrip() {
    let mut doc = Document::new("IntegrationDoc", 512, 512).unwrap();
    let size = doc.size;

    // 1. Paint on base raster layer
    let base_id = doc.layers[0].id;
    doc.active_layer_mut()
        .unwrap()
        .as_raster_mut()
        .unwrap()
        .stamp_brush_dab(
            size,
            100.0,
            100.0,
            20.0,
            ColorRgba8::new(235, 87, 87, 255),
            1.0,
            false,
        );
    doc.set_layer_blend_mode(base_id, BlendMode::Multiply)
        .unwrap();

    // 2. Add clipped raster layer above base
    let clip_id = doc.add_raster_layer("ClippedHighlight");
    doc.set_layer_clipped(clip_id, true).unwrap();
    doc.active_layer_mut()
        .unwrap()
        .as_raster_mut()
        .unwrap()
        .stamp_brush_dab(
            size,
            300.0,
            300.0,
            20.0,
            ColorRgba8::new(45, 156, 219, 255),
            1.0,
            false,
        );

    // 3. Add vector layer
    doc.add_vector_layer("Shapes");
    let mut path = VectorPath::new(Some(ColorRgba8::BLACK), 4.0, None);
    path.segments = vec![
        PathSegment::MoveTo(Vec2::new(20.0, 20.0)),
        PathSegment::LineTo(Vec2::new(120.0, 80.0)),
    ];
    doc.active_layer_mut()
        .unwrap()
        .as_vector_mut()
        .unwrap()
        .paths
        .push(path);

    // 4. Add animation layer with 2 frames
    doc.timeline.frame_count = 2;
    doc.add_animation_layer("AnimBall");
    doc.active_layer_mut()
        .unwrap()
        .as_animation_mut()
        .unwrap()
        .get_or_alloc_frame_mut(1)
        .stamp_brush_dab(
            size,
            200.0,
            200.0,
            12.0,
            ColorRgba8::new(39, 174, 96, 255),
            1.0,
            false,
        );

    // 5. Verify clipped pixel at (300, 300) is NOT drawn because base layer is transparent there
    let flat = composite_document_rgba8(&doc);
    let idx = (300 * 512 + 300) * 4;
    assert_eq!([flat[idx], flat[idx + 1], flat[idx + 2]], [255, 255, 255]);

    // 6. Save .forge, reload, and verify all 4 layers + animation frame 1 survived
    let base_dir =
        std::env::temp_dir().join(format!("forge_integration_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base_dir);
    std::fs::create_dir_all(&base_dir).unwrap();

    let forge_path = base_dir.join("project.forge");
    save_forge_project(&doc, &forge_path).unwrap();
    let loaded = load_forge_project(&forge_path).unwrap();
    assert_eq!(loaded.layers.len(), 4);
    assert!(loaded.layers[1].clipped_to_below);
    assert_eq!(loaded.layers[2].as_vector().unwrap().paths.len(), 1);
    assert!(loaded.layers[3].as_animation().unwrap().has_content_at(1));

    // 7. Export PNG, PNG sequence, and GIF
    export_png(&loaded, &base_dir.join("out.png")).unwrap();
    let seq_count = export_png_sequence(&loaded, &base_dir.join("seq")).unwrap();
    assert_eq!(seq_count, 2);
    export_gif(&loaded, &base_dir.join("out.gif")).unwrap();

    let _ = std::fs::remove_dir_all(&base_dir);
}

#[test]
fn sparse_8k_multi_layer_memory_budget_stays_low() {
    let mut doc = Document::new("Sparse8K", 8192, 8192).unwrap();
    for i in 1..10 {
        doc.add_raster_layer(format!("Layer{i}"));
    }
    let size = doc.size;
    doc.active_layer_mut()
        .unwrap()
        .as_raster_mut()
        .unwrap()
        .stamp_brush_dab(
            size,
            4096.0,
            4096.0,
            24.0,
            ColorRgba8::new(45, 156, 219, 255),
            1.0,
            false,
        );

    let total_tile_bytes: usize = doc
        .layers
        .iter()
        .filter_map(|l| l.as_raster())
        .map(|g| g.resident_bytes())
        .sum();

    // Uncompressed 10 * 8K * 8K * 4B would be ~2.68 GB; lazy 256x256 tiles keep a 4-tile boundary dab <= 1 MiB.
    assert!(
        total_tile_bytes <= 1_048_576,
        "Expected sparse 8K 10-layer tile RAM <= 1 MiB, got {total_tile_bytes} bytes"
    );
}
