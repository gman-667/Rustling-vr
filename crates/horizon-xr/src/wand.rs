//! A wand-style controller drawn on the menus in place of the runtime's Touch model: a long
//! handle, a head with a round pad and two small buttons, a trigger under it, a grip pad on
//! each side and a halo ring in front, all in flat colours. Its parts follow the real
//! controller: the trigger swings back as it is pulled, the grips squeeze in, the pad shows a
//! dot where the thumbstick points and sinks when it is clicked, and the buttons press in.
//!
//! Original geometry built from primitives here (no outside model or texture); it is only
//! shaped after the look of the HTC Vive wand that Vivecraft was made with. Guess: every size
//! and place below, in metres in the grip pose's frame (OpenXR's grip: -z along the fist's
//! tube from the little finger to the thumb, +y on the thumb's side, +x to the right).

use crate::math::Vec3;

/// The controller's inputs as they are (menus or world, before any held-over masking).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PadInput {
    /// 0 to 1.
    pub trigger: f32,
    /// 0 to 1.
    pub squeeze: f32,
    /// The thumbstick, y forward.
    pub stick: [f32; 2],
    pub stick_click: bool,
    /// The thumb on the stick (`thumbstick/touch`).
    pub stick_touch: bool,
    /// A (right) or X (left): the button under the pad (the wand's system button). Guess.
    pub primary: bool,
    /// B (right) or Y (left): the button over the pad (the wand's menu button). Guess.
    pub secondary: bool,
    /// The left controller's menu button: also lights the system button. Guess.
    pub menu: bool,
}

pub(crate) type Corner = (Vec3, Vec3, [f32; 3]);

const BODY: [f32; 3] = [0.075, 0.075, 0.085];
const RING: [f32; 3] = [0.05, 0.05, 0.058];
const PAD: [f32; 3] = [0.15, 0.15, 0.16];
const BUTTON: [f32; 3] = [0.2, 0.2, 0.21];
const GRIP: [f32; 3] = [0.12, 0.12, 0.13];
/// What a press lights up in.
const LIT: [f32; 3] = [0.2, 0.5, 1.0];

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// A frame for a part: its origin and its axes (orthonormal), in the grip's frame.
#[derive(Clone, Copy)]
struct Basis {
    o: [f32; 3],
    x: [f32; 3],
    y: [f32; 3],
    z: [f32; 3],
}

impl Basis {
    const GRIP: Basis = Basis { o: [0.0; 3], x: [1.0, 0.0, 0.0], y: [0.0, 1.0, 0.0], z: [0.0, 0.0, 1.0] };

    fn at(self, o: [f32; 3]) -> Basis {
        Basis { o: self.point(o), ..self }
    }

    /// Turned by `angle` (radians) about its own x axis.
    fn turned_x(self, angle: f32) -> Basis {
        let (s, c) = angle.sin_cos();
        let y = add(scale(self.y, c), scale(self.z, s));
        let z = add(scale(self.y, -s), scale(self.z, c));
        Basis { y, z, ..self }
    }

    fn point(self, p: [f32; 3]) -> [f32; 3] {
        add(self.o, self.dir(p))
    }

    fn dir(self, d: [f32; 3]) -> [f32; 3] {
        add(add(scale(self.x, d[0]), scale(self.y, d[1])), scale(self.z, d[2]))
    }
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn normalize(a: [f32; 3]) -> [f32; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-6);
    scale(a, 1.0 / l)
}

fn vec(a: [f32; 3]) -> Vec3 {
    Vec3 { x: a[0], y: a[1], z: a[2] }
}

fn push(out: &mut Vec<Corner>, b: Basis, p: [f32; 3], n: [f32; 3], color: [f32; 3]) {
    out.push((vec(b.point(p)), vec(normalize(b.dir(n))), color));
}

/// A quad `a b c d` (in order around it) with one normal.
fn quad(out: &mut Vec<Corner>, b: Basis, q: [[f32; 3]; 4], n: [[f32; 3]; 4], color: [f32; 3]) {
    for i in [0, 1, 2, 0, 2, 3] {
        push(out, b, q[i], n[i], color);
    }
}

/// A box of `half` extents centred on the basis' origin.
fn cuboid(out: &mut Vec<Corner>, b: Basis, half: [f32; 3], color: [f32; 3]) {
    let [hx, hy, hz] = half;
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([1.0, 0.0, 0.0], [[hx, -hy, -hz], [hx, hy, -hz], [hx, hy, hz], [hx, -hy, hz]]),
        ([-1.0, 0.0, 0.0], [[-hx, -hy, -hz], [-hx, -hy, hz], [-hx, hy, hz], [-hx, hy, -hz]]),
        ([0.0, 1.0, 0.0], [[-hx, hy, -hz], [-hx, hy, hz], [hx, hy, hz], [hx, hy, -hz]]),
        ([0.0, -1.0, 0.0], [[-hx, -hy, -hz], [hx, -hy, -hz], [hx, -hy, hz], [-hx, -hy, hz]]),
        ([0.0, 0.0, 1.0], [[-hx, -hy, hz], [hx, -hy, hz], [hx, hy, hz], [-hx, hy, hz]]),
        ([0.0, 0.0, -1.0], [[-hx, -hy, -hz], [-hx, hy, -hz], [hx, hy, -hz], [hx, -hy, -hz]]),
    ];
    for (n, q) in faces {
        quad(out, b, q, [n; 4], color);
    }
}

/// An elliptic tube along the basis' z from `z0` to `z1`, its radii (x, y) going from `r0` to
/// `r1`, closed at both ends.
fn tube(out: &mut Vec<Corner>, b: Basis, z0: f32, z1: f32, r0: [f32; 2], r1: [f32; 2], color: [f32; 3]) {
    const SEGMENTS: usize = 20;
    let ring = |i: usize, z: f32, r: [f32; 2]| {
        let a = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        ([c * r[0], s * r[1], z], [c * r[1], s * r[0], 0.0])
    };
    for i in 0..SEGMENTS {
        let (p00, n00) = ring(i, z0, r0);
        let (p01, n01) = ring(i + 1, z0, r0);
        let (p10, n10) = ring(i, z1, r1);
        let (p11, n11) = ring(i + 1, z1, r1);
        quad(out, b, [p00, p01, p11, p10], [n00, n01, n11, n10], color);
        let back = if z1 > z0 { -1.0 } else { 1.0 };
        for (z, p, q, n) in [(z0, p00, p01, back), (z1, p10, p11, -back)] {
            for p in [[0.0, 0.0, z], p, q] {
                push(out, b, p, [0.0, 0.0, n], color);
            }
        }
    }
}

/// A flat round disc facing the basis' +y, `thick` deep below its top at y 0.
fn disc(out: &mut Vec<Corner>, b: Basis, radius: f32, thick: f32, color: [f32; 3]) {
    let turned = Basis { y: b.z, z: scale(b.y, -1.0), ..b };
    // The tube's z is the disc's -y: from its top (z 0) down to `thick`.
    tube(out, turned, 0.0, thick, [radius; 2], [radius; 2], color);
}

/// A band round the basis' z axis, `radius` to its middle, `width` along z and `thick` across.
fn band(out: &mut Vec<Corner>, b: Basis, radius: f32, width: f32, thick: f32, color: [f32; 3]) {
    const SEGMENTS: usize = 32;
    let (inner, outer, w) = (radius - thick * 0.5, radius + thick * 0.5, width * 0.5);
    for i in 0..SEGMENTS {
        let at = |i: usize| {
            let a = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
            let (s, c) = a.sin_cos();
            [c, s]
        };
        let ([c0, s0], [c1, s1]) = (at(i), at(i + 1));
        let p = |r: f32, c: f32, s: f32, z: f32| [c * r, s * r, z];
        // Outside, inside, front and back.
        quad(
            out,
            b,
            [p(outer, c0, s0, -w), p(outer, c1, s1, -w), p(outer, c1, s1, w), p(outer, c0, s0, w)],
            [[c0, s0, 0.0], [c1, s1, 0.0], [c1, s1, 0.0], [c0, s0, 0.0]],
            color,
        );
        quad(
            out,
            b,
            [p(inner, c0, s0, -w), p(inner, c0, s0, w), p(inner, c1, s1, w), p(inner, c1, s1, -w)],
            [[-c0, -s0, 0.0], [-c0, -s0, 0.0], [-c1, -s1, 0.0], [-c1, -s1, 0.0]],
            color,
        );
        for (z, n) in [(w, 1.0), (-w, -1.0)] {
            quad(
                out,
                b,
                [p(inner, c0, s0, z), p(outer, c0, s0, z), p(outer, c1, s1, z), p(inner, c1, s1, z)],
                [[0.0, 0.0, n]; 4],
                color,
            );
        }
    }
}

/// The top of the head, where the pad and the buttons sit (y).
const TOP: f32 = 0.021;
/// The pad's centre (z) and radius.
const PAD_Z: f32 = -0.061;
const PAD_R: f32 = 0.0185;

/// The wand for one controller, in its grip pose's frame, as `input` has it now.
pub(crate) fn wand(input: &PadInput) -> Vec<Corner> {
    let mut out = Vec::with_capacity(4096);
    let g = Basis::GRIP;
    // The handle: from below the little finger up to the head, a little wider at the top.
    tube(&mut out, g, 0.078, -0.032, [0.0145, 0.0155], [0.0175, 0.019], BODY);
    // The head: wider and flatter, its top a little above the handle's axis.
    tube(&mut out, g.at([0.0, 0.002, 0.0]), -0.03, -0.092, [0.025, 0.019], [0.024, 0.0185], BODY);
    // The pad: sinks and lights when the stick is clicked; a dot where the stick points.
    let pressed = if input.stick_click { 0.0012 } else { 0.0 };
    let pad_top = TOP + 0.0016 - pressed;
    disc(
        &mut out,
        g.at([0.0, pad_top, PAD_Z]),
        PAD_R,
        0.003,
        if input.stick_click { mix(PAD, LIT, 0.45) } else { PAD },
    );
    let [sx, sy] = input.stick;
    let tilt = (sx * sx + sy * sy).sqrt();
    if tilt > 0.08 || input.stick_click {
        let reach = PAD_R - 0.005;
        let k = if tilt > 1.0 { 1.0 / tilt } else { 1.0 };
        disc(
            &mut out,
            g.at([sx * k * reach, pad_top + 0.0006, PAD_Z - sy * k * reach]),
            0.0042,
            0.0008,
            LIT,
        );
    }
    // The button over the pad (towards the ring) and the one under it.
    for (z, on) in [(-0.0855, input.secondary), (-0.0365, input.primary || input.menu)] {
        let depth = if on { 0.0002 } else { 0.0012 };
        disc(&mut out, g.at([0.0, TOP + depth, z]), 0.0038, 0.0016, if on { LIT } else { BUTTON });
    }
    // The neck and the halo ring in front of the head, its axis tipped up off the handle's.
    cuboid(&mut out, g.at([0.0, -0.011, -0.098]), [0.011, 0.0075, 0.009], BODY);
    let ring = g.at([0.0, 0.012, -0.126]).turned_x(-0.61);
    band(&mut out, ring, 0.04, 0.017, 0.0055, RING);
    // The trigger under the head, swinging back towards the handle as it is pulled.
    let pull = input.trigger.clamp(0.0, 1.0);
    let hinge = g.at([0.0, -0.017, -0.078]).turned_x(-(0.2 + 0.4 * pull));
    cuboid(
        &mut out,
        hinge.at([0.0, -0.014, 0.004]),
        [0.0085, 0.0135, 0.0035],
        mix(BODY, LIT, pull * 0.8),
    );
    // A grip pad on each side of the handle, squeezed in.
    let squeeze = input.squeeze.clamp(0.0, 1.0);
    for side in [-1.0, 1.0] {
        cuboid(
            &mut out,
            g.at([side * (0.0168 - 0.0025 * squeeze), 0.0, 0.018]),
            [0.0028, 0.0085, 0.022],
            mix(GRIP, LIT, squeeze * 0.8),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wand_is_whole_triangles_of_finite_corners() {
        let input = PadInput { trigger: 0.5, squeeze: 1.0, stick: [0.7, -0.7], stick_click: true, ..Default::default() };
        let corners = wand(&input);
        assert!(!corners.is_empty());
        assert_eq!(corners.len() % 3, 0);
        for (p, n, _) in &corners {
            assert!(p.x.is_finite() && p.y.is_finite() && p.z.is_finite());
            assert!((n.x * n.x + n.y * n.y + n.z * n.z - 1.0).abs() < 1e-3);
        }
    }
}
