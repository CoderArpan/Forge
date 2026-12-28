//! Cycles-style WGSL compute path tracer for photorealistic 3D scene rendering.

use bytemuck::{Pod, Zeroable};
use forge_3d::{MeshPrimitive, Scene3D, SceneObject3D};
use forge_color::ColorRgba8;
use glam::{Vec3, Vec4};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct PathUniforms {
    dims: [u32; 4],
    params: [u32; 4],
    cam_eye: [f32; 4],
    cam_forward: [f32; 4],
    cam_right: [f32; 4],
    cam_up: [f32; 4],
    light_dir: [f32; 4],
}

/// GPU triangle record uploaded to the compute path tracer storage buffer.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct PathTri {
    pub v0: [f32; 4],
    pub v1: [f32; 4],
    pub v2: [f32; 4],
    pub color: [f32; 4],
    pub material: [f32; 4],
}

/// Hardware `wgpu` compute path tracer for `Scene3D`.
pub struct PathTracerEngine {
    pipeline: wgpu::ComputePipeline,
    bind_group_layout: wgpu::BindGroupLayout,
}

impl PathTracerEngine {
    /// Initialize the WGSL compute path-tracing pipeline on `device`.
    #[must_use]
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forge-pathtracer-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("pathtracer.wgsl").into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("forge-pathtracer-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("forge-pathtracer-pipeline-layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("forge-pathtracer-pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("cs_pathtrace"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });

        Self {
            pipeline,
            bind_group_layout,
        }
    }

    /// Extract world-space triangles and material parameters from `scene`.
    #[must_use]
    pub fn extract_scene_triangles(scene: &Scene3D) -> Vec<PathTri> {
        let mut out = Vec::new();
        for obj in &scene.objects {
            if !obj.visible {
                continue;
            }
            let model = obj.model_matrix();
            let raw_tris = if let Some(mesh) = &obj.mesh {
                mesh.to_triangles_with_modifiers(&obj.modifiers)
            } else {
                let mut temp = obj.clone();
                temp.ensure_mesh_mut()
                    .to_triangles_with_modifiers(&obj.modifiers)
            };
            let [r, g, b, a] = obj.color.to_f32_rgba();
            let mat = [
                obj.material.metallic,
                obj.material.roughness,
                obj.material.emission,
                0.0,
            ];
            for tri in raw_tris {
                let mut world = [Vec3::ZERO; 3];
                for (i, &v) in tri.iter().enumerate() {
                    let mut deformed = v;
                    for bone in &obj.bones {
                        deformed = bone.deform_vertex(deformed);
                    }
                    let w = model * Vec4::new(deformed.x, deformed.y, deformed.z, 1.0);
                    world[i] = w.truncate();
                }
                out.push(PathTri {
                    v0: [world[0].x, world[0].y, world[0].z, 0.0],
                    v1: [world[1].x, world[1].y, world[1].z, 0.0],
                    v2: [world[2].x, world[2].y, world[2].z, 0.0],
                    color: [r, g, b, a],
                    material: mat,
                });
            }
        }

        if scene.particles.enabled {
            let [r, g, b, a] = scene.particles.color.to_f32_rgba();
            let cube_obj = SceneObject3D::new("particle", MeshPrimitive::Cube, ColorRgba8::WHITE);
            let cube = cube_obj
                .mesh
                .as_ref()
                .map_or_else(Vec::new, |m| m.to_triangles_with_modifiers(&[]));
            for p in &scene.particles.particles {
                for tri in &cube {
                    let v0 = tri[0] * 0.06 + p.pos;
                    let v1 = tri[1] * 0.06 + p.pos;
                    let v2 = tri[2] * 0.06 + p.pos;
                    out.push(PathTri {
                        v0: [v0.x, v0.y, v0.z, 0.0],
                        v1: [v1.x, v1.y, v1.z, 0.0],
                        v2: [v2.x, v2.y, v2.z, 0.0],
                        color: [r, g, b, a],
                        material: [0.0, 0.3, 1.5, 0.0],
                    });
                }
            }
        }

        out
    }

    /// Render `scene` to an RGBA8 pixel buffer using the WGSL compute path tracer.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn render_scene_to_rgba8(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene3D,
        width: u32,
        height: u32,
        samples_per_pixel: u32,
        max_bounces: u32,
        seed: u32,
    ) -> Option<Vec<u8>> {
        if width == 0 || height == 0 {
            return None;
        }
        let mut tris = Self::extract_scene_triangles(scene);
        let tri_count = tris.len() as u32;
        if tris.is_empty() {
            // Storage buffers cannot be 0-sized in WebGPU.
            tris.push(PathTri::zeroed());
        }

        let eye = scene.camera.eye_position();
        let forward = (scene.camera.target - eye).normalize_or_zero();
        let right = forward.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(forward).normalize_or_zero();
        let tan_half_fov = (scene.camera.fov_deg.to_radians() * 0.5).tan();
        let aspect = width as f32 / height as f32;
        let light = scene.light_dir.normalize_or_zero();

        let uniforms = PathUniforms {
            dims: [width, height, tri_count, samples_per_pixel.max(1)],
            params: [max_bounces.max(1), seed, 0, 0],
            cam_eye: [eye.x, eye.y, eye.z, tan_half_fov],
            cam_forward: [forward.x, forward.y, forward.z, aspect],
            cam_right: [right.x, right.y, right.z, 0.0],
            cam_up: [up.x, up.y, up.z, 0.0],
            light_dir: [light.x, light.y, light.z, 0.0],
        };

        let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("forge-pathtracer-uniforms"),
            contents: bytemuck::bytes_of(&uniforms),
            usage: wgpu::BufferUsages::UNIFORM,
        });

        let tri_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("forge-pathtracer-tris"),
            contents: bytemuck::cast_slice(&tris),
            usage: wgpu::BufferUsages::STORAGE,
        });

        let out_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("forge-pathtracer-output"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let out_view = out_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("forge-pathtracer-bg"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: tri_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&out_view),
                },
            ],
        });

        // wgpu requires copy_texture_to_buffer bytes_per_row aligned to 256 bytes.
        let unpadded_bpr = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;

        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("forge-pathtracer-staging"),
            size: u64::from(padded_bpr * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("forge-pathtracer-encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("forge-pathtracer-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
        }

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &out_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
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
        rx.recv().ok()?.ok()?;

        let mapped = slice.get_mapped_range().ok()?;
        let mut pixels = Vec::with_capacity((unpadded_bpr * height) as usize);
        for row in 0..height as usize {
            let start = row * padded_bpr as usize;
            pixels.extend_from_slice(&mapped[start..start + unpadded_bpr as usize]);
        }
        drop(mapped);
        staging.unmap();
        Some(pixels)
    }
}
