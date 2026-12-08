//! `org.vivecraft.utils.math.Matrix4f`'s rotations and `Utils.rotationXMatrix` /
//! `Utils.rotationZMatrix`, as glam quaternions: Vivecraft's matrices are row-major with
//! column vectors, the same right-handed rotations glam makes.

use glam::{Quat, Vec3};

/// `Matrix4f.rotationY(angle)`.
pub fn rotation_y(angle: f32) -> Quat {
    Quat::from_rotation_y(angle)
}

/// `Utils.rotationXMatrix(angle)`.
pub fn rotation_x(angle: f32) -> Quat {
    Quat::from_rotation_x(angle)
}

/// `Utils.rotationZMatrix(angle)`.
pub fn rotation_z(angle: f32) -> Quat {
    Quat::from_rotation_z(angle)
}

/// A tracked device's pose in the room (`VRData.VRDevicePose`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DevicePose {
    pub position: Vec3,
    pub rotation: Quat,
}

impl DevicePose {
    /// `getPosition()`.
    pub fn position(&self) -> Vec3 {
        self.position
    }

    /// `getDirection()`: where it points, its -z.
    pub fn direction(&self) -> Vec3 {
        self.rotation * Vec3::NEG_Z
    }

    /// `getCustomVector(v)`: `v` turned as the device is.
    pub fn custom_vector(&self, v: Vec3) -> Vec3 {
        self.rotation * v
    }
}
