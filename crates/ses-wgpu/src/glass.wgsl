// The second camera's circle (ADR 0145): its picture was drawn into a square
// texture first; this lays the round middle of it over the window.
//
// `struct Frame` and binding `f` come from frame.wgsl, prepended.

struct Glass {
    // xy the circle's middle, z its radius, framebuffer px
    at: vec4f,
    rim: vec4f,
};

@group(1) @binding(0) var<uniform> g: Glass;
@group(1) @binding(1) var picture: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
    let px = g.at.xy + corner * (g.at.z + 3.0 * f.cursor.w);
    return vec4f(px.x / f.viewport.x * 2.0 - 1.0, 1.0 - px.y / f.viewport.y * 2.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let to = pos.xy - g.at.xy;
    let r = length(to);
    let dpr = f.cursor.w;
    let size = vec2i(textureDimensions(picture));
    let texel = clamp(vec2i(floor(to + g.at.z)), vec2i(0), size - 1);
    let seen = textureLoad(picture, texel, 0).rgb;
    let rim = 1.0 - smoothstep(0.75 * dpr, 1.75 * dpr, abs(r - g.at.z));
    let inside = select(0.0, 1.0, r < g.at.z);
    return vec4f(mix(seen, g.rim.rgb, max(rim, 1.0 - inside)), max(inside, rim));
}
