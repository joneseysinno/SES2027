//! Parts on the GPU: a scene's pieces packed once into storage buffers,
//! and per frame the drawn nodes as instances placed relative to the eye.

use bytemuck::{Pod, Zeroable};
use glam::{DMat3, DVec3};
use ses_view::scene::{Prim, Scene, Tone};
use ses_view::{Camera, MM_PER_Q};

/// One drawn node (`struct Inst` in parts.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct InstGpu {
    pub c0: [f32; 4],
    pub c1: [f32; 4],
    pub c2: [f32; 4],
    pub pos: [f32; 4],
    pub lo: [f32; 4],
    pub hi: [f32; 4],
    pub color: [f32; 4],
    pub info: [u32; 4],
}

/// One piece (`struct Piece` in parts.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct PieceGpu {
    pub info: [u32; 4],
    pub info2: [u32; 4],
    pub c0: [f32; 4],
    pub c1: [f32; 4],
    pub c2: [f32; 4],
    pub pos: [f32; 4],
    pub p: [f32; 4],
}

/// A scene packed for the GPU: built once per scene.
#[derive(Clone, Debug, Default)]
pub struct ScenePack {
    pub pieces: Vec<PieceGpu>,
    pub data: Vec<[f32; 4]>,
    /// Per node: first piece, piece count, own bounds lo/hi (mm).
    pub nodes: Vec<(u32, u32, [f32; 3], [f32; 3])>,
}

/// Colours per kind of material, straight RGB.
pub fn tone_color(t: Tone) -> [f32; 4] {
    match t {
        Tone::Concrete => [0.62, 0.62, 0.60, 1.0],
        Tone::Wood => [0.80, 0.62, 0.38, 1.0],
        Tone::Steel => [0.55, 0.62, 0.72, 1.0],
        Tone::Weld => [0.92, 0.48, 0.20, 1.0],
        Tone::Sheathing => [0.74, 0.66, 0.48, 1.0],
        Tone::Finish => [0.86, 0.86, 0.82, 1.0],
        Tone::Wall => [0.82, 0.80, 0.74, 1.0],
        Tone::Roof => [0.52, 0.40, 0.36, 1.0],
        Tone::Other => [0.70, 0.72, 0.76, 1.0],
    }
}

fn mm(q: f64) -> f32 {
    (q * MM_PER_Q) as f32
}

fn axes(rot: glam::DQuat) -> [[f32; 4]; 3] {
    let m = DMat3::from_quat(rot);
    let col = |v: DVec3| [v.x as f32, v.y as f32, v.z as f32, 0.0];
    [col(m.x_axis), col(m.y_axis), col(m.z_axis)]
}

impl ScenePack {
    pub fn new(scene: &Scene) -> ScenePack {
        let mut pack = ScenePack::default();
        for node in &scene.nodes {
            let first = pack.pieces.len() as u32;
            for piece in &node.pieces {
                let [c0, c1, c2] = axes(piece.at.rot);
                let pos = piece.at.pos.q();
                let round = mm(piece.round.quanta() as f64);
                let q = |l: ses_units::Length| mm(l.quanta() as f64);
                let (kind, p, verts, holes) = match &piece.prim {
                    Prim::Box { half } => (
                        0,
                        [q(half[0]), q(half[1]), q(half[2]), round],
                        vec![],
                        vec![],
                    ),
                    Prim::Cylinder { r, h } => (1, [q(*r), q(*h), 0.0, round], vec![], vec![]),
                    Prim::Sphere { r } => (2, [q(*r), 0.0, 0.0, round], vec![], vec![]),
                    Prim::Extrusion {
                        outer,
                        holes,
                        depth,
                    } => (
                        3,
                        [q(*depth), 0.0, 0.0, round],
                        outer.iter().map(|v| [q(v[0]), q(v[1]), 0.0, 0.0]).collect(),
                        holes
                            .iter()
                            .map(|(c, r)| [q(c[0]), q(c[1]), q(*r), 0.0])
                            .collect::<Vec<_>>(),
                    ),
                };
                let vstart = pack.data.len() as u32;
                pack.data.extend(&verts);
                let hstart = pack.data.len() as u32;
                pack.data.extend(&holes);
                pack.pieces.push(PieceGpu {
                    info: [kind, u32::from(piece.cut), vstart, verts.len() as u32],
                    info2: [hstart, holes.len() as u32, 0, 0],
                    c0,
                    c1,
                    c2,
                    pos: [mm(pos.x), mm(pos.y), mm(pos.z), 0.0],
                    p,
                });
            }
            let (lo, hi) = node
                .bounds()
                .map(|(lo, hi)| {
                    (
                        [mm(lo.x), mm(lo.y), mm(lo.z)],
                        [mm(hi.x), mm(hi.y), mm(hi.z)],
                    )
                })
                .unwrap_or(([0.0; 3], [0.0; 3]));
            pack.nodes.push((first, node.pieces.len() as u32, lo, hi));
        }
        if pack.data.is_empty() {
            // Storage buffers may not be empty.
            pack.data.push([0.0; 4]);
        }
        pack
    }

    /// The instances for the drawn nodes this frame (eye-relative).
    pub fn instances(
        &self,
        scene: &Scene,
        cam: &Camera,
        drawn: &[usize],
        picked: Option<usize>,
    ) -> Vec<InstGpu> {
        drawn
            .iter()
            .filter(|&&i| self.nodes[i].1 > 0)
            .map(|&i| {
                let node = &scene.nodes[i];
                let (first, count, lo, hi) = self.nodes[i];
                let [c0, c1, c2] = axes(node.frame.rot);
                let pos = node.frame.pos.rte_mm(cam.eye);
                InstGpu {
                    c0,
                    c1,
                    c2,
                    pos: [pos.x, pos.y, pos.z, 0.0],
                    lo: [lo[0], lo[1], lo[2], 0.0],
                    hi: [hi[0], hi[1], hi[2], 0.0],
                    color: tone_color(node.tone),
                    info: [
                        first,
                        count,
                        u32::from(picked.is_some_and(|p| under(scene, i, p))),
                        i as u32,
                    ],
                }
            })
            .collect()
    }
}

/// Is node `i` the node `top`, or inside it? (A picked group lights up
/// all its parts.)
fn under(scene: &Scene, i: usize, top: usize) -> bool {
    let mut at = Some(i);
    for _ in 0..=scene.nodes.len() {
        match at {
            Some(k) if k == top => return true,
            Some(k) => {
                at = scene
                    .nodes
                    .get(k)
                    .and_then(|n| n.parent)
                    .map(|p| p as usize)
            }
            None => return false,
        }
    }
    false
}

/// The parts pipeline and its buffers.
pub struct PartsPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    pieces: Option<wgpu::Buffer>,
    data: Option<wgpu::Buffer>,
    insts: Option<wgpu::Buffer>,
    bind_group: Option<wgpu::BindGroup>,
    count: u32,
}

impl PartsPass {
    pub fn new(
        device: &wgpu::Device,
        frame_layout: &wgpu::BindGroupLayout,
        color: wgpu::TextureFormat,
    ) -> PartsPass {
        let source = format!(
            "{}\n{}",
            include_str!("frame.wgsl"),
            include_str!("parts.wgsl")
        );
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("parts.wgsl"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let storage = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("parts"),
            entries: &[storage(0), storage(1), storage(2)],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("parts"),
            bind_group_layouts: &[Some(frame_layout), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("parts"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            // Both sides: the camera may sit inside a node's bounds.
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: crate::render::DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Greater),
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
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        PartsPass {
            pipeline,
            layout,
            pieces: None,
            data: None,
            insts: None,
            bind_group: None,
            count: 0,
        }
    }

    fn storage(device: &wgpu::Device, label: &str, bytes: &[u8]) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: (bytes.len() as u64).max(16).next_multiple_of(16),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Upload a scene's pieces (once per scene).
    pub fn set_scene(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, pack: &ScenePack) {
        let pieces: &[u8] = if pack.pieces.is_empty() {
            &[0u8; std::mem::size_of::<PieceGpu>()]
        } else {
            bytemuck::cast_slice(&pack.pieces)
        };
        let data: &[u8] = bytemuck::cast_slice(&pack.data);
        let pb = Self::storage(device, "pieces", pieces);
        queue.write_buffer(&pb, 0, pieces);
        let db = Self::storage(device, "data", data);
        queue.write_buffer(&db, 0, data);
        self.pieces = Some(pb);
        self.data = Some(db);
        self.insts = None;
        self.bind_group = None;
        self.count = 0;
    }

    /// Upload this frame's instances.
    pub fn set_instances(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, insts: &[InstGpu]) {
        let (Some(pieces), Some(data)) = (&self.pieces, &self.data) else {
            return;
        };
        let bytes: &[u8] = bytemuck::cast_slice(insts);
        let need = (bytes.len() as u64).max(16);
        let grow = self.insts.as_ref().is_none_or(|b| b.size() < need);
        if grow {
            let size = need
                .next_power_of_two()
                .max(std::mem::size_of::<InstGpu>() as u64 * 64);
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("instances"),
                size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("parts"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: pieces.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: data.as_entire_binding(),
                    },
                ],
            }));
            self.insts = Some(buf);
        }
        if let Some(buf) = &self.insts
            && !bytes.is_empty()
        {
            queue.write_buffer(buf, 0, bytes);
        }
        self.count = insts.len() as u32;
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(bg) = &self.bind_group else { return };
        if self.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(1, bg, &[]);
        pass.draw(0..36, 0..self.count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_match_the_shader_layout() {
        assert_eq!(std::mem::size_of::<InstGpu>(), 8 * 16);
        assert_eq!(std::mem::size_of::<PieceGpu>(), 7 * 16);
    }
}
