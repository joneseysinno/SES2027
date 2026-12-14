//! Lines drawn over the scene (ADR 0027): what a tool is drawing.

use bytemuck::{Pod, Zeroable};
use ses_view::{Camera, Seg};

/// One line for the GPU: eye-relative ends in mm, width in CSS px.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct LineGpu {
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub color: [f32; 4],
}

/// Width of a tool's lines, CSS px.
pub const LINE_PX: f32 = 2.0;

impl LineGpu {
    pub fn of(seg: &Seg, cam: &Camera) -> LineGpu {
        Self::wide(seg, cam, LINE_PX)
    }

    /// As [`LineGpu::of`], `px` CSS pixels wide. A segment with both ends
    /// at one point draws as a square dot that wide.
    pub fn wide(seg: &Seg, cam: &Camera, px: f32) -> LineGpu {
        let a = seg.a.rte_mm(cam.eye);
        let b = seg.b.rte_mm(cam.eye);
        LineGpu {
            a: [a.x, a.y, a.z, px],
            b: [b.x, b.y, b.z, px],
            color: seg.color,
        }
    }
}

pub struct LinesPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    buffer: Option<wgpu::Buffer>,
    bind_group: Option<wgpu::BindGroup>,
    count: u32,
}

impl LinesPass {
    pub fn new(
        device: &wgpu::Device,
        frame_layout: &wgpu::BindGroupLayout,
        color: wgpu::TextureFormat,
    ) -> LinesPass {
        let source = format!(
            "{}\n{}",
            include_str!("frame.wgsl"),
            include_str!("lines.wgsl")
        );
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lines.wgsl"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("lines"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("lines"),
            bind_group_layouts: &[Some(frame_layout), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("lines"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            // On top of parts and grid: what you are drawing is never hidden.
            depth_stencil: Some(wgpu::DepthStencilState {
                format: crate::render::DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        LinesPass {
            pipeline,
            layout,
            buffer: None,
            bind_group: None,
            count: 0,
        }
    }

    /// This frame's lines.
    pub fn set(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, lines: &[LineGpu]) {
        self.count = lines.len() as u32;
        if lines.is_empty() {
            return;
        }
        let bytes: &[u8] = bytemuck::cast_slice(lines);
        let need = bytes.len() as u64;
        if self.buffer.as_ref().is_none_or(|b| b.size() < need) {
            let size = need
                .next_power_of_two()
                .max(std::mem::size_of::<LineGpu>() as u64 * 64);
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("lines"),
                size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("lines"),
                layout: &self.layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buf.as_entire_binding(),
                }],
            }));
            self.buffer = Some(buf);
        }
        if let Some(buf) = &self.buffer {
            queue.write_buffer(buf, 0, bytes);
        }
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(bg) = &self.bind_group else { return };
        if self.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(1, bg, &[]);
        pass.draw(0..6, 0..self.count);
    }
}
