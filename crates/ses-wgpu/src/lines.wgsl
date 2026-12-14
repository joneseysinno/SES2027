// Lines over the scene (ADR 0027): a tool's sketch, rubber bands, the
// snap cross. Each line is one instance of a screen-space quad between its
// two eye-relative ends, a few pixels wide, drawn on top of everything.
//
// `struct Frame` and binding `f` come from frame.wgsl, prepended.

struct Line {
    // xyz eye-relative mm; w = width in CSS px
    a: vec4f,
    b: vec4f,
    color: vec4f,
};

@group(1) @binding(0) var<storage, read> lines: array<Line>;

struct Out {
    @builtin(position) pos: vec4f,
    @location(0) color: vec4f,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> Out {
    let l = lines[ii];
    var o: Out;
    o.color = l.color;
    let ca = f.view_proj * vec4f(l.a.xyz, 1.0);
    let cb = f.view_proj * vec4f(l.b.xyz, 1.0);
    // An end behind the eye: drop the line (tools draw near the plane).
    if (ca.w <= 0.0 || cb.w <= 0.0) {
        o.pos = vec4f(2.0, 2.0, 2.0, 1.0);
        return o;
    }
    let vp = f.viewport.xy;
    let sa = ca.xy / ca.w * 0.5 * vp;
    let sb = cb.xy / cb.w * 0.5 * vp;
    var d = sb - sa;
    // Both ends at one point: a square dot as wide as the line (the
    // nodes view's dots).
    let dot = length(d) < 1e-4;
    if (dot) {
        d = vec2f(1.0, 0.0);
    }
    let n = normalize(vec2f(-d.y, d.x)) * l.a.w * f.cursor.w * 0.5;
    // Two triangles: a0 a1 b0, b0 a1 b1.
    let corner = array<vec2f, 6>(
        vec2f(0.0, -1.0), vec2f(0.0, 1.0), vec2f(1.0, -1.0),
        vec2f(1.0, -1.0), vec2f(0.0, 1.0), vec2f(1.0, 1.0),
    )[vi];
    let base = select(ca, cb, corner.x > 0.5);
    var off = n * corner.y / (0.5 * vp) * base.w;
    if (dot) {
        let along = vec2f(1.0, 0.0) * l.a.w * f.cursor.w * 0.5 * (corner.x * 2.0 - 1.0);
        off += along / (0.5 * vp) * base.w;
    }
    o.pos = vec4f(base.xy + off, 0.0, base.w);
    return o;
}

@fragment
fn fs(i: Out) -> @location(0) vec4f {
    return i.color;
}
