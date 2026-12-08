// The per-frame uniform block, shared by every pass (FrameGpu in frame.rs).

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
    // x = 1 when the zero lines are near enough to draw; y = reach about the zero, mm (0 = no limit)
    flags: vec4f,
    line_color: vec4f,
    zero_color: vec4f,
    loupe_color: vec4f,
};

@group(0) @binding(0) var<uniform> f: Frame;
