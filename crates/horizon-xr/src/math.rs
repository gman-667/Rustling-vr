//! The little vector maths the window and the pointer need: OpenXR's poses, rotated and inverted.

use openxr::{Posef, Quaternionf, Vector3f};

pub type Vec3 = Vector3f;

/// `p`, given in `pose`'s own frame, in the frame `pose` is in.
pub fn transform(pose: Posef, p: Vector3f) -> Vector3f {
    let r = rotate(pose.orientation, p);
    v(r.x + pose.position.x, r.y + pose.position.y, r.z + pose.position.z)
}

/// `p` in `pose`'s own frame.
pub fn inverse_transform(pose: Posef, p: Vector3f) -> Vector3f {
    rotate(conjugate(pose.orientation), sub(p, pose.position))
}

fn v(x: f32, y: f32, z: f32) -> Vector3f {
    Vector3f { x, y, z }
}

fn sub(a: Vector3f, b: Vector3f) -> Vector3f {
    v(a.x - b.x, a.y - b.y, a.z - b.z)
}

fn cross(a: Vector3f, b: Vector3f) -> Vector3f {
    v(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}

pub fn conjugate(q: Quaternionf) -> Quaternionf {
    Quaternionf {
        x: -q.x,
        y: -q.y,
        z: -q.z,
        w: q.w,
    }
}

/// The rotation `b` followed by `a` (the Hamilton product a * b).
pub fn multiply(a: Quaternionf, b: Quaternionf) -> Quaternionf {
    Quaternionf {
        w: a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
        x: a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        y: a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        z: a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
    }
}

/// `p` turned by the unit quaternion `q`.
pub fn rotate(q: Quaternionf, p: Vector3f) -> Vector3f {
    let u = v(q.x, q.y, q.z);
    let t = cross(u, p);
    let t = v(2.0 * t.x, 2.0 * t.y, 2.0 * t.z);
    let c = cross(u, t);
    v(p.x + q.w * t.x + c.x, p.y + q.w * t.y + c.y, p.z + q.w * t.z + c.z)
}

/// Where the window goes for a head at `head`: `distance` metres ahead of it, level with the eyes,
/// turned to face it about the vertical only.
pub fn panel_pose(head: Posef, distance: f32) -> Posef {
    let forward = rotate(head.orientation, v(0.0, 0.0, -1.0));
    let flat = (forward.x * forward.x + forward.z * forward.z).sqrt();
    let yaw = if flat < 1e-3 {
        0.0
    } else {
        (-forward.x).atan2(-forward.z)
    };
    let (sin, cos) = yaw.sin_cos();
    let half = yaw * 0.5;
    Posef {
        orientation: Quaternionf {
            x: 0.0,
            y: half.sin(),
            z: 0.0,
            w: half.cos(),
        },
        position: v(
            head.position.x - sin * distance,
            head.position.y,
            head.position.z - cos * distance,
        ),
    }
}

/// Where a controller's aim ray (`aim`, pointing down its -z) meets the window at `panel` of `size`
/// metres: (0, 0) its top left, (1, 1) its bottom right, and how far along the ray. None when
/// it points elsewhere.
pub fn hit(aim: Posef, panel: Posef, size: [f32; 2]) -> Option<([f32; 2], f32)> {
    let into = conjugate(panel.orientation);
    let origin = rotate(into, sub(aim.position, panel.position));
    let direction = rotate(into, rotate(aim.orientation, v(0.0, 0.0, -1.0)));
    // The window faces +z, towards the player: a ray at it goes towards -z.
    if direction.z > -1e-4 {
        return None;
    }
    let t = -origin.z / direction.z;
    if t <= 0.0 {
        return None;
    }
    let x = origin.x + t * direction.x;
    let y = origin.y + t * direction.y;
    let uv = [x / size[0] + 0.5, 0.5 - y / size[1]];
    (uv.iter().all(|c| (0.0..=1.0).contains(c))).then_some((uv, t))
}

/// The pose `b`, given in `a`'s own frame, in the frame `a` is in.
pub fn compose(a: Posef, b: Posef) -> Posef {
    Posef {
        orientation: multiply(a.orientation, b.orientation),
        position: transform(a, b.position),
    }
}

/// How far `q` turns its forward (-z) about the vertical, in radians, counter-clockwise seen from
/// above: 0 facing -z. 0 looking straight up or down.
pub fn yaw(q: Quaternionf) -> f32 {
    let forward = rotate(q, v(0.0, 0.0, -1.0));
    if forward.x * forward.x + forward.z * forward.z < 1e-6 {
        0.0
    } else {
        (-forward.x).atan2(-forward.z)
    }
}
