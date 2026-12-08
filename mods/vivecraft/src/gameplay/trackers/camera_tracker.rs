//! `CameraTracker`: the handheld screenshot camera: where it floats in the world, and a
//! controller grabbing and carrying it (`startMoving` / `stopMoving`).

use glam::{Quat, Vec3};

use crate::gameplay::trackers::EntryPoint;
use crate::gameplay::trackers::interact_tracker::{RenderPass, VRData};
use crate::settings::VRSettings;
use crate::utils::math::DevicePose;

/// `cameraModel`: the camera's model.
pub const CAMERA_MODEL: &str = "vivecraft:camera";
/// `cameraDisplayModel`: its screen.
pub const CAMERA_DISPLAY_MODEL: &str = "vivecraft:camera_display";

/// `CameraTracker`'s fields: the camera's pose in the world.
#[derive(Clone, Debug)]
pub struct CameraTracker {
    visible: bool,
    position: Vec3,
    rotation: Quat,
    start_controller: usize,
    start_controller_pose: Option<DevicePose>,
    start_position: Vec3,
    start_rotation: Quat,
    quick_mode: bool,
}

impl Default for CameraTracker {
    fn default() -> Self {
        Self {
            visible: false,
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            start_controller: 0,
            start_controller_pose: None,
            start_position: Vec3::ZERO,
            start_rotation: Quat::IDENTITY,
            quick_mode: false,
        }
    }
}

impl CameraTracker {
    /// `isActive`: `has_game_mode` is `mc.gameMode != null`.
    pub fn is_active(&self, has_game_mode: bool, settings: &VRSettings) -> bool {
        if !has_game_mode {
            false
        } else if settings.seated {
            false
        } else {
            self.is_visible()
        }
    }

    /// `doProcess`: `world_render` is `vrPlayer.vrdata_world_render`; `grab_screenshot` is
    /// `mc.grabScreenShot`; `render_distance` is `mc.options.renderDistance` (chunks).
    pub fn do_process(&mut self, world_render: &VRData, grab_screenshot: bool, render_distance: i32) {
        if let Some(start_pose) = self.start_controller_pose {
            let pose = world_render.get_controller(self.start_controller);
            let vec3 = start_pose.position();
            let vec31 = pose.position() - vec3;
            // `Matrix4f.multiply(pose.getMatrix(), startControllerPose.getMatrix().inverted())`:
            // the hand's turn since the grab.
            let matrix4f = pose.rotation * start_pose.rotation.inverse();
            let vector3 = self.start_position - vec3;
            let vector31 = matrix4f * vector3;
            self.position = self.start_position + vec31 + (vector31 - vector3);
            // Vivecraft multiplies the turn on the right of the start rotation (in the
            // camera's own frame, not the world's); kept.
            self.rotation = self.start_rotation * matrix4f;
        }
        if self.quick_mode && !self.is_moving() && !grab_screenshot {
            self.visible = false;
        }
        if world_render.get_eye(RenderPass::Center).position().distance(self.position)
            > (render_distance * 12) as f32
        {
            self.visible = false;
        }
    }

    /// `reset(player)`.
    pub fn reset(&mut self) {
        self.visible = false;
        self.quick_mode = false;
        self.stop_moving();
    }

    /// `getEntryPoint`.
    pub fn get_entry_point(&self) -> EntryPoint {
        EntryPoint::SpecialItems
    }

    /// `isVisible`.
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// `toggleVisibility`.
    pub fn toggle_visibility(&mut self) {
        self.visible = !self.visible;
    }

    /// `getPosition`.
    pub fn get_position(&self) -> Vec3 {
        self.position
    }

    /// `setPosition`.
    pub fn set_position(&mut self, position: Vec3) {
        self.position = position;
    }

    /// `getRotation`.
    pub fn get_rotation(&self) -> Quat {
        self.rotation
    }

    /// `setRotation`.
    pub fn set_rotation(&mut self, rotation: Quat) {
        self.rotation = rotation;
    }

    /// `isMoving`.
    pub fn is_moving(&self) -> bool {
        self.start_controller_pose.is_some()
    }

    /// `getMovingController`.
    pub fn get_moving_controller(&self) -> usize {
        self.start_controller
    }

    /// `isQuickMode`.
    pub fn is_quick_mode(&self) -> bool {
        self.quick_mode
    }

    /// `startMoving(controller, quickMode)`: `world_pre` is `vrPlayer.vrdata_world_pre`.
    pub fn start_moving_quick(&mut self, controller: usize, quick_mode: bool, world_pre: &VRData) {
        self.start_controller = controller;
        self.start_controller_pose = Some(world_pre.get_controller(controller));
        self.start_position = self.position;
        self.start_rotation = self.rotation;
        self.quick_mode = quick_mode;
    }

    /// `startMoving(controller)`.
    pub fn start_moving(&mut self, controller: usize, world_pre: &VRData) {
        self.start_moving_quick(controller, false, world_pre);
    }

    /// `stopMoving`.
    pub fn stop_moving(&mut self) {
        self.start_controller_pose = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gameplay::trackers::interact_tracker::tests::{data_at, pose};

    #[test]
    fn carried_camera_follows_the_hand_and_its_turn() {
        let mut cam = CameraTracker::default();
        cam.set_position(Vec3::new(0.0, 1.0, -1.0));
        cam.toggle_visibility();
        let start = data_at(Vec3::ZERO);
        cam.start_moving(0, &start);
        // The hand moves up 1 m and turns 90° left about itself: the camera, 1 m ahead of it,
        // swings round to its left.
        let mut now = data_at(Vec3::ZERO);
        now.c0 = pose(Vec3::new(0.0, 1.0, 0.0), Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        cam.do_process(&now, false, 12);
        assert!((cam.get_position() - Vec3::new(-1.0, 2.0, 0.0)).length() < 1e-5);
        assert!(cam.is_visible());
        cam.stop_moving();
        assert!(!cam.is_moving());
    }

    #[test]
    fn too_far_hides_it() {
        let mut cam = CameraTracker::default();
        cam.toggle_visibility();
        cam.set_position(Vec3::new(0.0, 0.0, -200.0));
        cam.do_process(&data_at(Vec3::ZERO), false, 12);
        assert!(!cam.is_visible());
    }
}
