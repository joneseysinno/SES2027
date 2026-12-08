// The work-plane grid (ADR 0025).
//
// One full-screen triangle. Each pixel rebuilds its camera ray from the
// camera's basis, meets the work plane, and measures how far it sits from
// the nearest line of each level. Everything is relative to the eye (the
// camera is the origin, ADR 0024) and the plane coordinates are measured
// from the anchor: a coarse-line crossing near the eye, never the zero. So
// the numbers stay small however far the drawing reaches.
//
// Lines keep a constant width in pixels. A level fades in as its lines
// spread from 8 to 32 CSS pixels apart, per axis and per pixel, so a plane
// seen at a slant thins out toward the horizon instead of shimmering.

struct Frame {
    view_proj: mat4x4f,
    // xyz camera right; w = tan(fov/2) (perspective) or half height mm (ortho)
    right: vec4f,
    // xyz camera up; w = aspect (width / height)
    up: vec4f,
    // xyz camera forward; w = 1 ortho, 0 perspective
    fwd: vec4f,
    // framebuffer width, height px; loupe radius px (0 = off); loupe magnification
    viewport: vec4f,
    // cursor framebuffer px x, y; z = 1 when the cursor is over the window; w = device pixel ratio
    cursor: vec4f,
    // xyz anchor relative to the eye, mm; w = 1 grid on
    anchor: vec4f,
    // xyz plane u direction; w = zero line's u from the anchor, mm
    u: vec4f,
    // xyz plane v direction; w = zero line's v from the anchor, mm
    v: vec4f,
    // loupe step, fine, middle, coarse, mm
    steps: vec4f,
    // x = 1 when the zero lines are near enough to draw
    flags: vec4f,
    line_color: vec4f,
    zero_color: vec4f,
    loupe_color: vec4f,
};

@group(0) @binding(0) var<uniform> f: Frame;

// Grid levels fade in between 8 and 32 CSS px (as ses_units::ladder::level_alpha).
const GRID_FADE = vec2f(8.0, 32.0);
// Inside the loupe the finer level is for reading, so it shows sooner.
const LOUPE_FADE = vec2f(4.0, 12.0);

struct VsOut {
    @builtin(position) pos: vec4f,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    // (-1,-1), (3,-1), (-1,3): covers the screen.
    let x = f32(i32(i & 1u) * 4 - 1);
    let y = f32(i32(i >> 1u) * 4 - 1);
    var out: VsOut;
    out.pos = vec4f(x, y, 0.0, 1.0);
    return out;
}

struct FsOut {
    @location(0) color: vec4f,
    @builtin(frag_depth) depth: f32,
};

// Coverage of one level's lines. `c` is the plane point in cells of that
// level; `d` is how many cells one framebuffer pixel spans on each axis.
// The level fades in as its lines spread from fade_px.x to fade_px.y CSS px.
fn level(c: vec2f, d_in: vec2f, width_px: f32, dpr: f32, fade_px: vec2f) -> f32 {
    let d = max(d_in, vec2f(1e-9));
    // Distance to the nearest line, in framebuffer pixels.
    let dist = abs(fract(c + 0.5) - 0.5) / d;
    let half_w = 0.5 * width_px * dpr;
    let a = vec2f(1.0) - smoothstep(vec2f(half_w - 0.5), vec2f(half_w + 0.5), dist);
    // How far apart the lines are on screen, in CSS pixels.
    let spacing = 1.0 / (d * dpr);
    let fade = smoothstep(vec2f(fade_px.x), vec2f(fade_px.y), spacing);
    return max(a.x * fade.x, a.y * fade.y);
}

@fragment
fn fs(in: VsOut) -> FsOut {
    let px = in.pos.xy;
    let dpr = f.cursor.w;

    // The loupe: inside its circle the pixel looks at a point nearer the
    // cursor, so the plane is magnified and the next finer level shows.
    let to_cursor = px - f.cursor.xy;
    let r = length(to_cursor);
    let loupe_on = f.viewport.z > 0.0 && f.cursor.z > 0.5;
    let inside = loupe_on && r < f.viewport.z;
    let sample_px = select(px, f.cursor.xy + to_cursor / f.viewport.w, inside);

    let ndc = vec2f(
        sample_px.x / f.viewport.x * 2.0 - 1.0,
        1.0 - sample_px.y / f.viewport.y * 2.0,
    );

    // The camera ray through this pixel, relative to the eye, mm.
    let ortho = f.fwd.w > 0.5;
    let side = f.right.xyz * (ndc.x * f.right.w * f.up.w) + f.up.xyz * (ndc.y * f.right.w);
    let origin = select(vec3f(0.0), side, ortho);
    let dir = select(normalize(f.fwd.xyz + side), f.fwd.xyz, ortho);

    // Meet the plane.
    let n = cross(f.u.xyz, f.v.xyz);
    let dn = dot(dir, n);
    let safe_dn = select(dn, 1e-9, abs(dn) < 1e-9);
    let t = dot(f.anchor.xyz - origin, n) / safe_dn;
    let hit = abs(dn) >= 1e-9 && (ortho || t > 0.0);
    let p = origin + dir * t;
    let l = p - f.anchor.xyz;
    let uv = vec2f(dot(l, f.u.xyz), dot(l, f.v.xyz));

    // Millimetres per framebuffer pixel on each plane axis.
    let duv = vec2f(length(vec2f(dpdx(uv.x), dpdy(uv.x))), length(vec2f(dpdx(uv.y), dpdy(uv.y))));

    let fine = level(uv / f.steps.y, duv / f.steps.y, 1.0, dpr, GRID_FADE);
    let mid = level(uv / f.steps.z, duv / f.steps.z, 1.0, dpr, GRID_FADE);
    let coarse = level(uv / f.steps.w, duv / f.steps.w, 1.5, dpr, GRID_FADE);
    let finer = select(0.0, level(uv / f.steps.x, duv / f.steps.x, 1.0, dpr, LOUPE_FADE), inside);
    var a = max(max(fine * 0.28, mid * 0.5), max(coarse * 0.8, finer * 0.6));
    var color = f.line_color.rgb;

    // The zero lines: where the grid was hooked (a picked face or node).
    if (f.flags.x > 0.5) {
        let zd = abs(uv - vec2f(f.u.w, f.v.w)) / max(duv, vec2f(1e-9));
        let half_w = 1.0 * dpr;
        let z2 = vec2f(1.0) - smoothstep(vec2f(half_w - 0.5), vec2f(half_w + 0.5), zd);
        let z = max(z2.x, z2.y);
        color = mix(color, f.zero_color.rgb, z);
        a = max(a, z * f.zero_color.a);
    }

    a = select(0.0, a * f.line_color.a, hit && f.anchor.w > 0.5);

    // The loupe's rim.
    if (loupe_on) {
        let rim = 1.0 - smoothstep(0.75 * dpr, 1.75 * dpr, abs(r - f.viewport.z));
        color = mix(color, f.loupe_color.rgb, rim);
        a = max(a, rim * f.loupe_color.a);
    }

    var out: FsOut;
    out.color = vec4f(color, a);
    // Depth of the plane so parts (step 4) hide the grid behind them.
    // Reversed depth: 1 at the eye, 0 at infinity.
    let clip = f.view_proj * vec4f(p, 1.0);
    out.depth = select(0.0, clamp(clip.z / clip.w, 0.0, 1.0), hit && !inside);
    return out;
}
