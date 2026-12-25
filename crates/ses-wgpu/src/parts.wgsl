// Parts, drawn from their fields (ADR 0026).
//
// Each drawn node is one instance of a box: its own bounds, turned and
// placed relative to the eye. The box's back faces are rasterised (so the
// camera can sit inside it) and each pixel marches its ray through the
// node's field: the same pieces (boxes, cylinders, spheres, extruded
// profiles with holes; added or cut) the CPU picks with. No mesh is ever
// made. Depth is written from the hit, so parts and the grid hide each
// other correctly.
//
// `struct Frame` and binding `f` come from frame.wgsl, prepended.

struct Inst {
    // Node axes (columns of its rotation), eye-relative position mm.
    c0: vec4f,
    c1: vec4f,
    c2: vec4f,
    pos: vec4f,
    // Own bounds in the node frame, mm.
    lo: vec4f,
    hi: vec4f,
    color: vec4f,
    // first piece, piece count, flags (1 = picked, 2 = lit), node index
    info: vec4u,
};

// A step of a system being followed.
const GOLD: vec3f = vec3f(0.96, 0.66, 0.16);

struct Piece {
    // kind (0 box, 1 cylinder, 2 sphere, 3 extrusion, 4 section), cut, first vertex, vertex count
    info: vec4u,
    // first hole, hole count
    info2: vec4u,
    // Piece axes in the node frame, and its position, mm.
    c0: vec4f,
    c1: vec4f,
    c2: vec4f,
    pos: vec4f,
    // box: half x, y, z; cylinder: r, h; sphere: r; extrusion, section: depth. w = round.
    p: vec4f,
};

@group(1) @binding(0) var<storage, read> insts: array<Inst>;
@group(1) @binding(1) var<storage, read> pieces: array<Piece>;
// Extrusion vertices (x, y) and holes (cx, cy, r); sections: half size,
// corner radius, mirror; pocket centre and half size; pocket radius. mm.
@group(1) @binding(2) var<storage, read> data: array<vec4f>;

const CORNERS = array<vec3f, 8>(
    vec3f(0.0, 0.0, 0.0), vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0), vec3f(1.0, 1.0, 0.0),
    vec3f(0.0, 0.0, 1.0), vec3f(1.0, 0.0, 1.0), vec3f(0.0, 1.0, 1.0), vec3f(1.0, 1.0, 1.0),
);
const INDEX = array<u32, 36>(
    0u, 2u, 1u, 1u, 2u, 3u,  4u, 5u, 6u, 5u, 7u, 6u,
    0u, 1u, 4u, 1u, 5u, 4u,  2u, 6u, 3u, 3u, 6u, 7u,
    0u, 4u, 2u, 2u, 4u, 6u,  1u, 3u, 5u, 3u, 7u, 5u,
);

struct VsOut {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(flat) inst: u32,
};

// Bounds grow a little so a face lying on the box still marches.
const PAD = 0.5;

@vertex
fn vs(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> VsOut {
    let n = insts[i];
    let c = CORNERS[INDEX[v]];
    let local = mix(n.lo.xyz - PAD - n.lo.w, n.hi.xyz + PAD + n.lo.w, c);
    let rel = n.c0.xyz * local.x + n.c1.xyz * local.y + n.c2.xyz * local.z + n.pos.xyz;
    var out: VsOut;
    out.pos = f.view_proj * vec4f(rel, 1.0);
    out.inst = i;
    return out;
}

fn sd_polygon(q: vec2f, start: u32, count: u32) -> f32 {
    var d = dot(q - data[start].xy, q - data[start].xy);
    var s = 1.0;
    var j = start + count - 1u;
    for (var k = start; k < start + count; k++) {
        let vi = data[k].xy;
        let vj = data[j].xy;
        let e = vj - vi;
        let w = q - vi;
        let b = w - e * clamp(dot(w, e) / max(dot(e, e), 1e-12), 0.0, 1.0);
        d = min(d, dot(b, b));
        let c1 = q.y >= vi.y;
        let c2 = q.y < vj.y;
        let c3 = e.x * w.y > e.y * w.x;
        if ((c1 && c2 && c3) || (!c1 && !c2 && !c3)) {
            s = -s;
        }
        j = k;
    }
    return s * sqrt(d);
}

fn sd_round_box(q: vec2f, half: vec2f, r: f32) -> f32 {
    let w = abs(q) - half + r;
    return length(max(w, vec2f(0.0))) + min(max(w.x, w.y), 0.0) - r;
}

// One rounded box less one rounded pocket (`Section2` in ses-view).
fn sd_section(q: vec2f, start: u32, count: u32) -> f32 {
    let o = data[start];
    var d = sd_round_box(q, o.xy, o.z);
    if (count > 1u) {
        let pk = data[start + 1u];
        let at = vec2f(select(q.x, abs(q.x), o.w > 0.5), q.y);
        d = max(d, -sd_round_box(at - pk.xy, pk.zw, data[start + 2u].x));
    }
    return d;
}

// A 2D distance extruded from z = 0 to h.
fn extrude(d2: f32, z: f32, h: f32) -> f32 {
    let w = vec2f(d2, abs(z - h * 0.5) - h * 0.5);
    return min(max(w.x, w.y), 0.0) + length(max(w, vec2f(0.0)));
}

fn sd_piece(pc: Piece, p: vec3f) -> f32 {
    let r = p - pc.pos.xyz;
    let q = vec3f(dot(pc.c0.xyz, r), dot(pc.c1.xyz, r), dot(pc.c2.xyz, r));
    var d = 0.0;
    switch pc.info.x {
        case 0u: {
            let b = abs(q) - pc.p.xyz;
            d = length(max(b, vec3f(0.0))) + min(max(b.x, max(b.y, b.z)), 0.0);
        }
        case 1u: {
            d = extrude(length(q.xy) - pc.p.x, q.z, pc.p.y);
        }
        case 2u: {
            d = length(q) - pc.p.x;
        }
        case 4u: {
            d = extrude(sd_section(q.xy, pc.info.z, pc.info.w), q.z, pc.p.x);
        }
        default: {
            var d2 = sd_polygon(q.xy, pc.info.z, pc.info.w);
            for (var k = pc.info2.x; k < pc.info2.x + pc.info2.y; k++) {
                let h = data[k];
                d2 = max(d2, -(length(q.xy - h.xy) - h.z));
            }
            d = extrude(d2, q.z, pc.p.x);
        }
    }
    return d - pc.p.w;
}

fn sd_node(n: Inst, p: vec3f) -> f32 {
    var add = 1e30;
    var cut = 1e30;
    for (var k = n.info.x; k < n.info.x + n.info.y; k++) {
        let pc = pieces[k];
        let d = sd_piece(pc, p);
        if (pc.info.y == 1u) {
            cut = min(cut, d);
        } else {
            add = min(add, d);
        }
    }
    return max(add, -cut);
}

struct FsOut {
    @location(0) color: vec4f,
    @builtin(frag_depth) depth: f32,
};

@fragment
fn fs(in: VsOut) -> FsOut {
    let n = insts[in.inst];
    let ndc = vec2f(
        in.pos.x / f.viewport.x * 2.0 - 1.0,
        1.0 - in.pos.y / f.viewport.y * 2.0,
    );
    let ortho = f.fwd.w > 0.5;
    let side = f.right.xyz * (ndc.x * f.right.w * f.up.w) + f.up.xyz * (ndc.y * f.right.w);
    let o = select(vec3f(0.0), side, ortho);
    let d = select(normalize(f.fwd.xyz + side), f.fwd.xyz, ortho);

    // Into the node's frame.
    let ro = o - n.pos.xyz;
    let ol = vec3f(dot(n.c0.xyz, ro), dot(n.c1.xyz, ro), dot(n.c2.xyz, ro));
    let dl = vec3f(dot(n.c0.xyz, d), dot(n.c1.xyz, d), dot(n.c2.xyz, d));

    // Where the ray is inside the bounds.
    let inv = 1.0 / select(dl, vec3f(1e-12), abs(dl) < vec3f(1e-12));
    let ta = (n.lo.xyz - PAD - ol) * inv;
    let tb = (n.hi.xyz + PAD - ol) * inv;
    let tmin = min(ta, tb);
    let tmax = max(ta, tb);
    var t = max(max(tmin.x, tmin.y), tmin.z);
    let t_end = min(min(tmax.x, tmax.y), tmax.z);
    if (!ortho) {
        t = max(t, 1.0);
    }

    // How big a pixel is at distance t, mm.
    let px_at_1 = 2.0 * f.right.w / f.viewport.y;
    var hit = false;
    for (var i = 0; i < 160; i++) {
        let dist = sd_node(n, ol + dl * t);
        let eps = max(select(t * px_at_1, px_at_1, ortho) * 0.4, 1e-3);
        if (dist < eps) {
            hit = true;
            break;
        }
        t += dist;
        if (t > t_end) {
            break;
        }
    }
    if (!hit) {
        discard;
    }

    let pl = ol + dl * t;
    // Surface direction from the field (tetrahedron of four samples).
    let h = max(select(t * px_at_1, px_at_1, ortho) * 0.25, 1e-3);
    let k0 = vec3f(1.0, -1.0, -1.0);
    let k1 = vec3f(-1.0, -1.0, 1.0);
    let k2 = vec3f(-1.0, 1.0, -1.0);
    let k3 = vec3f(1.0, 1.0, 1.0);
    let gl = k0 * sd_node(n, pl + k0 * h) + k1 * sd_node(n, pl + k1 * h)
        + k2 * sd_node(n, pl + k2 * h) + k3 * sd_node(n, pl + k3 * h);
    let nl = normalize(gl + vec3f(1e-9));
    let nw = normalize(n.c0.xyz * nl.x + n.c1.xyz * nl.y + n.c2.xyz * nl.z);

    // Headlight plus a little sky, edges darkened so parts read as drawn.
    let facing = abs(dot(nw, -d));
    let sky = 0.5 + 0.5 * dot(nw, normalize(f.up.xyz + f.fwd.xyz * -0.3));
    var c = n.color.rgb * (0.30 + 0.55 * facing + 0.15 * sky);
    c *= 1.0 - 0.45 * pow(1.0 - facing, 4.0);
    if ((n.info.z & 2u) != 0u) {
        c = mix(c, GOLD * (0.35 + 0.65 * facing), 0.75);
    }
    if ((n.info.z & 1u) != 0u) {
        c = mix(c, f.zero_color.rgb, 0.45);
    }

    var out: FsOut;
    out.color = vec4f(c, 1.0);
    let p = o + d * t;
    let clip = f.view_proj * vec4f(p, 1.0);
    out.depth = clamp(clip.z / clip.w, 0.0, 1.0);
    return out;
}

// ---------------------------------------------------------------------------
// The nodes view (aj 2026-12-14): a node's boundary as glass.
//
// Same instance box and the same field as a part, grown by `lo.w` mm, so
// the boundary sits just outside what it holds. The ray marches on the
// distance's size, so from inside a boundary (the camera in the building's
// shell) it finds the far side instead of filling the screen. Colour is
// mostly rim: faces seen edge-on glow, faces seen flat are nearly clear,
// so nested boundaries read as outlines you look through. `hi.w` is the
// boundary's base opacity, `color.w` how strongly its edges glow. Depth is
// tested, never written.

fn sd_hull(n: Inst, p: vec3f) -> f32 {
    return sd_node(n, p) - n.lo.w;
}

@fragment
fn fs_hull(in: VsOut) -> FsOut {
    let n = insts[in.inst];
    let ndc = vec2f(
        in.pos.x / f.viewport.x * 2.0 - 1.0,
        1.0 - in.pos.y / f.viewport.y * 2.0,
    );
    let ortho = f.fwd.w > 0.5;
    let side = f.right.xyz * (ndc.x * f.right.w * f.up.w) + f.up.xyz * (ndc.y * f.right.w);
    let o = select(vec3f(0.0), side, ortho);
    let d = select(normalize(f.fwd.xyz + side), f.fwd.xyz, ortho);
    let ro = o - n.pos.xyz;
    let ol = vec3f(dot(n.c0.xyz, ro), dot(n.c1.xyz, ro), dot(n.c2.xyz, ro));
    let dl = vec3f(dot(n.c0.xyz, d), dot(n.c1.xyz, d), dot(n.c2.xyz, d));
    let grow = n.lo.w + PAD;
    let inv = 1.0 / select(dl, vec3f(1e-12), abs(dl) < vec3f(1e-12));
    let ta = (n.lo.xyz - grow - ol) * inv;
    let tb = (n.hi.xyz + grow - ol) * inv;
    let tmin = min(ta, tb);
    let tmax = max(ta, tb);
    var t = max(max(tmin.x, tmin.y), tmin.z);
    let t_end = min(min(tmax.x, tmax.y), tmax.z);
    if (!ortho) {
        t = max(t, 1.0);
    }
    let px_at_1 = 2.0 * f.right.w / f.viewport.y;
    var hit = false;
    for (var i = 0; i < 128; i++) {
        let dist = abs(sd_hull(n, ol + dl * t));
        let eps = max(select(t * px_at_1, px_at_1, ortho) * 0.5, 1e-3);
        if (dist < eps) {
            hit = true;
            break;
        }
        t += max(dist, eps * 0.5);
        if (t > t_end) {
            break;
        }
    }
    if (!hit) {
        discard;
    }
    let pl = ol + dl * t;
    let h = max(select(t * px_at_1, px_at_1, ortho) * 0.25, 1e-3);
    let k0 = vec3f(1.0, -1.0, -1.0);
    let k1 = vec3f(-1.0, -1.0, 1.0);
    let k2 = vec3f(-1.0, 1.0, -1.0);
    let k3 = vec3f(1.0, 1.0, 1.0);
    let gl = k0 * sd_hull(n, pl + k0 * h) + k1 * sd_hull(n, pl + k1 * h)
        + k2 * sd_hull(n, pl + k2 * h) + k3 * sd_hull(n, pl + k3 * h);
    let nl = normalize(gl + vec3f(1e-9));
    let nw = normalize(n.c0.xyz * nl.x + n.c1.xyz * nl.y + n.c2.xyz * nl.z);
    let facing = abs(dot(nw, -d));
    let rim = pow(1.0 - facing, 2.5);
    var c = mix(n.color.rgb, vec3f(1.0), 0.25 + 0.35 * rim);
    var a = n.hi.w + (1.0 - n.hi.w) * 0.55 * n.color.w * rim;
    if ((n.info.z & 2u) != 0u) {
        c = mix(c, GOLD, 0.8);
        a = min(1.0, a * 2.2 + 0.12);
    }
    if ((n.info.z & 1u) != 0u) {
        c = mix(c, f.zero_color.rgb, 0.5);
        a = min(1.0, a * 1.8 + 0.08);
    }
    var out: FsOut;
    out.color = vec4f(c, a);
    let p = o + d * t;
    let clip = f.view_proj * vec4f(p, 1.0);
    out.depth = clamp(clip.z / clip.w, 0.0, 1.0);
    return out;
}
