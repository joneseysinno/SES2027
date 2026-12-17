//! The 3D graph editor's pass (ADR 0111): every node and every link of a
//! graph in two instanced draws, depth tested against each other and the
//! drafting window's parts and grid.
//!
//! Positions arrive as exact [`LVec3`]s and are made eye-relative here, the
//! same way parts and tool lines are, so a graph drawn far from the origin
//! does not shake. What to draw (where nodes sit, which link is lit) is
//! decided elsewhere: the layout (stage 3) and the travel controls
//! (stage 4). This pass only draws what it is given.

use bytemuck::{Pod, Zeroable};
use glam::DVec3;
use ses_view::{Camera, LVec3};

/// Pieces each link's curve is cut into.
pub const LINK_SEGS: u32 = 16;
/// Vertices one node instance may use (a hex prism; boxes and spheres
/// leave the rest off screen).
const NODE_VERTS: u32 = 72;

/// What a node is drawn as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A card: a box.
    Box,
    /// A hub joining a link's many ends: a sphere.
    Sphere,
    /// A compute node: a hex prism standing on its axis.
    Hex,
}

/// One node for the GPU.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct NodeGpu {
    /// xyz eye-relative centre, mm; w = shape.
    pub c: [f32; 4],
    /// xyz half size, mm (sphere: x = radius); w = 1 when picked.
    pub h: [f32; 4],
    pub color: [f32; 4],
}

impl NodeGpu {
    /// `half` is the half size in mm along x, y, z (a sphere uses x).
    pub fn new(
        cam: &Camera,
        at: LVec3,
        shape: Shape,
        half: DVec3,
        color: [f32; 4],
        picked: bool,
    ) -> NodeGpu {
        let c = at.rte_mm(cam.eye);
        let s = match shape {
            Shape::Box => 0.0,
            Shape::Sphere => 1.0,
            Shape::Hex => 2.0,
        };
        NodeGpu {
            c: [c.x, c.y, c.z, s],
            h: [
                half.x as f32,
                half.y as f32,
                half.z as f32,
                if picked { 1.0 } else { 0.0 },
            ],
            color,
        }
    }
}

/// One link (or one spoke of a hub) for the GPU: a cubic curve.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct LinkGpu {
    /// xyz eye-relative, mm; w = width in CSS px.
    pub a: [f32; 4],
    pub c1: [f32; 4],
    pub c2: [f32; 4],
    pub b: [f32; 4],
    pub color: [f32; 4],
}

impl LinkGpu {
    /// A curve from `a` to `b` with handles `c1` and `c2`.
    pub fn curve(
        cam: &Camera,
        [a, c1, c2, b]: [LVec3; 4],
        px: f32,
        color: [f32; 4],
    ) -> LinkGpu {
        let p = |v: LVec3, w: f32| {
            let r = v.rte_mm(cam.eye);
            [r.x, r.y, r.z, w]
        };
        LinkGpu {
            a: p(a, px),
            c1: p(c1, 0.0),
            c2: p(c2, 0.0),
            b: p(b, 0.0),
            color,
        }
    }

    /// The curve the editor draws between two points that flow along `x`:
    /// it leaves `a` heading +x and arrives at `b` heading +x, so a link
    /// reads left to right even when its ends sit at different heights
    /// (nesting depth) or depths.
    pub fn flow(cam: &Camera, a: LVec3, b: LVec3, px: f32, color: [f32; 4]) -> LinkGpu {
        let len = (b - a).q().length() as i64;
        let reach = ((b.x - a.x).quanta().abs() / 2).max(len / 4);
        let dx = ses_units::Length::from_quanta(reach);
        let z = ses_units::Length::ZERO;
        let c1 = a + LVec3::new(dx, z, z);
        let c2 = b - LVec3::new(dx, z, z);
        Self::curve(cam, [a, c1, c2, b], px, color)
    }
}

pub struct GraphPass {
    nodes_pipe: wgpu::RenderPipeline,
    links_pipe: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    nodes: Option<wgpu::Buffer>,
    links: Option<wgpu::Buffer>,
    bind_group: Option<wgpu::BindGroup>,
    node_count: u32,
    link_count: u32,
}

fn storage(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

impl GraphPass {
    pub fn new(
        device: &wgpu::Device,
        frame_layout: &wgpu::BindGroupLayout,
        color: wgpu::TextureFormat,
    ) -> GraphPass {
        let source = format!(
            "{}\n{}",
            include_str!("frame.wgsl"),
            include_str!("graph3d.wgsl")
        );
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("graph3d.wgsl"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("graph3d"),
            entries: &[storage(0), storage(1)],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("graph3d"),
            bind_group_layouts: &[Some(frame_layout), Some(&layout)],
            immediate_size: 0,
        });
        let pipe = |label: &str, vs: &str, fs: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: crate::render::DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: color,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        GraphPass {
            nodes_pipe: pipe("graph3d nodes", "vs_node", "fs_node"),
            links_pipe: pipe("graph3d links", "vs_link", "fs_link"),
            layout,
            nodes: None,
            links: None,
            bind_group: None,
            node_count: 0,
            link_count: 0,
        }
    }

    /// This frame's nodes and links. Buffers grow by powers of two and are
    /// kept, so a graph that changes a little does not reallocate.
    pub fn set(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        nodes: &[NodeGpu],
        links: &[LinkGpu],
    ) {
        self.node_count = nodes.len() as u32;
        self.link_count = links.len() as u32;
        let grow = |slot: &mut Option<wgpu::Buffer>, need: u64, label: &str| -> bool {
            if slot.as_ref().is_some_and(|b| b.size() >= need) {
                return false;
            }
            let size = need.next_power_of_two().max(4096);
            *slot = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            true
        };
        let nb: &[u8] = bytemuck::cast_slice(nodes);
        let lb: &[u8] = bytemuck::cast_slice(links);
        let a = grow(&mut self.nodes, nb.len() as u64, "graph3d nodes");
        let b = grow(&mut self.links, lb.len() as u64, "graph3d links");
        if a || b || self.bind_group.is_none() {
            let (Some(n), Some(l)) = (&self.nodes, &self.links) else {
                return;
            };
            self.bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("graph3d"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: n.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: l.as_entire_binding(),
                    },
                ],
            }));
        }
        if let Some(buf) = &self.nodes
            && !nb.is_empty()
        {
            queue.write_buffer(buf, 0, nb);
        }
        if let Some(buf) = &self.links
            && !lb.is_empty()
        {
            queue.write_buffer(buf, 0, lb);
        }
    }

    /// Nodes, then links: two draws however big the graph is.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(bg) = &self.bind_group else { return };
        pass.set_bind_group(1, bg, &[]);
        if self.node_count > 0 {
            pass.set_pipeline(&self.nodes_pipe);
            pass.draw(0..NODE_VERTS, 0..self.node_count);
        }
        if self.link_count > 0 {
            pass.set_pipeline(&self.links_pipe);
            pass.draw(0..LINK_SEGS * 6, 0..self.link_count);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_units::Length;
    use ses_view::Projection;

    fn cam() -> Camera {
        let ft = Length::feet;
        Camera::looking_at(
            LVec3::new(ft(0), ft(-40), ft(20)),
            LVec3::ZERO,
            DVec3::Z,
            Projection::Perspective { fov_y: 0.8 },
            (1600.0, 900.0),
        )
    }

    #[test]
    fn gpu_records_are_the_size_the_shader_reads() {
        assert_eq!(std::mem::size_of::<NodeGpu>(), 48);
        assert_eq!(std::mem::size_of::<LinkGpu>(), 80);
    }

    #[test]
    fn a_flow_curve_leaves_and_arrives_heading_along_x() {
        let ft = Length::feet;
        let c = cam();
        let a = LVec3::new(ft(-10), ft(0), ft(0));
        let b = LVec3::new(ft(10), ft(5), ft(8));
        let l = LinkGpu::flow(&c, a, b, 2.0, [1.0; 4]);
        // Handles share their end's y and z: the tangent is pure x.
        assert_eq!(l.c1[1], l.a[1]);
        assert_eq!(l.c1[2], l.a[2]);
        assert_eq!(l.c2[1], l.b[1]);
        assert_eq!(l.c2[2], l.b[2]);
        assert!(l.c1[0] > l.a[0] && l.c2[0] < l.b[0]);
        assert_eq!(l.a[3], 2.0);
    }

    #[test]
    fn five_thousand_nodes_and_twenty_thousand_links_pack_in_a_frame() {
        // The plan's scale test, CPU half: packing must leave room in a
        // 16 ms frame. (The GPU half, two instanced draws, is the reason
        // this pass exists; it is measured on aj's machine, not here.)
        let c = cam();
        let ft = Length::feet;
        let at: Vec<LVec3> = (0..5000)
            .map(|i| LVec3::new(ft(i % 100), ft(i / 100), ft(i % 7)))
            .collect();
        let t = std::time::Instant::now();
        let nodes: Vec<NodeGpu> = at
            .iter()
            .map(|&p| NodeGpu::new(&c, p, Shape::Box, DVec3::new(200.0, 100.0, 50.0), [0.5; 4], false))
            .collect();
        let links: Vec<LinkGpu> = (0..20000)
            .map(|i| LinkGpu::flow(&c, at[i % 5000], at[(i * 7 + 13) % 5000], 1.5, [0.7; 4]))
            .collect();
        let took = t.elapsed();
        assert_eq!(nodes.len(), 5000);
        assert_eq!(links.len(), 20000);
        // Generous for debug builds on a shared CI box.
        assert!(took.as_millis() < 200, "packing took {took:?}");
    }
}
