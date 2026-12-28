use criterion::{Criterion, criterion_group, criterion_main};
use forge_color::ColorRgba8;
use forge_core::CanvasSize;
use forge_raster::TileGrid;
use std::hint::black_box;

fn bench_brush_dab(c: &mut Criterion) {
    let canvas = CanvasSize::new(1280, 720).unwrap();
    let mut grid = TileGrid::new();
    let color = ColorRgba8::new(45, 156, 219, 255);

    c.bench_function("stamp_brush_dab_16px", |b| {
        b.iter(|| {
            grid.stamp_brush_dab(
                black_box(canvas),
                black_box(320.0),
                black_box(240.0),
                black_box(8.0),
                black_box(color),
                black_box(0.8),
                false,
            )
        });
    });
}

criterion_group!(benches, bench_brush_dab);
criterion_main!(benches);
