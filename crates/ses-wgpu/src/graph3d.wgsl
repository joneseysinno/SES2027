// The 3D graph editor's pass (ADR 0111): nodes and links in two draws.
//
// Nodes: one instance each, a box, a sphere or a hex prism, placed
// relative to the eye, lit by a light that rides with the camera, depth
// tested. Spheres are drawn as a camera-facing square that traces its own
// ray, so a sphere is round at any zoom with six vertices.
//
// Links: one instance per curve, a cubic Bezier cut into SEGS pieces, each
// a screen-space quad a few pixels wide. Unlike a tool's lines, links are
// depth tested, so a node in front hides the link behind it.
//
// `struct Frame` and binding `f` come from frame.wgsl, prepended.

struct Node {
    // xyz eye-relative centre mm; w = shape (0 box, 1 sphere, 2 hex prism)
    c: vec4f,
    // xyz half size mm (sphere: x = radius); w = rim (0 none, 1 picked)
    h: vec4f,
    color: vec4f,
};

struct Link {
    // xyz eye-relative mm; a.w = width CSS px
    a: vec4f,
    c1: vec4f,
    c2: vec4f,
    b: vec4f,
    color: vec4f,
};

@group(1) @binding(0) var<storage, read> nodes: array<Node>;
@group(1) @binding(1) var<storage, read> links: array<Link>;

const SEGS: u32 = 16u;

// ---- nodes ----------------------------------------------------------------

struct NOut {
    @builtin(position) pos: vec4f,
    @location(0) color: vec4f,
    @location(1) n: vec3f,
    // eye-relative position of this corner (sphere: point on its square)
    @location(2) p: vec3f,
    @location(3) @interpolate(flat) node: u32,
    @location(4) @interpolate(flat) shape: u32,
};

const BOX_C = array<vec3f, 8>(
    vec3f(-1.0, -1.0, -1.0), vec3f(1.0, -1.0, -1.0), vec3f(-1.0, 1.0, -1.0), vec3f(1.0, 1.0, -1.0),
    vec3f(-1.0, -1.0, 1.0), vec3f(1.0, -1.0, 1.0), vec3f(-1.0, 1.0, 1.0), vec3f(1.0, 1.0, 1.0),
);
const BOX_I = array<u32, 36>(
    0u, 2u, 1u, 1u, 2u, 3u,  4u, 5u, 6u, 5u, 7u, 6u,
    0u, 1u, 4u, 1u, 5u, 4u,  2u, 6u, 3u, 3u, 6u, 7u,
    0u, 4u, 2u, 2u, 4u, 6u,  1u, 3u, 5u, 3u, 7u, 5u,
);
const BOX_N = array<vec3f, 6>(
    vec3f(0.0, 0.0, -1.0), vec3f(0.0, 0.0, 1.0), vec3f(0.0, -1.0, 0.0),
    vec3f(0.0, 1.0, 0.0), vec3f(-1.0, 0.0, 0.0), vec3f(1.0, 0.0, 0.0),
);

fn hidden() -> NOut {
    var o: NOut;
    o.pos = vec4f(2.0, 2.0, 2.0, 1.0);
    return o;
}

fn hex(k: u32) -> vec2f {
    let a = f32(k % 6u) * 1.0471975512;
    return vec2f(cos(a), sin(a));
}

@vertex
fn vs_node(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> NOut {
    let nd = nodes[ii];
    let shape = u32(nd.c.w + 0.5);
    var local: vec3f;
    var n: vec3f;
    if (shape == 0u) {
        if (vi >= 36u) { return hidden(); }
        local = BOX_C[BOX_I[vi]];
        n = BOX_N[vi / 6u];
    } else if (shape == 1u) {
        if (vi >= 6u) { return hidden(); }
        // A square facing the camera, a little wider than the sphere so
        // its outline is never clipped in perspective.
        let q = array<vec2f, 6>(
            vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0),
            vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
        )[vi];
        let r = nd.h.x * 1.25;
        let p = nd.c.xyz + (f.right.xyz * q.x + f.up.xyz * q.y) * r - f.fwd.xyz * nd.h.x;
        var o: NOut;
        o.pos = f.view_proj * vec4f(p, 1.0);
        o.color = nd.color;
        o.n = -f.fwd.xyz;
        o.p = p;
        o.node = ii;
        o.shape = 1u;
        return o;
    } else {
        // Hex prism standing on z: 6 sides (36), then two caps (36).
        if (vi < 36u) {
            let side = vi / 6u;
            let k = array<u32, 6>(0u, 1u, 0u, 0u, 1u, 1u)[vi % 6u];
            let up = array<f32, 6>(-1.0, -1.0, 1.0, 1.0, -1.0, 1.0)[vi % 6u];
            let c = hex(side + k);
            local = vec3f(c, up);
            let m = hex(side) + hex(side + 1u);
            n = normalize(vec3f(m, 0.0));
        } else {
            let t = vi - 36u;
            let cap = t / 18u;
            let tri = (t % 18u) / 3u;
            let corner = t % 3u;
            let z = select(-1.0, 1.0, cap == 1u);
            var c = vec2f(0.0, 0.0);
            if (corner == 1u) { c = hex(tri + select(1u, 0u, cap == 1u)); }
            if (corner == 2u) { c = hex(tri + select(0u, 1u, cap == 1u)); }
            local = vec3f(c, z);
            n = vec3f(0.0, 0.0, z);
        }
    }
    let p = nd.c.xyz + local * nd.h.xyz;
    var o: NOut;
    o.pos = f.view_proj * vec4f(p, 1.0);
    o.color = nd.color;
    o.n = n;
    o.p = p;
    o.node = ii;
    o.shape = shape;
    return o;
}

struct NFrag {
    @location(0) color: vec4f,
    @builtin(frag_depth) depth: f32,
};

fn shade(base: vec4f, n: vec3f) -> vec4f {
    // A headlight a little above and to the left of the camera.
    let l = normalize(-f.fwd.xyz + f.up.xyz * 0.6 - f.right.xyz * 0.3);
    let k = 0.45 + 0.55 * max(dot(normalize(n), l), 0.0);
    return vec4f(base.rgb * k, base.a);
}

@fragment
fn fs_node(i: NOut) -> NFrag {
    let nd = nodes[i.node];
    var o: NFrag;
    if (i.shape == 1u) {
        // Trace the ray through this pixel against the sphere.
        let ortho = f.fwd.w > 0.5;
        let dir = select(normalize(i.p), f.fwd.xyz, ortho);
        let origin = select(vec3f(0.0), i.p - f.fwd.xyz * nd.h.x * 4.0, ortho);
        let oc = origin - nd.c.xyz;
        let b = dot(oc, dir);
        let c = dot(oc, oc) - nd.h.x * nd.h.x;
        let disc = b * b - c;
        if (disc < 0.0) { discard; }
        let t = -b - sqrt(disc);
        let hit = origin + dir * t;
        let clip = f.view_proj * vec4f(hit, 1.0);
        let n = (hit - nd.c.xyz) / nd.h.x;
        var col = shade(i.color, n);
        // A rim when picked: the outer edge as seen from the eye.
        if (nd.h.w > 0.5 && dot(n, -dir) < 0.35) {
            col = vec4f(1.0, 0.85, 0.3, 1.0);
        }
        o.color = col;
        o.depth = clip.z / clip.w;
        return o;
    }
    var col = shade(i.color, i.n);
    if (nd.h.w > 0.5) {
        // Picked: lighten toward the edges of each face.
        let rel = abs((i.p - nd.c.xyz) / max(nd.h.xyz, vec3f(1e-3)));
        let m = max(max(rel.x * (1.0 - abs(i.n.x)), rel.y * (1.0 - abs(i.n.y))), rel.z * (1.0 - abs(i.n.z)));
        if (m > 0.86) {
            col = vec4f(1.0, 0.85, 0.3, 1.0);
        }
    }
    o.color = col;
    o.depth = i.pos.z;
    return o;
}

// ---- links ----------------------------------------------------------------

struct LOut {
    @builtin(position) pos: vec4f,
    @location(0) color: vec4f,
};

fn bez(l: Link, t: f32) -> vec3f {
    let s = 1.0 - t;
    return l.a.xyz * (s * s * s) + l.c1.xyz * (3.0 * s * s * t)
        + l.c2.xyz * (3.0 * s * t * t) + l.b.xyz * (t * t * t);
}

@vertex
fn vs_link(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> LOut {
    let l = links[ii];
    var o: LOut;
    o.color = l.color;
    let seg = vi / 6u;
    let corner = array<vec2f, 6>(
        vec2f(0.0, -1.0), vec2f(0.0, 1.0), vec2f(1.0, -1.0),
        vec2f(1.0, -1.0), vec2f(0.0, 1.0), vec2f(1.0, 1.0),
    )[vi % 6u];
    let t0 = f32(seg) / f32(SEGS);
    let t1 = f32(seg + 1u) / f32(SEGS);
    let ca = f.view_proj * vec4f(bez(l, t0), 1.0);
    let cb = f.view_proj * vec4f(bez(l, t1), 1.0);
    if (ca.w <= 0.0 || cb.w <= 0.0) {
        o.pos = vec4f(2.0, 2.0, 2.0, 1.0);
        return o;
    }
    let vp = f.viewport.xy;
    let sa = ca.xy / ca.w * 0.5 * vp;
    let sb = cb.xy / cb.w * 0.5 * vp;
    var d = sb - sa;
    if (length(d) < 1e-4) { d = vec2f(1.0, 0.0); }
    let n = normalize(vec2f(-d.y, d.x)) * l.a.w * f.cursor.w * 0.5;
    let base = select(ca, cb, corner.x > 0.5);
    // Widen a little past each end so pieces meet without gaps.
    let along = normalize(d) * f.cursor.w * 0.5 * (corner.x * 2.0 - 1.0);
    let off = (n * corner.y + along) / (0.5 * vp) * base.w;
    o.pos = vec4f(base.xy + off, base.z, base.w);
    return o;
}

@fragment
fn fs_link(i: LOut) -> @location(0) vec4f {
    return i.color;
}
