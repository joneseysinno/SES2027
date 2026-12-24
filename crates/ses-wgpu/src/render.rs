//! The device, the grid pipeline, and two places to draw: a window's
//! surface (browser canvas or native window) and an offscreen texture
//! (tests, thumbnails, and screenshots for the docs).

use std::fmt;

use crate::frame::FrameGpu;
use crate::glass::{GlassGpu, GlassPass};
use crate::graph3d::{GraphPass, LinkGpu, NodeGpu};
use crate::lines::{LineGpu, LinesPass};
use crate::parts::{InstGpu, PartsPass, ScenePack};

/// Reversed depth: cleared to 0 (infinity), nearer is greater.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Offscreen colour: plain 8-bit RGBA, read back row by row.
pub const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[derive(Debug)]
pub enum Error {
    /// No WebGPU (or native) adapter: the browser or webview lacks WebGPU.
    NoAdapter(String),
    Device(String),
    Surface(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoAdapter(e) => write!(f, "no WebGPU adapter: {e}"),
            Error::Device(e) => write!(f, "could not open the GPU device: {e}"),
            Error::Surface(e) => write!(f, "could not draw to the window: {e}"),
        }
    }
}

impl std::error::Error for Error {}

/// An instance for this platform: WebGPU in a browser, the native APIs
/// elsewhere. Never WebGL.
pub fn instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
}

/// Ask for an adapter (one that can draw to `surface`, if given) and open
/// a device on it with the limits every WebGPU implementation offers.
pub async fn open(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), Error> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: surface,
            ..Default::default()
        })
        .await
        .map_err(|e| Error::NoAdapter(e.to_string()))?;
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("ses-wgpu"),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        })
        .await
        .map_err(|e| Error::Device(e.to_string()))?;
    Ok((adapter, device, queue))
}

/// The per-frame uniform block every pass reads (group 0).
pub struct FrameBlock {
    pub buffer: wgpu::Buffer,
    pub layout: wgpu::BindGroupLayout,
    pub bind_group: wgpu::BindGroup,
}

impl FrameBlock {
    pub fn new(device: &wgpu::Device) -> FrameBlock {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame"),
            size: std::mem::size_of::<FrameGpu>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame"),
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
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        FrameBlock {
            buffer,
            layout,
            bind_group,
        }
    }

    pub fn upload(&self, queue: &wgpu::Queue, frame: &FrameGpu) {
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(frame));
    }
}

/// The work-plane grid: one full-screen triangle.
pub struct GridPass {
    pipeline: wgpu::RenderPipeline,
}

impl GridPass {
    pub fn new(
        device: &wgpu::Device,
        frame_layout: &wgpu::BindGroupLayout,
        color: wgpu::TextureFormat,
    ) -> GridPass {
        let source = format!(
            "{}\n{}",
            include_str!("frame.wgsl"),
            include_str!("grid.wgsl")
        );
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("grid.wgsl"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("grid"),
            bind_group_layouts: &[Some(frame_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("grid"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                // Glass drawn after it is behind or before its lines, never
                // cut away by the empty plane between them.
                depth_write_enabled: Some(false),
                // Reversed depth: nearer is greater. Parts drawn first
                // (step 4) hide the grid behind them.
                depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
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
        GridPass { pipeline }
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.draw(0..3, 0..1);
    }
}

/// Draws frames into any colour target of one format.
pub struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub color_format: wgpu::TextureFormat,
    frame: FrameBlock,
    grid: GridPass,
    pub parts: PartsPass,
    pub lines: LinesPass,
    pub graph: GraphPass,
    glass: GlassPass,
    /// Draw the work-plane grid (the graph editor turns it off).
    pub grid_on: bool,
    depth: Option<(wgpu::TextureView, (u32, u32))>,
    /// The second camera's own.
    glass_depth: Option<(wgpu::TextureView, (u32, u32))>,
}

impl Renderer {
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        color_format: wgpu::TextureFormat,
    ) -> Self {
        let frame = FrameBlock::new(&device);
        let grid = GridPass::new(&device, &frame.layout, color_format);
        let parts = PartsPass::new(&device, &frame.layout, color_format);
        let lines = LinesPass::new(&device, &frame.layout, color_format);
        let graph = GraphPass::new(&device, &frame.layout, color_format);
        let glass = GlassPass::new(&device, &frame.layout, color_format);
        Renderer {
            device,
            queue,
            color_format,
            frame,
            grid,
            parts,
            lines,
            graph,
            glass,
            grid_on: true,
            depth: None,
            glass_depth: None,
        }
    }

    fn depth_view(&mut self, size: (u32, u32)) -> wgpu::TextureView {
        if let Some((view, s)) = &self.depth
            && *s == size
        {
            return view.clone();
        }
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&Default::default());
        self.depth = Some((view.clone(), size));
        view
    }

    /// Upload a scene's pieces (once per scene).
    pub fn set_scene(&mut self, pack: &ScenePack) {
        self.parts.set_scene(&self.device, &self.queue, pack);
    }

    /// This frame's drawn nodes.
    pub fn set_instances(&mut self, insts: &[InstGpu]) {
        self.parts.set_instances(&self.device, &self.queue, insts);
    }

    /// This frame's boundaries (the nodes view; empty when it is off).
    pub fn set_hulls(&mut self, insts: &[InstGpu]) {
        self.parts.set_hulls(&self.device, &self.queue, insts);
    }

    /// This frame's tool lines (empty when no tool is drawing).
    pub fn set_lines(&mut self, lines: &[LineGpu]) {
        self.lines.set(&self.device, &self.queue, lines);
    }

    /// This frame's graph (the 3D graph editor; empty elsewhere).
    pub fn set_graph(&mut self, nodes: &[NodeGpu], links: &[LinkGpu]) {
        self.graph.set(&self.device, &self.queue, nodes, links);
    }

    /// Draw what is set now as the second camera's picture, laid over the
    /// window at `at` by the next [`Renderer::render`] (ADR 0145). Then set the
    /// window's own instances and lines.
    pub fn render_glass(&mut self, at: &GlassGpu, frame: &FrameGpu, background: [f32; 4]) {
        let target = self.glass.put(&self.device, &self.queue, at);
        // It is not in its own picture.
        self.glass.take_away();
        std::mem::swap(&mut self.depth, &mut self.glass_depth);
        self.render(&target, (at.side(), at.side()), frame, background);
        std::mem::swap(&mut self.depth, &mut self.glass_depth);
        self.glass.put(&self.device, &self.queue, at);
    }

    /// No second camera from now on.
    pub fn no_glass(&mut self) {
        self.glass.take_away();
    }

    /// Clear to the theme's background and draw the parts, the grid and
    /// a tool's lines.
    pub fn render(
        &mut self,
        target: &wgpu::TextureView,
        size: (u32, u32),
        frame: &FrameGpu,
        background: [f32; 4],
    ) {
        let depth = self.depth_view(size);
        self.frame.upload(&self.queue, frame);
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        {
            let [r, g, b, a] = background.map(f64::from);
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.frame.bind_group, &[]);
            // Parts first, then the grid tests against their depth.
            self.parts.draw(&mut pass);
            self.graph.draw(&mut pass);
            if self.grid_on {
                self.grid.draw(&mut pass);
            }
            // Glass over the parts and grid, then lines over all.
            self.parts.draw_hulls(&mut pass);
            self.lines.draw(&mut pass);
            self.glass.draw(&mut pass);
        }
        self.queue.submit([enc.finish()]);
    }
}

/// A window to draw in: a browser canvas or a native window.
pub struct Window {
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    pub renderer: Renderer,
}

impl Window {
    /// Configure `surface` on the device and set up the renderer. Prefers
    /// a non-sRGB format so theme colours land as written.
    pub fn new(
        surface: wgpu::Surface<'static>,
        adapter: &wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        size: (u32, u32),
    ) -> Result<Window, Error> {
        let config = surface_config(&surface, adapter, size)?;
        surface.configure(&device, &config);
        let format = config.format;
        Ok(Window {
            surface,
            config,
            renderer: Renderer::new(device, queue, format),
        })
    }

    pub fn resize(&mut self, size: (u32, u32)) {
        let (w, h) = (size.0.max(1), size.1.max(1));
        if (w, h) != (self.config.width, self.config.height) {
            self.config.width = w;
            self.config.height = h;
            self.surface.configure(&self.renderer.device, &self.config);
        }
    }

    pub fn render(&mut self, frame: &FrameGpu, background: [f32; 4]) -> Result<(), Error> {
        use wgpu::CurrentSurfaceTexture as T;
        let tex = match self.surface.get_current_texture() {
            T::Success(t) | T::Suboptimal(t) => t,
            T::Outdated | T::Lost => {
                self.surface.configure(&self.renderer.device, &self.config);
                return Ok(());
            }
            other => return Err(Error::Surface(format!("{other:?}"))),
        };
        let view = tex.texture.create_view(&Default::default());
        let size = (self.config.width, self.config.height);
        self.renderer.render(&view, size, frame, background);
        self.renderer.queue.present(tex);
        Ok(())
    }
}

/// Draw one frame into memory and read it back as RGBA rows.
pub struct Offscreen {
    pub renderer: Renderer,
}

impl Offscreen {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Offscreen {
            renderer: Renderer::new(device, queue, OFFSCREEN_FORMAT),
        }
    }

    /// Render at `size` framebuffer pixels; returns tightly packed RGBA8.
    pub fn render(&mut self, size: (u32, u32), frame: &FrameGpu, background: [f32; 4]) -> Vec<u8> {
        let r = &mut self.renderer;
        let extent = wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        };
        let tex = r.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: OFFSCREEN_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&Default::default());
        r.render(&view, size, frame, background);

        read_back(&r.device, &r.queue, &tex, size)
    }
}

/// How a window's surface is set up: a non-sRGB format when there is one,
/// so theme colours land as written.
pub fn surface_config(
    surface: &wgpu::Surface<'_>,
    adapter: &wgpu::Adapter,
    size: (u32, u32),
) -> Result<wgpu::SurfaceConfiguration, Error> {
    let caps = surface.get_capabilities(adapter);
    let format = caps
        .formats
        .iter()
        .copied()
        .find(|f| f.remove_srgb_suffix() == *f)
        .or_else(|| caps.formats.first().copied())
        .ok_or_else(|| Error::Surface("no surface formats".into()))?;
    let alpha_mode = caps
        .alpha_modes
        .first()
        .copied()
        .unwrap_or(wgpu::CompositeAlphaMode::Auto);
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width: size.0.max(1),
        height: size.1.max(1),
        present_mode: wgpu::PresentMode::AutoVsync,
        desired_maximum_frame_latency: 2,
        alpha_mode,
        view_formats: vec![],
        color_space: wgpu::SurfaceColorSpace::Auto,
    };
    Ok(config)
}

/// Copy `tex` (RGBA8, `size` px) back to memory as tightly packed rows.
pub fn read_back(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
    size: (u32, u32),
) -> Vec<u8> {
    let extent = wgpu::Extent3d {
        width: size.0,
        height: size.1,
        depth_or_array_layers: 1,
    };
    let row = size.0 * 4;
    let padded =
        row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (padded * size.1) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        tex.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(size.1),
            },
        },
        extent,
    );
    queue.submit([enc.finish()]);
    let slice = buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = slice.get_mapped_range().expect("mapped readback");
    let mut out = Vec::with_capacity((row * size.1) as usize);
    for y in 0..size.1 {
        let start = (y * padded) as usize;
        out.extend_from_slice(&data[start..start + row as usize]);
    }
    drop(data);
    buf.unmap();
    out
}
