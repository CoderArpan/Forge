//! WGSL compute-shader brush rasterizer for GPU-first 2D painting.

use bytemuck::{Pod, Zeroable};
use forge_color::ColorRgba8;
use forge_core::TILE_SIZE;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct GpuBrushUniforms {
    pub dab: [f32; 4],
    pub color: [f32; 4],
    pub flags: [f32; 4],
}

/// GPU compute pipeline that stamps brush/eraser dabs directly into 256x256 storage textures.
pub struct GpuBrushEngine {
    pipeline: wgpu::ComputePipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    uniform_buf: wgpu::Buffer,
}

impl GpuBrushEngine {
    /// Create the WGSL compute brush pipeline on `device`.
    #[must_use]
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forge-brush-compute-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("brush_compute.wgsl").into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("forge-brush-compute-layout"),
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
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::ReadWrite,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("forge-brush-compute-pipeline-layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("forge-brush-compute-pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("cs_stamp_dab"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });

        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("forge-brush-compute-uniform"),
            size: std::mem::size_of::<GpuBrushUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            pipeline,
            bind_group_layout,
            uniform_buf,
        }
    }

    /// Dispatch a compute brush dab into a 256x256 `Rgba8Unorm` storage texture.
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_dab(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        tile_view: &wgpu::TextureView,
        local_cx: f32,
        local_cy: f32,
        radius: f32,
        hardness: f32,
        color: ColorRgba8,
        opacity: f32,
        erase: bool,
    ) {
        let uniforms = GpuBrushUniforms {
            dab: [local_cx, local_cy, radius, hardness],
            color: [
                f32::from(color.r) / 255.0,
                f32::from(color.g) / 255.0,
                f32::from(color.b) / 255.0,
                (f32::from(color.a) / 255.0) * opacity.clamp(0.0, 1.0),
            ],
            flags: [if erase { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
        };
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&uniforms));

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("forge-brush-compute-bg"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(tile_view),
                },
            ],
        });

        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("forge-brush-compute-pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        let groups = TILE_SIZE.div_ceil(8);
        pass.dispatch_workgroups(groups, groups, 1);
    }
}
