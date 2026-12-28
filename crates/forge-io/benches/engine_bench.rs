use criterion::{Criterion, criterion_group, criterion_main};
use forge_color::ColorRgba8;
use forge_compositor::composite_tile_rgba8;
use forge_core::TileCoord;
use forge_document::Document;
use forge_history::{HistoryStack, StrokeDeltaCommand, TileDelta};
use forge_input::PointerSample;
use forge_io::{load_forge_project, save_forge_project};
use forge_tools::{BrushSettings, StrokeState};
use glam::Vec2;
use std::hint::black_box;

fn bench_compositing_and_large_canvas(c: &mut Criterion) {
    let mut doc = Document::new("Bench8K", 8192, 8192).unwrap();
    let mut stroke = StrokeState::default();
    let settings = BrushSettings::default();
    let size = doc.size;
    {
        let grid = doc.active_layer_mut().unwrap().as_raster_mut().unwrap();
        for i in 0..10 {
            stroke.apply_sample(
                grid,
                size,
                PointerSample::from_mouse(Vec2::new(100.0 + i as f32 * 12.0, 100.0)),
                settings,
                false,
            );
        }
    }

    c.bench_function("composite_tile_256x256", |b| {
        b.iter(|| composite_tile_rgba8(black_box(&doc), black_box(TileCoord { x: 0, y: 0 })));
    });

    c.bench_function("large_canvas_8k_sparse_dab", |b| {
        let mut grid = doc.active_layer().unwrap().as_raster().unwrap().clone();
        b.iter(|| {
            grid.stamp_brush_dab(
                black_box(size),
                black_box(4096.0),
                black_box(4096.0),
                black_box(8.0),
                black_box(ColorRgba8::new(255, 0, 0, 255)),
                black_box(1.0),
                false,
            )
        });
    });
}

fn bench_save_load_and_undo(c: &mut Criterion) {
    let mut doc = Document::new("BenchIO", 1280, 720).unwrap();
    let size = doc.size;
    doc.active_layer_mut()
        .unwrap()
        .as_raster_mut()
        .unwrap()
        .stamp_brush_dab(
            size,
            128.0,
            128.0,
            16.0,
            ColorRgba8::new(39, 174, 96, 255),
            1.0,
            false,
        );

    let tmp = std::env::temp_dir().join("forge_bench_io.forge");
    c.bench_function("save_forge_project", |b| {
        b.iter(|| save_forge_project(black_box(&doc), black_box(&tmp)).unwrap());
    });
    c.bench_function("load_forge_project", |b| {
        b.iter(|| load_forge_project(black_box(&tmp)).unwrap());
    });
    let _ = std::fs::remove_file(&tmp);

    let layer_id = doc.active_layer_id.unwrap();
    let coord = TileCoord { x: 0, y: 0 };
    let after = doc
        .active_layer()
        .unwrap()
        .as_raster()
        .unwrap()
        .get_tile(coord)
        .cloned();
    let mut history = HistoryStack::new(50);
    history.push(StrokeDeltaCommand {
        layer_id,
        tiles: vec![TileDelta {
            coord,
            before: None,
            after,
        }],
    });

    c.bench_function("undo_redo_tile_delta", |b| {
        b.iter(|| {
            history.undo(black_box(&mut doc));
            history.redo(black_box(&mut doc));
        });
    });
}

fn bench_startup_stroke_and_nodes(c: &mut Criterion) {
    c.bench_function("document_startup_4k", |b| {
        b.iter(|| Document::new(black_box("Startup4K"), black_box(3840), black_box(2160)).unwrap());
    });

    c.bench_function("brush_stroke_latency_10_samples", |b| {
        let mut doc = Document::new("StrokeBench", 1280, 720).unwrap();
        let size = doc.size;
        let settings = BrushSettings::default();
        b.iter(|| {
            let mut stroke = StrokeState::default();
            let grid = doc.active_layer_mut().unwrap().as_raster_mut().unwrap();
            for i in 0..10 {
                stroke.apply_sample(
                    grid,
                    size,
                    PointerSample::from_mouse(Vec2::new(64.0 + i as f32 * 8.0, 128.0)),
                    settings,
                    false,
                );
            }
        });
    });

    c.bench_function("node_graph_eval_256x256", |b| {
        let graph = forge_core::NodeGraph::default();
        b.iter(|| {
            let mut acc = 0.0_f32;
            for y in 0..256 {
                for x in 0..256 {
                    let px = graph.evaluate_output(x as f32 / 256.0, y as f32 / 256.0);
                    acc += px[0];
                }
            }
            black_box(acc)
        });
    });
}

criterion_group!(
    benches,
    bench_compositing_and_large_canvas,
    bench_save_load_and_undo,
    bench_startup_stroke_and_nodes
);
criterion_main!(benches);
