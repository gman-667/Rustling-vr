// Starling VR: what each eye draws besides the world (Vivecraft's GameRenderer): a quad in the
// world (the crosshair at the aim ray's end, renderCrosshairAtDepth; the shadow under the feet,
// renderVrShadow), and the whole view darkened (renderFaceInBlock's black, the comfort
// vignette of fovreduction.fsh).
struct Mark {
    // Camera-relative blocks to clip space (the eye's lens and view).
    clip: mat4x4<f32>,
    // The corners, camera-relative (xyz), in order around the quad.
    corners: array<vec4<f32>, 4>,
    // Each corner's atlas place (xy).
    uvs: array<vec4<f32>, 4>,
    color: vec4<f32>,
    // x: textured, y: cut out under alpha 0.1 (the crosshair's cutout shader).
    flags: vec4<f32>,
}
@group(0) @binding(0) var<uniform> mark: Mark;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct MarkOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex fn vs_mark(@builtin(vertex_index) i: u32) -> MarkOut {
    // A strip over the corners 0, 1, 3, 2.
    var order = array<u32, 4>(0u, 1u, 3u, 2u);
    let c = order[i];
    var out: MarkOut;
    out.clip = mark.clip * vec4(mark.corners[c].xyz, 1.0);
    out.uv = mark.uvs[c].xy;
    return out;
}

@fragment fn fs_mark(in: MarkOut) -> @location(0) vec4<f32> {
    var c = mark.color;
    if mark.flags.x > 0.5 {
        c = c * textureSampleLevel(atlas, atlas_sampler, in.uv, 0.0);
    }
    if mark.flags.y > 0.5 && c.a < 0.1 {
        discard;
    }
    return c;
}

struct Shade {
    // x: 0 a flat colour of alpha y; 1 the vignette: y its radius, z its border, w the circle's
    // middle across (0 to 1).
    params: vec4<f32>,
}
@group(0) @binding(0) var<uniform> shade: Shade;

struct ShadeOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex fn vs_shade(@builtin(vertex_index) i: u32) -> ShadeOut {
    // One triangle over the view.
    let p = vec2(f32((i << 1u) & 2u), f32(i & 2u));
    var out: ShadeOut;
    out.clip = vec4(p * 2.0 - 1.0, 0.0, 1.0);
    // fovreduction.fsh's texture coordinates: (0, 0) the bottom left.
    out.uv = p;
    return out;
}

@fragment fn fs_shade(in: ShadeOut) -> @location(0) vec4<f32> {
    if shade.params.x < 0.5 {
        return vec4(0.0, 0.0, 0.0, shade.params.y);
    }
    // fovreduction.fsh: t = 1 + smoothstep(r, r + 10, d) - smoothstep(r - border, r, d), the
    // picture mixed toward black by 1 - t.
    let r = shade.params.y;
    let border = shade.params.z;
    let d = length(in.uv - vec2(shade.params.w, 0.5));
    let t = 1.0 + smoothstep(r, r + 10.0, d) - smoothstep(r - border, r, d);
    return vec4(0.0, 0.0, 0.0, clamp(1.0 - t, 0.0, 1.0));
}
