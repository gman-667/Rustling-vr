// Starling VR: what each eye draws besides the world (Vivecraft's GameRenderer): a quad in the
// world (the crosshair at the aim ray's end, renderCrosshairAtDepth; the shadow under the feet,
// renderVrShadow), and the whole view darkened (renderFaceInBlock's black) or post-processed
// (fovreduction.fsh: the comfort vignette, the hurt, freezing, sleep, water and pumpkin).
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
    // middle across (0 to 1); 2 the colour itself (the multiplying tint).
    params: vec4<f32>,
    // The flat colour, the vignette's rim (black, or the pumpkin's orange) or the tint.
    color: vec4<f32>,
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
        return vec4(shade.color.rgb, shade.params.y);
    }
    if shade.params.x > 1.5 {
        // Drawn multiplying what is there (`mix(c, tinted c, a)` of the red, blue, black and
        // water tints, each a per-channel scale).
        return vec4(shade.color.rgb, 1.0);
    }
    // fovreduction.fsh: t = 1 + smoothstep(r, r + 10, d) - smoothstep(r - border, r, d), the
    // picture mixed toward the rim colour by 1 - t. A border of 0 (the pumpkin) is a hard edge.
    let r = shade.params.y;
    let border = shade.params.z;
    let d = length(in.uv - vec2(shade.params.w, 0.5));
    var inner = step(r, d);
    if border > 0.0 {
        inner = smoothstep(r - border, r, d);
    }
    let t = 1.0 + smoothstep(r, r + 10.0, d) - inner;
    return vec4(shade.color.rgb, clamp(1.0 - t, 0.0, 1.0));
}

struct Warp {
    // x: `water`, y: `portaltime` (seconds), z: `portal`.
    params: vec4<f32>,
}
@group(0) @binding(0) var<uniform> warp: Warp;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var picture_sampler: sampler;

// fovreduction.fsh's wobbles, read from a copy of the eye: the portal's swirl, then the water's
// (which replaces it when both are on).
@fragment fn fs_warp(in: ShadeOut) -> @location(0) vec4<f32> {
    let pi = 3.14159265;
    let water = warp.params.x;
    let time = warp.params.y;
    let portal = warp.params.z;
    let s = in.uv.x;
    var st = in.uv;
    if portal > 0.0 {
        st = in.uv + vec2(portal * 0.005 * cos(time + 20.0 * s * pi),
            portal * 0.005 * sin(time + 30.0 * s * pi));
    }
    if water > 0.0 {
        st = in.uv + vec2(0.0, water * 0.0010 * sin(time + 10.0 * s * pi));
    }
    // GL's t up, the texture's v down.
    return textureSampleLevel(picture, picture_sampler, vec2(st.x, 1.0 - st.y), 0.0);
}

struct Tris {
    // Camera-relative blocks to clip space (the eye's lens and view).
    clip: mat4x4<f32>,
}
@group(0) @binding(0) var<uniform> tris: Tris;
@group(0) @binding(1) var tris_atlas: texture_2d<f32>;
@group(0) @binding(2) var tris_sampler: sampler;

struct TriOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) textured: f32,
}

// A VR mod's triangles in the world (Vivecraft's physical keyboard: its keys'
// boxes, `POSITION_COLOR_NORMAL` with white.png, and their labels' glyphs).
@vertex fn vs_tri(
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) textured: f32,
) -> TriOut {
    var out: TriOut;
    out.clip = tris.clip * vec4(pos, 1.0);
    out.uv = uv;
    out.color = color;
    out.textured = textured;
    return out;
}

@fragment fn fs_tri(in: TriOut) -> @location(0) vec4<f32> {
    var c = in.color;
    if in.textured > 0.5 {
        c = c * textureSampleLevel(tris_atlas, tris_sampler, in.uv, 0.0);
    }
    // `alphaFunc(GREATER, 0)`.
    if c.a <= 0.0 {
        discard;
    }
    return c;
}
