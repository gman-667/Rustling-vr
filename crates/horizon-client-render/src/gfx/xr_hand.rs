//! Starling VR: the first-person hands moved onto the controllers.
//!
//! The game builds each hand in its controller's own frame at `xr_bridge::hand_space(left)` (see
//! `xr_bridge::hand_space`). Here each run of `Frame::hand_items` is told to be the left or right
//! hand by the side its middle is on, `hand_space` is taken back off, and the controller's pose
//! (`Eye::hands`: OpenXR's aim pose, in the game's axes, from the camera) is put there, so the
//! hand comes out in camera-relative blocks and is drawn with the eye's own view and lens.
//!
//! The chain for a vertex `v` of the left (0) or right (1) hand:
//! `clip = eye.projection * eye.view * pose[i] * (v - hand_space(i))`, with
//! `pose[i] = translate(world * (aim.position - anchor)) * rotate(world * aim.orientation)`
//! (horizon-xr's `hand_poses`: the same `world` turn and `anchor` the eyes are given, so the hand
//! and the eye agree; metres are blocks). Normals turn with `pose[i]`'s rotation.

use super::Vertex;
use glam::{Mat4, Vec3};

/// `hand` with each run moved onto its controller (`poses`: 0 left, 1 right). A hand whose
/// controller isn't tracked is left out (its quads collapse to a point).
pub(super) fn onto_controllers(
    hand: &[Vertex],
    runs: &[(u32, i32)],
    poses: [Option<Mat4>; 2],
) -> Vec<Vertex> {
    let mut out = hand.to_vec();
    let mut starts: Vec<usize> = runs
        .iter()
        .map(|&(start, _)| (start as usize).min(hand.len()))
        .collect();
    starts.push(0);
    starts.push(hand.len());
    starts.sort_unstable();
    starts.dedup();
    for run in starts.windows(2) {
        let vertices = &mut out[run[0]..run[1]];
        if vertices.is_empty() {
            continue;
        }
        let middle = vertices.iter().map(|v| v.pos[0]).sum::<f32>() / vertices.len() as f32;
        let left = middle < 0.0;
        let origin = Vec3::from(crate::xr_bridge::hand_space(left));
        let Some(pose) = poses[usize::from(!left)] else {
            for v in vertices {
                v.pos = [0.0; 3];
            }
            continue;
        };
        for v in vertices {
            v.pos = pose
                .transform_point3(Vec3::from(v.pos) - origin)
                .to_array();
            // A zero normal (w 0: keep the baked colour) stays as it is.
            let [x, y, z, w] = v.normal;
            if x != 0 || y != 0 || z != 0 {
                let n = pose
                    .transform_vector3(Vec3::new(f32::from(x), f32::from(y), f32::from(z)) / 127.0)
                    .normalize_or_zero();
                let snorm = |c: f32| (c * 127.0).round().clamp(-127.0, 127.0) as i8;
                v.normal = [snorm(n.x), snorm(n.y), snorm(n.z), w];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertex(pos: [f32; 3]) -> Vertex {
        Vertex {
            pos,
            uv: [0.0; 2],
            layer: 0,
            color: 0,
            light: 0,
            normal: [0, 0, 127, 0],
            glint_uv: [0.0; 2],
        }
    }

    #[test]
    fn each_hand_lands_on_its_own_controller() {
        let side = crate::xr_bridge::HAND_SPACE_SIDE;
        // The left hand's run, then the right hand's, each 0.1 ahead of its controller.
        let hand = [vertex([-side, 0.0, -0.1]), vertex([side, 0.0, -0.1])];
        let left = Mat4::from_translation(Vec3::new(-0.3, -0.5, -0.4));
        // The right controller turned to point along +x (-90 degrees about y).
        let right = Mat4::from_rotation_translation(
            glam::Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2),
            Vec3::new(0.3, -0.5, -0.4),
        );
        let out = onto_controllers(&hand, &[(0, 0), (1, 0)], [Some(left), Some(right)]);
        assert!(Vec3::from(out[0].pos).distance(Vec3::new(-0.3, -0.5, -0.5)) < 1e-5);
        assert!(Vec3::from(out[1].pos).distance(Vec3::new(0.4, -0.5, -0.4)) < 1e-5);
        assert_eq!(out[1].normal[0], -127);
        // An untracked controller leaves its hand out.
        let out = onto_controllers(&hand, &[(0, 0), (1, 0)], [None, Some(right)]);
        assert_eq!(out[0].pos, [0.0; 3]);
    }
}
