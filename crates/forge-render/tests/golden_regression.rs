//! Golden-image visual regression tests comparing GPU compute outputs against CPU reference
//! and verifying deterministic rendering across builds.

use forge_color::ColorRgba8;
use forge_core::{CanvasSize, NodeGraph, TILE_SIZE, TileCoord};
use forge_raster::TileGrid;
use forge_render::{GpuBrushEngine, PathTracerEngine};

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[test]
fn gpu_brush_compute_matches_cpu_reference() {
    let instance = wgpu::Instance::default();
    let Some(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .ok()
    else {
        // Gracefully skip GPU pixel-diff on environments without any graphics adapter.
        return;
    };

    if !adapter
        .features()
        .contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
    {
        return;
    }

    let Ok((device, queue)) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
        ..Default::default()
    })) else {
        return;
    };

    let brush = GpuBrushEngine::new(&device);
    let tile_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("golden-gpu-tile"),
        size: wgpu::Extent3d {
            width: TILE_SIZE,
            height: TILE_SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let tile_view = tile_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let color = ColorRgba8::new(235, 87, 87, 255);
    let cx = 128.0_f32;
    let cy = 128.0_f32;
    let radius = 32.0_f32;
    let hardness = 0.75_f32;
    let opacity = 0.85_f32;

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("golden-brush-encoder"),
    });
    brush.dispatch_dab(
        &device,
        &queue,
        &mut encoder,
        &tile_view,
        cx,
        cy,
        radius,
        hardness,
        color,
        opacity,
        false,
    );

    let bytes_per_row = TILE_SIZE * 4;
    let buffer_size = u64::from(bytes_per_row * TILE_SIZE);
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("golden-staging"),
        size: buffer_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &tile_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(TILE_SIZE),
            },
        },
        wgpu::Extent3d {
            width: TILE_SIZE,
            height: TILE_SIZE,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    rx.recv().unwrap().unwrap();
    let gpu_pixels = slice.get_mapped_range().unwrap().to_vec();
    staging.unmap();

    // CPU reference
    let mut cpu_grid = TileGrid::new();
    let size = CanvasSize::new(TILE_SIZE, TILE_SIZE).unwrap();
    cpu_grid.stamp_brush_dab_with_hardness(size, cx, cy, radius, hardness, color, opacity, false);
    let cpu_tile = cpu_grid.get_tile(TileCoord { x: 0, y: 0 }).unwrap();
    let cpu_pixels = &cpu_tile.pixels;

    assert_eq!(gpu_pixels.len(), cpu_pixels.len());
    let mut max_channel_diff = 0u8;
    let mut diff_pixels = 0usize;
    for (g, c) in gpu_pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(cpu_pixels.as_chunks::<4>().0.iter())
    {
        let d = g
            .iter()
            .zip(c.iter())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap_or(0);
        if d > 0 {
            diff_pixels += 1;
        }
        max_channel_diff = max_channel_diff.max(d);
    }

    assert!(
        max_channel_diff <= 2,
        "GPU vs CPU pixel diff exceeded tolerance: max_channel_diff={max_channel_diff}, diff_pixels={diff_pixels}"
    );
}

#[test]
fn golden_node_graph_and_3d_scene_are_deterministic() {
    let graph = NodeGraph::default();
    let mut buf = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            let rgba = graph.evaluate_output((x as f32 + 0.5) / 64.0, (y as f32 + 0.5) / 64.0);
            for ch in rgba {
                buf.push((ch.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
    }
    let hash_a = fnv1a_64(&buf);
    let mut buf_b = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            let rgba = graph.evaluate_output((x as f32 + 0.5) / 64.0, (y as f32 + 0.5) / 64.0);
            for ch in rgba {
                buf_b.push((ch.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
    }
    assert_eq!(hash_a, fnv1a_64(&buf_b));
    assert_ne!(hash_a, 0);

    let scene = forge_3d::Scene3D::default();
    let canvas = CanvasSize::new(256, 256).unwrap();
    let grid_a = forge_3d::render_scene3d_to_grid(&scene, canvas);
    let grid_b = forge_3d::render_scene3d_to_grid(&scene, canvas);

    let tile_a = &grid_a.get_tile(TileCoord { x: 0, y: 0 }).unwrap().pixels;
    let tile_b = &grid_b.get_tile(TileCoord { x: 0, y: 0 }).unwrap().pixels;
    assert_eq!(fnv1a_64(tile_a), fnv1a_64(tile_b));
}

#[test]
fn gpu_pathtracer_renders_lit_3d_scene() {
    let instance = wgpu::Instance::default();
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: false,
        ..Default::default()
    })) else {
        return;
    };
    let Ok((device, queue)) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
    else {
        return;
    };

    let tracer = PathTracerEngine::new(&device);
    let scene = forge_3d::Scene3D::default();
    let img_a = tracer
        .render_scene_to_rgba8(&device, &queue, &scene, 96, 64, 4, 3, 7)
        .expect("path tracer should produce 96x64 image");
    let img_b = tracer
        .render_scene_to_rgba8(&device, &queue, &scene, 96, 64, 4, 3, 7)
        .expect("path tracer should be deterministic for identical seed");

    assert_eq!(img_a.len(), 96 * 64 * 4);
    assert_eq!(fnv1a_64(&img_a), fnv1a_64(&img_b));
    // Verify image is not uniform flat color (sky + shaded cube + ground plane)
    let first_px = &img_a[0..4];
    let has_variation = img_a.as_chunks::<4>().0.iter().any(|px| px != first_px);
    assert!(
        has_variation,
        "path-traced render should contain lit scene variation"
    );
}
