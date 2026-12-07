// Starling VR: the GUI picture (HUD and screens) on a quad in the room, as Vivecraft draws its
// guiFramebuffer (GameRenderer.renderGuiLayer / drawSizedQuad), with the controller's cursor
// (Gui.drawMouseMenuQuad).
struct Quad {
    // Clip space from the quad's own (-0.5..0.5 each way, its picture facing +z).
    clip: mat4x4<f32>,
    // The cursor's place on the quad (uv, negative: none), its half size and its arms' half
    // width, in the picture's pixels.
    cursor: vec4<f32>,
    // The picture's size in pixels, then the alpha it is drawn with.
    picture: vec4<f32>,
}
@group(0) @binding(0) var<uniform> quad: Quad;
@group(0) @binding(1) var gui: texture_2d<f32>;
@group(0) @binding(2) var gui_sampler: sampler;

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex fn vs_main(@builtin(vertex_index) i: u32) -> Out {
    // A strip: bottom left, bottom right, top left, top right.
    let x = f32(i & 1u) - 0.5;
    let y = f32((i >> 1u) & 1u) - 0.5;
    var out: Out;
    out.clip = quad.clip * vec4(x, y, 0.0, 1.0);
    out.uv = vec2(x + 0.5, 0.5 - y);
    return out;
}

@fragment fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let c = textureSample(gui, gui_sampler, in.uv);
    // The HUD drew with straight alpha blending over a clear picture: its colour is
    // premultiplied, its alpha the coverage squared.
    var rgb = c.rgb;
    var a = sqrt(clamp(c.a, 0.0, 1.0));
    if quad.cursor.x >= 0.0 {
        // Vivecraft's menu cursor: the crosshair sprite, inverted against what is under it.
        let d = abs((in.uv - quad.cursor.xy) * quad.picture.xy);
        let half = quad.cursor.z;
        let arm = quad.cursor.w;
        let plus = (d.x <= arm && d.y <= half) || (d.y <= arm && d.x <= half);
        if plus {
            rgb = vec3(1.0) - select(vec3(0.0), rgb / max(c.a, 1e-3), c.a > 0.0);
            a = 1.0;
        }
    }
    let alpha = quad.picture.w;
    return vec4(rgb * alpha, a * alpha);
}
