// The node editor (ADR 0038, G4): rounded boxes and wire pieces on
// stacked planes. Screen px = m * (x, y, depth, 1); the box shader works in
// canvas units on its plane, so corners stay round under the oblique
// stacked view and edges are anti-aliased with fwidth.

struct Eye {
    m0: vec4f,
    m1: vec4f,
    // CSS px width, height; device pixel ratio; unused
    viewport: vec4f,
};

@group(0) @binding(0) var<uniform> eye: Eye;

fn clip(p: vec3f) -> vec4f {
    let q = vec4f(p, 1.0);
    let s = vec2f(dot(eye.m0, q), dot(eye.m1, q));
    let ndc = s / eye.viewport.xy * 2.0 - 1.0;
    return vec4f(ndc.x, -ndc.y, 0.0, 1.0);
}

// --- boxes
struct Box {
    rect: vec4f,
    // depth, radius, stroke px, band
    shape: vec4f,
    fill: vec4f,
    stroke: vec4f,
    band_fill: vec4f,
};

@group(1) @binding(0) var<storage, read> boxes: array<Box>;

struct BoxOut {
    @builtin(position) pos: vec4f,
    @location(0) local: vec2f,
    @location(1) @interpolate(flat) id: u32,
};

const CORNERS = array<vec2f, 6>(
    vec2f(0.0, 0.0), vec2f(1.0, 0.0), vec2f(0.0, 1.0),
    vec2f(0.0, 1.0), vec2f(1.0, 0.0), vec2f(1.0, 1.0),
);

@vertex
fn vs_box(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> BoxOut {
    let b = boxes[ii];
    // Grow by a few screen px so the anti-aliased edge and the stroke fit.
    let zoom = max(length(eye.m0.xy), 1e-4);
    let grow = (b.shape.z + 2.0) / zoom;
    let c = CORNERS[vi];
    let p = b.rect.xy - vec2f(grow) + c * (b.rect.zw + vec2f(2.0 * grow));
    var o: BoxOut;
    o.pos = clip(vec3f(p, b.shape.x));
    o.local = p;
    o.id = ii;
    return o;
}

fn rounded(p: vec2f, half: vec2f, r: f32) -> f32 {
    let q = abs(p) - half + vec2f(r);
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs_box(i: BoxOut) -> @location(0) vec4f {
    let b = boxes[i.id];
    let half = b.rect.zw * 0.5;
    let centre = b.rect.xy + half;
    let r = min(b.shape.y, min(half.x, half.y));
    let d = rounded(i.local - centre, half, r);
    // Canvas units per screen px here.
    let unit = max(fwidth(d), 1e-5);
    let inside = clamp(0.5 - d / unit, 0.0, 1.0);
    var color = b.fill;
    if (b.shape.w > 0.0 && i.local.y < b.rect.y + b.shape.w) {
        color = b.band_fill;
    }
    let sw = b.shape.z * unit;
    if (sw > 0.0) {
        let edge = clamp(0.5 - (abs(d + sw * 0.5) - sw * 0.5) / unit, 0.0, 1.0);
        color = mix(color, b.stroke, edge * b.stroke.a);
    }
    return vec4f(color.rgb, color.a * inside);
}

// --- segments
struct Seg {
    // xyz canvas + depth; w = width in CSS px
    a: vec4f,
    b: vec4f,
    color: vec4f,
};

@group(1) @binding(0) var<storage, read> segs: array<Seg>;

struct SegOut {
    @builtin(position) pos: vec4f,
    @location(0) color: vec4f,
    // px from the centre line, and the half width with its soft px
    @location(1) across: vec2f,
};

@vertex
fn vs_seg(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> SegOut {
    let s = segs[ii];
    let ca = clip(s.a.xyz);
    let cb = clip(s.b.xyz);
    let vp = eye.viewport.xy;
    let sa = ca.xy * 0.5 * vp;
    let sb = cb.xy * 0.5 * vp;
    var d = sb - sa;
    if (length(d) < 1e-4) {
        d = vec2f(1.0, 0.0);
    }
    // Half width plus one px for the soft edge; joints overlap by half a
    // width so a curve made of pieces has no gaps.
    let hw = s.a.w * 0.5 + 1.0;
    let t = normalize(d);
    let n = vec2f(-t.y, t.x) * hw;
    let corner = array<vec2f, 6>(
        vec2f(0.0, -1.0), vec2f(0.0, 1.0), vec2f(1.0, -1.0),
        vec2f(1.0, -1.0), vec2f(0.0, 1.0), vec2f(1.0, 1.0),
    )[vi];
    let base = select(sa - t * s.a.w * 0.5, sb + t * s.a.w * 0.5, corner.x > 0.5);
    let p = base + n * corner.y;
    var o: SegOut;
    o.pos = vec4f(p / (0.5 * vp), 0.0, 1.0);
    o.color = s.color;
    o.across = vec2f(corner.y * hw, hw);
    return o;
}

@fragment
fn fs_seg(i: SegOut) -> @location(0) vec4f {
    // Soft last pixel on each side.
    let edge = clamp(i.across.y - abs(i.across.x), 0.0, 1.0);
    return vec4f(i.color.rgb, i.color.a * edge);
}
