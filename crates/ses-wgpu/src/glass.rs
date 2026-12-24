//! The second camera's circle over the window (ADR 0145). Its picture is
//! drawn like any other, into a square texture; [`GlassPass`] lays it over
//! the frame.

use bytemuck::{Pod, Zeroable};

/// Where the circle is, framebuffer pixels, and its rim's colour.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GlassGpu {
    /// Middle x, y, radius, unused.
    pub at: [f32; 4],
    pub rim: [f32; 4],
}

impl GlassGpu {
    /// How big its picture is, pixels each way.
    pub fn side(&self) -> u32 {
        (self.at[2] * 2.0).round().max(1.0) as u32
    }
}

pub struct GlassPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    place: wgpu::Buffer,
    color: wgpu::TextureFormat,
    picture: Option<(wgpu::TextureView, wgpu::BindGroup, u32)>,
    on: bool,
}

impl GlassPass {
    pub fn new(device: &wgpu::Device, frame_layout: &wgpu::BindGroupLayout, color: wgpu::TextureFormat) -> GlassPass {
        let source = format!("{}\n{}", include_str!("frame.wgsl"), include_str!("glass.wgsl"));
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glass.wgsl"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glass"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glass"),
            bind_group_layouts: &[Some(frame_layout), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("glass"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                cull_mode: None,
                ..Default::default()
            },
            // Over everything.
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
        let place = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glass"),
            size: std::mem::size_of::<GlassGpu>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        GlassPass { pipeline, layout, place, color, picture: None, on: false }
    }

    /// Have the circle there from now on, and answer what to draw its
    /// picture into.
    pub(crate) fn put(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, at: &GlassGpu) -> wgpu::TextureView {
        queue.write_buffer(&self.place, 0, bytemuck::bytes_of(at));
        self.on = true;
        let side = at.side();
        if let Some((view, _, s)) = &self.picture
            && *s == side
        {
            return view.clone();
        }
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glass"),
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.color,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&Default::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.place.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
            ],
        });
        self.picture = Some((view.clone(), bind_group, side));
        view
    }

    pub(crate) fn take_away(&mut self) {
        self.on = false;
    }

    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let (true, Some((_, bind_group, _))) = (self.on, &self.picture) else { return };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(1, bind_group, &[]);
        pass.draw(0..4, 0..1);
    }
}
