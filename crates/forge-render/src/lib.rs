//! `wgpu` canvas renderer with bounded 256x256 tile texture cache and CPU fallback.
//!
//! Never owns document state; renders read-only document snapshots and dirty tile updates.

pub mod gpu_brush;
pub mod mesh3d;
pub mod pathtracer;

pub use gpu_brush::GpuBrushEngine;
pub use mesh3d::Mesh3DRenderer;
pub use pathtracer::{PathTracerEngine, PathTri};

use bytemuck::{Pod, Zeroable};
use forge_compositor::composite_tile_rgba8;
use forge_core::{CanvasSize, MemoryBudget, TILE_SIZE, TileCoord, ViewportTransform};
use forge_document::Document;
use glam::Vec2;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet, VecDeque};
use tracing::{info, warn};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct TileUniforms {
    rect_ndc: [f32; 4],
    tint: [f32; 4],
}

struct CachedGpuTile {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

/// Bounded LRU cache of 256x256 GPU tile textures.
pub struct GpuTileCache {
    max_tiles: usize,
    entries: HashMap<TileCoord, CachedGpuTile>,
    lru: VecDeque<TileCoord>,
}

impl GpuTileCache {
    #[must_use]
    pub fn new(budget: MemoryBudget) -> Self {
        Self {
            max_tiles: budget.max_gpu_tiles().max(16),
            entries: HashMap::new(),
            lru: VecDeque::new(),
        }
    }

    /// Number of tiles currently resident in VRAM.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Evict oldest tiles if over budget.
    fn evict_if_needed(&mut self) {
        while self.entries.len() > self.max_tiles {
            if let Some(oldest) = self.lru.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
    }

    fn touch(&mut self, coord: TileCoord) {
        self.lru.retain(|&c| c != coord);
        self.lru.push_back(coord);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.lru.clear();
    }

    pub fn retain(&mut self, keep: &HashSet<TileCoord>) {
        self.entries.retain(|c, _| keep.contains(c));
        self.lru.retain(|c| keep.contains(c));
    }
}

/// Dedicated `wgpu` canvas renderer.
pub struct CanvasRenderer {
    pipeline: wgpu::RenderPipeline,
    uniform_bind_group_layout: wgpu::BindGroupLayout,
    tile_bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    bg_texture_bind_group: wgpu::BindGroup,
    _bg_texture: wgpu::Texture,
    tile_cache: GpuTileCache,
    uniform_pool: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
}

impl CanvasRenderer {
    /// Initialize the WGSL pipeline and bounded GPU tile cache.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        budget: MemoryBudget,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forge-canvas-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("canvas.wgsl").into()),
        });

        let uniform_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("forge-tile-uniform-layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let tile_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("forge-tile-tex-layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("forge-canvas-pipeline-layout"),
            bind_group_layouts: &[
                Some(&uniform_bind_group_layout),
                Some(&tile_bind_group_layout),
            ],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("forge-canvas-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("forge-tile-sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        // 1x1 white fallback texture for empty/unallocated canvas tiles
        let bg_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("forge-canvas-bg-1x1"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &bg_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let bg_view = bg_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bg_texture_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("forge-canvas-bg-bind-group"),
            layout: &tile_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&bg_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        info!(
            "Initialized CanvasRenderer (max_gpu_tiles={})",
            budget.max_gpu_tiles()
        );

        Self {
            pipeline,
            uniform_bind_group_layout,
            tile_bind_group_layout,
            sampler,
            bg_texture_bind_group,
            _bg_texture: bg_texture,
            tile_cache: GpuTileCache::new(budget),
            uniform_pool: Vec::new(),
        }
    }

    /// Clear all cached GPU tiles (e.g., when loading a new document).
    pub fn invalidate_all(&mut self) {
        self.tile_cache.clear();
    }

    /// Keep only cached GPU tiles present in `keep`, avoiding texture recreation across frames.
    pub fn retain_tiles(&mut self, keep: &HashSet<TileCoord>) {
        self.tile_cache.retain(keep);
    }

    /// Upload only dirty 256x256 tiles to the GPU texture cache (composited in parallel).
    pub fn sync_dirty_tiles(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        doc: &Document,
        dirty_coords: &[TileCoord],
    ) {
        let composited: Vec<(TileCoord, Vec<u8>)> = if dirty_coords.len() > 1 {
            dirty_coords
                .par_iter()
                .map(|&coord| (coord, composite_tile_rgba8(doc, coord)))
                .collect()
        } else {
            dirty_coords
                .iter()
                .map(|&coord| (coord, composite_tile_rgba8(doc, coord)))
                .collect()
        };

        for (coord, rgba) in composited {
            if let Some(existing) = self.tile_cache.entries.get(&coord) {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &existing.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    &rgba,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(TILE_SIZE * 4),
                        rows_per_image: Some(TILE_SIZE),
                    },
                    wgpu::Extent3d {
                        width: TILE_SIZE,
                        height: TILE_SIZE,
                        depth_or_array_layers: 1,
                    },
                );
                self.tile_cache.touch(coord);
                continue;
            }

            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("forge-tile-256"),
                size: wgpu::Extent3d {
                    width: TILE_SIZE,
                    height: TILE_SIZE,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(TILE_SIZE * 4),
                    rows_per_image: Some(TILE_SIZE),
                },
                wgpu::Extent3d {
                    width: TILE_SIZE,
                    height: TILE_SIZE,
                    depth_or_array_layers: 1,
                },
            );
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("forge-tile-bind-group"),
                layout: &self.tile_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            self.tile_cache.entries.insert(
                coord,
                CachedGpuTile {
                    texture,
                    bind_group,
                },
            );
            self.tile_cache.touch(coord);
            self.tile_cache.evict_if_needed();
        }
    }

    /// Number of tiles currently cached in VRAM.
    #[must_use]
    pub fn cached_tile_count(&self) -> usize {
        self.tile_cache.len()
    }

    /// Render the document canvas and its cached tiles into `target_view`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_canvas(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        viewport_size: (u32, u32),
        doc: &Document,
        viewport: ViewportTransform,
    ) {
        let vw = viewport_size.0.max(1) as f32;
        let vh = viewport_size.1.max(1) as f32;

        // Draw paper backdrop (finite canvas) or full-viewport paper tone (infinite canvas)
        let mut draw_items: Vec<(TileUniforms, Option<TileCoord>)> = Vec::new();
        if doc.infinite_canvas {
            draw_items.push((
                TileUniforms {
                    rect_ndc: [-1.0, 1.0, 2.0, 2.0],
                    tint: doc.background.to_f32_rgba(),
                },
                None,
            ));
            for &coord in self.tile_cache.entries.keys() {
                let (ox, oy) = coord.pixel_origin_signed();
                let rect = canvas_rect_ndc(
                    Vec2::new(ox as f32, oy as f32),
                    Vec2::new(TILE_SIZE as f32, TILE_SIZE as f32),
                    doc.size,
                    viewport,
                    vw,
                    vh,
                );
                draw_items.push((
                    TileUniforms {
                        rect_ndc: rect,
                        tint: [1.0, 1.0, 1.0, 1.0],
                    },
                    Some(coord),
                ));
            }
        } else {
            let canvas_rect = canvas_rect_ndc(
                Vec2::ZERO,
                Vec2::new(doc.size.width as f32, doc.size.height as f32),
                doc.size,
                viewport,
                vw,
                vh,
            );
            draw_items.push((
                TileUniforms {
                    rect_ndc: canvas_rect,
                    tint: doc.background.to_f32_rgba(),
                },
                None,
            ));

            for ty in 0..doc.size.tiles_y() as i32 {
                for tx in 0..doc.size.tiles_x() as i32 {
                    let coord = TileCoord { x: tx, y: ty };
                    if !self.tile_cache.entries.contains_key(&coord) {
                        continue;
                    }
                    let (ox, oy) = coord.pixel_origin_signed();
                    let rect = canvas_rect_ndc(
                        Vec2::new(ox as f32, oy as f32),
                        Vec2::new(TILE_SIZE as f32, TILE_SIZE as f32),
                        doc.size,
                        viewport,
                        vw,
                        vh,
                    );
                    draw_items.push((
                        TileUniforms {
                            rect_ndc: rect,
                            tint: [1.0, 1.0, 1.0, 1.0],
                        },
                        Some(coord),
                    ));
                }
            }
        }

        // Grow reusable uniform buffer pool if needed and update buffers in place
        while self.uniform_pool.len() < draw_items.len() {
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("forge-tile-uniform-buf"),
                size: std::mem::size_of::<TileUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("forge-tile-uniform-bg"),
                layout: &self.uniform_bind_group_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buf.as_entire_binding(),
                }],
            });
            self.uniform_pool.push((buf, bg));
        }

        let mut draw_count = 0usize;
        for (idx, (uniforms, _)) in draw_items.iter().enumerate() {
            queue.write_buffer(&self.uniform_pool[idx].0, 0, bytemuck::bytes_of(uniforms));
            draw_count += 1;
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("forge-canvas-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.11,
                        g: 0.12,
                        b: 0.14,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        pass.set_pipeline(&self.pipeline);
        for (idx, (_, maybe_coord)) in draw_items.iter().enumerate().take(draw_count) {
            let tex_bg = match maybe_coord {
                Some(coord) => match self.tile_cache.entries.get(coord) {
                    Some(entry) => &entry.bind_group,
                    None => {
                        warn!("Missing cached tile {coord:?} during draw");
                        continue;
                    }
                },
                None => &self.bg_texture_bind_group,
            };
            pass.set_bind_group(0, &self.uniform_pool[idx].1, &[]);
            pass.set_bind_group(1, tex_bg, &[]);
            pass.draw(0..6, 0..1);
        }
    }
}

fn canvas_rect_ndc(
    canvas_origin: Vec2,
    canvas_size_px: Vec2,
    doc_size: CanvasSize,
    viewport: ViewportTransform,
    vw: f32,
    vh: f32,
) -> [f32; 4] {
    let top_left_screen = viewport.canvas_to_screen(canvas_origin, doc_size);
    let size_screen = canvas_size_px * viewport.zoom;
    let ndc_x = top_left_screen.x / (vw * 0.5);
    let ndc_y = -(top_left_screen.y / (vh * 0.5));
    let ndc_w = size_screen.x / (vw * 0.5);
    let ndc_h = size_screen.y / (vh * 0.5);
    [ndc_x, ndc_y, ndc_w, ndc_h]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_uniform_and_vertex_layouts_are_16_byte_aligned() {
        assert_eq!(std::mem::size_of::<gpu_brush::GpuBrushUniforms>() % 16, 0);
        assert_eq!(std::mem::size_of::<mesh3d::Vertex3D>(), 40);
    }
}
