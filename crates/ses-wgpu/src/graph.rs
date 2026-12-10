//! The node editor's GPU side (ADR 0038, step G4).
//!
//! `ses_graphview::draw` turns a scene into boxes, wire pieces and labels;
//! this module uploads the boxes and pieces and draws them: rounded boxes
//! with a signed distance in the fragment shader (round on every plane,
//! even under the stacked view's oblique), and wires as screen-space quads.
//! Labels are placed by the window (DOM text), so nothing here knows a
//! font.

use bytemuck::{Pod, Zeroable};
use ses_graphview::draw::{BoxShape, Drawing, Eye, Segment};

use crate::render::{Error, OFFSCREEN_FORMAT};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct EyeGpu {
    m0: [f32; 4],
    m1: [f32; 4],
    viewport: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct BoxGpu {
    rect: [f32; 4],
    shape: [f32; 4],
    fill: [f32; 4],
    stroke: [f32; 4],
    band_fill: [f32; 4],
}

impl From<&BoxShape> for BoxGpu {
    fn from(b: &BoxShape) -> Self {
        BoxGpu {
            rect: b.rect,
            shape: [b.depth, b.radius, b.stroke_px, b.band],
            fill: b.fill,
            stroke: b.stroke,
            band_fill: b.band_fill,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct SegGpu {
    a: [f32; 4],
    b: [f32; 4],
    color: [f32; 4],
}

impl From<&Segment> for SegGpu {
    fn from(s: &Segment) -> Self {
        SegGpu {
            a: [s.a[0], s.a[1], s.a[2], s.width_px],
            b: [s.b[0], s.b[1], s.b[2], s.width_px],
            color: s.color,
        }
    }
}

fn eye_gpu(eye: &Eye) -> EyeGpu {
    let m = eye.matrix();
    let f = |r: [f64; 4]| [r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32];
    EyeGpu {
        m0: f(m[0]),
        m1: f(m[1]),
        viewport: [eye.viewport[0] as f32, eye.viewport[1] as f32, 1.0, 0.0],
    }
}

/// One instanced list in a storage buffer that grows as needed.
struct List {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    buffer: Option<wgpu::Buffer>,
    group: Option<wgpu::BindGroup>,
    count: u32,
}

impl List {
    fn new(
        device: &wgpu::Device,
        eye_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        source: String,
        name: &str,
        vs: &str,
        fs: &str,
    ) -> List {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(name),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(name),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(name),
            bind_group_layouts: &[Some(eye_layout), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(name),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(vs),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(fs),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        List {
            layout,
            pipeline,
            buffer: None,
            group: None,
            count: 0,
        }
    }

    fn set(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8], count: usize) {
        self.count = count as u32;
        if count == 0 {
            return;
        }
        let need = bytes.len() as u64;
        if self.buffer.as_ref().is_none_or(|b| b.size() < need) {
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("graph list"),
                size: need.next_power_of_two().max(4096),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("graph list"),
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

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.count == 0 {
            return;
        }
        let Some(group) = &self.group else { return };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(1, group, &[]);
        pass.draw(0..6, 0..self.count);
    }
}

/// Draws a [`Drawing`] into any colour target of its format.
pub struct GraphRenderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    eye: wgpu::Buffer,
    eye_group: wgpu::BindGroup,
    back: List,
    boxes: List,
    segs: List,
    overlay: List,
}

impl GraphRenderer {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let src = include_str!("graph.wgsl");
        let (head, rest) = src.split_once("// --- boxes").expect("boxes marker");
        let (box_src, seg_src) = rest.split_once("// --- segments").expect("segments marker");
        let eye_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("graph eye"),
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
        let eye = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("graph eye"),
            size: std::mem::size_of::<EyeGpu>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let eye_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("graph eye"),
            layout: &eye_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: eye.as_entire_binding(),
            }],
        });
        let boxes = List::new(
            &device,
            &eye_layout,
            format,
            format!("{head}\n{box_src}"),
            "graph boxes",
            "vs_box",
            "fs_box",
        );
        let back = List::new(
            &device,
            &eye_layout,
            format,
            format!("{head}\n{box_src}"),
            "graph back",
            "vs_box",
            "fs_box",
        );
        let overlay = List::new(
            &device,
            &eye_layout,
            format,
            format!("{head}\n{box_src}"),
            "graph overlay",
            "vs_box",
            "fs_box",
        );
        let segs = List::new(
            &device,
            &eye_layout,
            format,
            format!("{head}\n{seg_src}"),
            "graph wires",
            "vs_seg",
            "fs_seg",
        );
        GraphRenderer {
            device,
            queue,
            eye,
            eye_group,
            back,
            boxes,
            segs,
            overlay,
        }
    }

    /// This drawing's shapes (call when the scene or the eye changed).
    pub fn set(&mut self, drawing: &Drawing) {
        let boxes: Vec<BoxGpu> = drawing.boxes.iter().map(BoxGpu::from).collect();
        let segs: Vec<SegGpu> = drawing.segments.iter().map(SegGpu::from).collect();
        let overlay: Vec<BoxGpu> = drawing.overlay.iter().map(BoxGpu::from).collect();
        let back: Vec<BoxGpu> = drawing.back.iter().map(BoxGpu::from).collect();
        self.back.set(
            &self.device,
            &self.queue,
            bytemuck::cast_slice(&back),
            back.len(),
        );
        self.overlay.set(
            &self.device,
            &self.queue,
            bytemuck::cast_slice(&overlay),
            overlay.len(),
        );
        self.boxes.set(
            &self.device,
            &self.queue,
            bytemuck::cast_slice(&boxes),
            boxes.len(),
        );
        self.segs.set(
            &self.device,
            &self.queue,
            bytemuck::cast_slice(&segs),
            segs.len(),
        );
    }

    /// Clear to `background` and draw: sheets and blobs, wires, cards, then
    /// the overlay (portals, hubs, the picked ring).
    pub fn render(&self, target: &wgpu::TextureView, eye: &Eye, background: [f32; 4]) {
        self.queue
            .write_buffer(&self.eye, 0, bytemuck::bytes_of(&eye_gpu(eye)));
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let [r, g, b, a] = background.map(f64::from);
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("graph"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.eye_group, &[]);
            self.back.draw(&mut pass);
            self.segs.draw(&mut pass);
            self.boxes.draw(&mut pass);
            self.overlay.draw(&mut pass);
        }
        self.queue.submit([enc.finish()]);
    }

    /// Draw into memory at `size` framebuffer px and read back RGBA8 rows
    /// (tests and screenshots). The renderer must use [`OFFSCREEN_FORMAT`].
    pub fn render_rgba(&self, size: (u32, u32), eye: &Eye, background: [f32; 4]) -> Vec<u8> {
        let extent = wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        };
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("graph offscreen"),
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
        self.render(&view, eye, background);
        crate::render::read_back(&self.device, &self.queue, &tex, size)
    }
}

/// The node editor in a window: a browser canvas or a native window.
pub struct GraphWindow {
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    pub renderer: GraphRenderer,
}

impl GraphWindow {
    pub fn new(
        surface: wgpu::Surface<'static>,
        adapter: &wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        size: (u32, u32),
    ) -> Result<GraphWindow, Error> {
        let config = crate::render::surface_config(&surface, adapter, size)?;
        surface.configure(&device, &config);
        let renderer = GraphRenderer::new(device, queue, config.format);
        Ok(GraphWindow {
            surface,
            config,
            renderer,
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

    pub fn render(&mut self, eye: &Eye, background: [f32; 4]) -> Result<(), Error> {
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
        self.renderer.render(&view, eye, background);
        self.renderer.queue.present(tex);
        Ok(())
    }
}
