// Starling VR: a spyglass's picture on its lens in the hand, as Vivecraft draws its
// telescopeFramebuffer (GameRenderer.DrawScopeFB: drawSizedQuad tinted by viewPercent), inside
// the scope's circle with the spyglass scope's black rim around it.
struct Lens {
    // Clip space from the quad's own (-0.5..0.5 each way, its picture facing +z).
    clip: mat4x4<f32>,
    // x: TelescopeTracker.viewPercent, how bright the picture shows.
    tint: vec4<f32>,
}
@group(0) @binding(0) var<uniform> lens: Lens;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var picture_sampler: sampler;

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex fn vs_main(@builtin(vertex_index) i: u32) -> Out {
    // A strip: bottom left, bottom right, top left, top right.
    let x = f32(i & 1u) - 0.5;
    let y = f32((i >> 1u) & 1u) - 0.5;
    var out: Out;
    out.clip = lens.clip * vec4(x, y, 0.0, 1.0);
    // drawSizedQuad's uv (0, 0) is the picture's bottom left (GL's first row), here its last.
    out.uv = vec2(x + 0.5, 0.5 - y);
    return out;
}

@fragment fn fs_main(in: Out) -> @location(0) vec4<f32> {
    // The picture is several times the lens's pixels: four taps across each pixel's footprint
    // (it has no mipmaps).
    let dx = dpdx(in.uv) * 0.25;
    let dy = dpdy(in.uv) * 0.25;
    let c = 0.25 * (textureSample(picture, picture_sampler, in.uv - dx - dy)
        + textureSample(picture, picture_sampler, in.uv + dx - dy)
        + textureSample(picture, picture_sampler, in.uv - dx + dy)
        + textureSample(picture, picture_sampler, in.uv + dx + dy));
    // VRRenderer.drawCircle stencils the picture to its circle; spyglass_scope.png's black
    // surrounds it. Guess: the scope's rim as a soft dark ring, not the texture itself.
    let r = length(in.uv - vec2(0.5)) * 2.0;
    let edge = max(fwidth(r), 1e-4);
    let inside = 1.0 - smoothstep(1.0 - edge, 1.0, r);
    let rim = 1.0 - 0.6 * smoothstep(0.82, 1.0, r);
    let shade = clamp(lens.tint.x, 0.0, 1.0) * inside * rim;
    return vec4(c.rgb * shade, 1.0);
}
