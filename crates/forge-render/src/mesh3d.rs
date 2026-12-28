//! Hardware `wgpu` 3D mesh rendering pipeline with Z-buffer and PBR WGSL shader.

use bytemuck::{Pod, Zeroable};
use forge_3d::{MeshPrimitive, Scene3D, SceneObject3D};
use forge_core::CanvasSize;
use glam::{Mat4, Vec3, Vec4};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct Vertex3D {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct MeshUniforms {
    mvp: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    light_dir: [f32; 4],
    eye_pos: [f32; 4],
    material: [f32; 4],
}

/// Hardware `wgpu` 3D mesh renderer for `Scene3D` layers.
pub struct Mesh3DRenderer {
    pipeline: wgpu::RenderPipeline,
    uniform_layout: wgpu::BindGroupLayout,
}

impl Mesh3DRenderer {
    /// Initialize the 3D PBR pipeline with `Depth32Float` Z-buffering.
    #[must_use]
    pub fn new(device: &wgpu::Device, color_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forge-mesh3d-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("mesh3d.wgsl").into()),
        });

        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("forge-mesh3d-uniform-layout"),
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

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("forge-mesh3d-pipeline-layout"),
            bind_group_layouts: &[Some(&uniform_layout)],
            immediate_size: 0,
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex3D>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        };

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("forge-mesh3d-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(vertex_layout)],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Self {
            pipeline,
            uniform_layout,
        }
    }

    /// Render `scene` into `color_view` using a `Depth32Float` attachment.
    pub fn render_scene(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        color_view: &wgpu::TextureView,
        canvas: CanvasSize,
        scene: &Scene3D,
    ) {
        let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("forge-mesh3d-depth"),
            size: wgpu::Extent3d {
                width: canvas.width.max(1),
                height: canvas.height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let aspect = (canvas.width as f32) / (canvas.height.max(1) as f32);
        let proj = perspective_rh(scene.camera.fov_deg.to_radians(), aspect, 0.1, 100.0);
        let view = scene.camera.view_matrix();
        let vp = proj * view;
        let eye = scene.camera.eye_position();
        let light = scene.light_dir.normalize_or(Vec3::Y);

        let mut draw_calls: Vec<(wgpu::Buffer, wgpu::BindGroup, u32)> = Vec::new();
        for obj in &scene.objects {
            if !obj.visible {
                continue;
            }
            let verts = build_object_vertices(obj);
            if verts.is_empty() {
                continue;
            }
            let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("forge-mesh3d-vbuf"),
                contents: bytemuck::cast_slice(&verts),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let model = obj.model_matrix();
            let mvp = vp * model;
            let uniforms = MeshUniforms {
                mvp: mvp.to_cols_array_2d(),
                model: model.to_cols_array_2d(),
                light_dir: [light.x, light.y, light.z, 0.0],
                eye_pos: [eye.x, eye.y, eye.z, 1.0],
                material: [
                    obj.material.metallic,
                    obj.material.roughness,
                    obj.material.emission,
                    0.0,
                ],
            };
            let ubuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("forge-mesh3d-ubuf"),
                contents: bytemuck::bytes_of(&uniforms),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("forge-mesh3d-bg"),
                layout: &self.uniform_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: ubuf.as_entire_binding(),
                }],
            });
            draw_calls.push((vbuf, bg, verts.len() as u32));
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("forge-mesh3d-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: color_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        pass.set_pipeline(&self.pipeline);
        for (vbuf, bg, count) in &draw_calls {
            pass.set_bind_group(0, bg, &[]);
            pass.set_vertex_buffer(0, vbuf.slice(..));
            pass.draw(0..*count, 0..1);
        }
    }
}

fn build_object_vertices(obj: &SceneObject3D) -> Vec<Vertex3D> {
    let color = obj.color.to_f32_rgba();
    let Some(mesh) = &obj.mesh else {
        let mut temp = obj.clone();
        let mesh = temp.ensure_mesh_mut();
        let tris = mesh.to_triangles_with_modifiers(&obj.modifiers);
        return triangles_to_vertices(&tris, &obj.bones, color);
    };
    let tris = mesh.to_triangles_with_modifiers(&obj.modifiers);
    triangles_to_vertices(&tris, &obj.bones, color)
}

fn triangles_to_vertices(
    tris: &[[Vec3; 3]],
    bones: &[forge_3d::Bone3D],
    color: [f32; 4],
) -> Vec<Vertex3D> {
    let mut out = Vec::with_capacity(tris.len() * 3);
    for &[mut a, mut b, mut c] in tris {
        for bone in bones {
            a = bone.deform_vertex(a);
            b = bone.deform_vertex(b);
            c = bone.deform_vertex(c);
        }
        let n = (b - a).cross(c - a).normalize_or(Vec3::Y);
        for v in [a, b, c] {
            out.push(Vertex3D {
                pos: v.to_array(),
                normal: n.to_array(),
                color,
            });
        }
    }
    let _ = MeshPrimitive::Cube;
    out
}

fn perspective_rh(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y_rad * 0.5).tan();
    let nf = 1.0 / (near - far);
    Mat4::from_cols(
        Vec4::new(f / aspect, 0.0, 0.0, 0.0),
        Vec4::new(0.0, f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, (far + near) * nf, -1.0),
        Vec4::new(0.0, 0.0, 2.0 * far * near * nf, 0.0),
    )
}
