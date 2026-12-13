//! Starling VR: the game as an immersive OpenXR app on Meta Quest, as QuestCraft does it.
//!
//! The game renders as it always does, but offscreen; each frame its picture is copied into an
//! OpenXR swapchain and shown on a floating window (a quad layer) in front of the player. The
//! Touch controllers come back to the game as a pad and, on screens, as a mouse pointer.
//!
//! The Vulkan device is the game's own (wgpu's): [`start`] asks the runtime which Vulkan
//! extensions it needs and has wgpu-hal enable them (`xr_extensions`, a Horizon patch), then the
//! session is made from wgpu's raw handles once the renderer has its device.
#![cfg(target_os = "android")]
#![allow(unsafe_code)]

mod backdrop;
mod body;
pub mod ext;
mod hands;
mod input;
mod math;
mod models;
mod wand;

use std::ffi::{CStr, CString, c_void};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ash::vk::{self, Handle};
use horizon_client_render::xr_bridge::{self, XrFrames};
use openxr as xr;

pub use backdrop::set_menu_backdrop;
pub use body::{BodyMotion, body_motion};
pub use input::{
    Aim, Pointer, XrPad, gui_shift, hand_aim, haptic_pulse, head_look, pad, room_moved,
    room_offset, set_world_view, take_pointer,
};

/// The headset is on: [`start`] found a runtime and the session did not fail ([`headset_active`]).
static HEADSET: AtomicBool = AtomicBool::new(false);

/// Starling VR plays on the headset: [`start`] succeeded and the session has not failed. The game
/// then plays with the controllers through OpenXR only (its pad and mouse pointer here): it keeps
/// one input mode (the mouse's), never a controller mode, and Android's own copy of the Touch
/// controllers (a gamepad, vendor 0x2833) is not read.
pub fn headset_active() -> bool {
    HEADSET.load(Ordering::Relaxed)
}

/// A re-centre asked for ([`reset_origin`]), for the next frame.
static RESET_ORIGIN: AtomicBool = AtomicBool::new(false);

/// Re-centres the room on the head as it is now (Vivecraft's `MCVR.resetPosition`): the room's
/// middle under it and its forward where it looks, the player's spot there (roomscale walking
/// starts again from it), and the menu window and an open screen placed in front of it again.
/// The game's view keeps its heading. Takes effect from the next frame.
pub fn reset_origin() {
    RESET_ORIGIN.store(true, Ordering::SeqCst);
}

/// How far in front of the player the window floats, and how wide it is, in metres.
const DISTANCE: f32 = 1.6;
const WIDTH: f32 = 1.9;

/// Starts VR: loads the OpenXR runtime and sets the game's renderer up to draw for it. Call it
/// before the renderer is made. False (and a flat game) when there is no runtime or headset.
pub fn start() -> bool {
    match open() {
        Ok(opened) => {
            log::info!("Starling VR: OpenXR is ready; the game shows on a floating window");
            HEADSET.store(true, Ordering::Relaxed);
            xr_bridge::install(Box::new(Bridge {
                opened,
                run: None,
                failed: false,
            }));
            true
        }
        Err(err) => {
            log::warn!("Starling VR: no OpenXR ({err}); the game stays flat");
            false
        }
    }
}

struct Opened {
    instance: xr::Instance,
    system: xr::SystemId,
    blend: xr::EnvironmentBlendMode,
    /// The runtime draws cube layers: the menus' panorama backdrop (`backdrop`).
    cube: bool,
    /// Each eye's recommended and largest size in pixels (`xrEnumerateViewConfigurationViews`).
    recommended: [u32; 2],
    max: [u32; 2],
    /// XR_FB_display_refresh_rate is on.
    refresh: bool,
}

fn leak_names(list: &str) -> Vec<&'static CStr> {
    list.split_ascii_whitespace()
        .filter_map(|name| CString::new(name).ok())
        .map(|name| &*Box::leak(name.into_boxed_c_str()))
        .collect()
}

fn open() -> Result<Opened, String> {
    let context = ndk_context::android_context();
    // SAFETY: android-activity keeps the VM and the activity for the app's life.
    let platform = unsafe { xr::AndroidPlatformInfo::new(context.vm(), context.context()) };
    // SAFETY: Khronos's loader, which build_apk.py --vr ships.
    let entry = unsafe { xr::Entry::load_from(Path::new("libopenxr_loader.so"), &platform) }
        .map_err(|e| format!("loader: {e}"))?;
    let available = entry
        .enumerate_extensions()
        .map_err(|e| format!("extensions: {e}"))?;
    if !available.khr_vulkan_enable {
        return Err("the runtime has no XR_KHR_vulkan_enable".into());
    }
    let mut extensions = xr::ExtensionSet::default();
    extensions.khr_vulkan_enable = true;
    extensions.khr_android_create_instance = true;
    // The runtime's controller models (Quest 3's Touch Plus on a Quest 3), when it offers them.
    extensions.fb_render_model = available.fb_render_model;
    // The menus' panorama around the player, where the runtime can draw a cube.
    extensions.khr_composition_layer_cube = available.khr_composition_layer_cube;
    // The display's refresh rate, where the runtime lets it be read and asked for (Quest).
    extensions.fb_display_refresh_rate = available.fb_display_refresh_rate;
    let instance = entry
        .create_instance(
            &xr::ApplicationInfo {
                application_name: "Starling",
                application_version: 1,
                engine_name: "Horizon",
                engine_version: 1,
                api_version: xr::Version::new(1, 0, 0),
            },
            &extensions,
            &[],
            &platform,
        )
        .map_err(|e| format!("instance: {e}"))?;
    let system = instance
        .system(xr::FormFactor::HEAD_MOUNTED_DISPLAY)
        .map_err(|e| format!("headset: {e}"))?;
    // Each eye's size: the runtime's recommended one (Vivecraft's `getRenderTextureSizes`,
    // OpenVR's recommended target size) and the most it takes.
    let views = instance
        .enumerate_view_configuration_views(system, xr::ViewConfigurationType::PRIMARY_STEREO)
        .map_err(|e| format!("eye sizes: {e}"))?;
    let view = views.first().ok_or("the runtime has no eyes")?;
    let recommended = [view.recommended_image_rect_width, view.recommended_image_rect_height];
    let max = [view.max_image_rect_width, view.max_image_rect_height];
    let name = instance
        .system_properties(system)
        .map(|p| p.system_name)
        .unwrap_or_default();
    log::info!(
        "Starling VR: {name}: eyes {}x{} recommended, {}x{} at most",
        recommended[0],
        recommended[1],
        max[0],
        max[1]
    );
    let blend = instance
        .enumerate_environment_blend_modes(system, xr::ViewConfigurationType::PRIMARY_STEREO)
        .map_err(|e| format!("blend modes: {e}"))?
        .first()
        .copied()
        .unwrap_or(xr::EnvironmentBlendMode::OPAQUE);
    let requirements = instance
        .graphics_requirements::<xr::Vulkan>(system)
        .map_err(|e| format!("Vulkan requirements: {e}"))?;
    log::info!(
        "Starling VR: runtime wants Vulkan {}..{}",
        requirements.min_api_version_supported,
        requirements.max_api_version_supported
    );
    let instance_extensions = leak_names(
        &instance
            .vulkan_legacy_instance_extensions(system)
            .map_err(|e| format!("Vulkan instance extensions: {e}"))?,
    );
    let device_extensions = leak_names(
        &instance
            .vulkan_legacy_device_extensions(system)
            .map_err(|e| format!("Vulkan device extensions: {e}"))?,
    );
    log::info!(
        "Starling VR: Vulkan extensions {instance_extensions:?} and {device_extensions:?}"
    );
    wgpu::hal::vulkan::xr_extensions::set(instance_extensions, device_extensions);
    Ok(Opened {
        instance,
        system,
        blend,
        cube: available.khr_composition_layer_cube,
        recommended,
        max,
        refresh: available.fb_display_refresh_rate,
    })
}

struct Bridge {
    opened: Opened,
    run: Option<Run>,
    /// The session could not be made: the game goes on without VR frames.
    failed: bool,
}

/// A running session and what it shows.
struct Run {
    session: xr::Session<xr::Vulkan>,
    waiter: xr::FrameWaiter,
    stream: xr::FrameStream<xr::Vulkan>,
    local: xr::Space,
    /// `local`'s kind, and where it is in that space: moved by a re-centre (`reset_origin`).
    room_kind: xr::ReferenceSpaceType,
    room_pose: xr::Posef,
    /// `local` is STAGE: the floor at y 0 (Vivecraft's standing room), or a seated room.
    standing: bool,
    /// The room is the seated one (`ext::Layout::seated`): LOCAL, the head 1.62 m over y 0.
    seated: bool,
    /// The last layout's `seated`, taken at the next frame's start.
    wanted_seated: bool,
    /// STAGE's kind was offered: the standing room.
    stage: bool,
    /// The play area's width and depth (STAGE's bounds), where the runtime has them.
    play_area: Option<[f32; 2]>,
    /// The window's size in metres (the menus' window; a VR mod's quad on the title screens).
    panel_size: Option<[f32; 2]>,
    /// The last layout's `ext::Layout::steer`.
    steer: ext::Steer,
    /// Frames published to Vivecraft (`provider::mcvr::publish`).
    published: u64,
    view: xr::Space,
    controls: input::Controls,
    running: bool,
    panel: Option<xr::Posef>,
    window: Option<Window>,
    blit: Option<Blit>,
    /// The controllers and the laser, over the window; None until made, or if they cannot be.
    hands: Option<hands::Hands>,
    hands_failed: bool,
    /// The frame begun and drawn, waiting for the game's submit to end it.
    pending: Option<xr::Time>,
    /// The world in stereo: each eye's swapchain and the frame being drawn.
    stereo: Option<Stereo>,
    stereo_frame: Option<StereoFrame>,
    /// The turns so far, in degrees: the game's yaw the headset's forward faces.
    turn: f32,
    /// The right stick is tipped (Vivecraft's `rotateAxis` pressed: an axis past 0.5).
    turn_latched: bool,
    /// When the last frame's smooth turn was read, for its rate.
    turned_at: Option<std::time::Instant>,
    /// The room's spot under the player, in the LOCAL space: the head's walk from it is the
    /// roomscale move the game makes (`input::room_offset`). Its y is the room height at the
    /// game's camera (`ext::Layout::camera_y` with a mod).
    anchor: Option<xr::Vector3f>,
    /// The last layout's world scale (`ext::Layout::world_scale`): blocks to a room metre.
    scale: f32,
    /// The last layout's `ext::Layout::turn_increment`.
    increment: Option<f32>,
    /// The last layout's `ext::Layout::render_scale` (Vivecraft's `renderScaleFactor`).
    render_scale: f32,
    /// The eyes' size last logged (`eye_size`).
    eye_logged: Option<[u32; 2]>,
    /// The body's motions: real jumps and crouches (Vivecraft's JumpTracker and SneakTracker).
    /// Only without a VR mod: a mod (Vivecraft) runs its own trackers.
    body: body::Body,
    /// The screen's quad where it opened, when no VR mod places the GUI (`ext`).
    default_gui: Option<ext::Quad>,
    /// The title panorama around the player on the menus.
    backdrop: backdrop::Backdrop,
    /// Frames shown with the window and without, for the log.
    shown: u64,
    empty: u64,
    reported: std::time::Instant,
}

/// The window's swapchain, the size of the game's picture.
struct Window {
    swapchain: xr::Swapchain<xr::Vulkan>,
    images: Vec<wgpu::Texture>,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
}

fn raw_handle<H: Handle>(handle: H) -> *const c_void {
    handle.as_raw() as usize as *const c_void
}

impl Bridge {
    fn session(&mut self, device: &wgpu::Device) -> Result<Run, String> {
        let o = &self.opened;
        // SAFETY: only the handles are read; the device outlives the session (the app's life).
        let info = unsafe {
            let hal = device
                .as_hal::<wgpu::hal::api::Vulkan>()
                .ok_or("the renderer is not on Vulkan")?;
            xr::vulkan::SessionCreateInfo {
                instance: raw_handle(hal.shared_instance().raw_instance().handle()),
                physical_device: raw_handle(hal.raw_physical_device()),
                device: raw_handle(hal.raw_device().handle()),
                queue_family_index: hal.queue_family_index(),
                queue_index: hal.queue_index(),
            }
        };
        // The runtime must be asked which GPU it wants before a session; Quest has one.
        // SAFETY: wgpu's live instance.
        let wanted = unsafe { o.instance.vulkan_graphics_device(o.system, info.instance) }
            .map_err(|e| format!("graphics device: {e}"))?;
        if wanted != info.physical_device {
            log::warn!("Starling VR: the runtime wants another GPU than the game's");
        }
        // SAFETY: wgpu's live handles, with the runtime's extensions enabled (xr_extensions).
        let (session, waiter, stream) =
            unsafe { o.instance.create_session::<xr::Vulkan>(o.system, &info) }
                .map_err(|e| format!("session: {e}"))?;
        // Vivecraft's room is OpenVR's standing space: the floor at y 0, the play area's
        // middle at the origin. OpenXR's STAGE is that; LOCAL (the head where it started)
        // only where the runtime has no stage.
        let room_kind = match session.enumerate_reference_spaces() {
            Ok(kinds) if kinds.contains(&xr::ReferenceSpaceType::STAGE) => {
                xr::ReferenceSpaceType::STAGE
            }
            _ => xr::ReferenceSpaceType::LOCAL,
        };
        log::info!("Starling VR: room space {room_kind:?}");
        let play_area = session
            .reference_space_bounds_rect(xr::ReferenceSpaceType::STAGE)
            .ok()
            .flatten()
            .filter(|b| b.width > 0.0 && b.height > 0.0)
            .map(|b| [b.width, b.height]);
        let local = session
            .create_reference_space(room_kind, xr::Posef::IDENTITY)
            .map_err(|e| format!("room space: {e}"))?;
        let view = session
            .create_reference_space(xr::ReferenceSpaceType::VIEW, xr::Posef::IDENTITY)
            .map_err(|e| format!("view space: {e}"))?;
        let controls = input::Controls::new(&o.instance, &session)
            .map_err(|e| format!("controllers: {e}"))?;
        log::info!("Starling VR: session made");
        Ok(Run {
            session,
            waiter,
            stream,
            local,
            room_kind,
            room_pose: xr::Posef::IDENTITY,
            view,
            controls,
            running: false,
            panel: None,
            window: None,
            blit: None,
            hands: None,
            hands_failed: false,
            standing: room_kind == xr::ReferenceSpaceType::STAGE,
            seated: false,
            wanted_seated: false,
            stage: room_kind == xr::ReferenceSpaceType::STAGE,
            play_area,
            panel_size: None,
            steer: ext::Steer::LeftHand,
            published: 0,
            pending: None,
            stereo: None,
            stereo_frame: None,
            turn: 0.0,
            turn_latched: false,
            turned_at: None,
            anchor: None,
            scale: 1.0,
            increment: None,
            render_scale: 1.0,
            eye_logged: None,
            body: body::Body::default(),
            default_gui: None,
            backdrop: backdrop::Backdrop::new(o.cube),
            shown: 0,
            empty: 0,
            reported: std::time::Instant::now(),
        })
    }

    /// The runtime's events: starts and stops the session as the headset says.
    fn events(&mut self) {
        let Some(run) = self.run.as_mut() else { return };
        let mut buffer = xr::EventDataBuffer::new();
        while let Ok(Some(event)) = self.opened.instance.poll_event(&mut buffer) {
            match event {
                xr::Event::SessionStateChanged(change) => {
                    let state = change.state();
                    log::info!("Starling VR: session {state:?}");
                    match state {
                        xr::SessionState::READY => {
                            match run.session.begin(xr::ViewConfigurationType::PRIMARY_STEREO) {
                                Ok(_) => {
                                    run.running = true;
                                    if self.opened.refresh {
                                        refresh_rate(&run.session);
                                    }
                                }
                                Err(e) => log::warn!("Starling VR: begin: {e}"),
                            }
                        }
                        xr::SessionState::STOPPING => {
                            run.running = false;
                            let _ = run.session.end();
                        }
                        xr::SessionState::EXITING | xr::SessionState::LOSS_PENDING => {
                            run.running = false;
                        }
                        _ => {}
                    }
                }
                xr::Event::ReferenceSpaceChangePending(_) => run.panel = None,
                xr::Event::InstanceLossPending(_) => run.running = false,
                _ => {}
            }
        }
    }
}

/// How far the head may lean from where the player stands, in metres (blocks), before the
/// player's spot follows it; how far it may go down (crouching) and up.
const DOWN: f32 = 0.8;
const UP: f32 = 0.2;
/// One snap turn without a mod's `ext::Layout::turn_increment`, in degrees (Vivecraft's
/// default `worldRotationIncrement`).
const SNAP: f32 = 45.0;
/// Vivecraft's smooth turn (`worldRotationIncrement` 0): `10 * x` degrees each client tick
/// (`MCVR.processBindings`, run from `Minecraft.tick`), 20 ticks a second.
const SMOOTH_PER_TICK: f32 = 10.0;
const TICKS_PER_SECOND: f32 = 20.0;
/// The centre eye's height in a seated room (Vivecraft's `MCVR.resetPosition`: `originOffset`
/// puts the centre eye at y 1.62).
const SEATED_EYE: f32 = 1.62;

/// The eyes' swapchains, the size of the game's picture.
struct Stereo {
    eyes: Vec<Window>,
}

/// A stereo frame being drawn: begun, its eyes located.
struct StereoFrame {
    time: xr::Time,
    views: Vec<xr::View>,
    eye: usize,
}

impl XrFrames for Bridge {
    fn stereo(&mut self, window: [u32; 2]) -> Option<[xr_bridge::Eye; 2]> {
        let run = self.run.as_mut()?;
        if !run.running {
            input::set_head_look(None);
            run.anchor = None;
            run.body = body::Body::default();
            run.default_gui = None;
            return None;
        }
        let blend = self.opened.blend;
        let o = &self.opened;
        let eye = eye_size(o.recommended, o.max, window, run.render_scale);
        if run.eye_logged != Some(eye) {
            run.eye_logged = Some(eye);
            log::info!(
                "Starling VR: eye size {}x{} (recommended {}x{}, at most {}x{}, window {}x{}, render scale {:.2})",
                eye[0],
                eye[1],
                o.recommended[0],
                o.recommended[1],
                o.max[0],
                o.max[1],
                window[0],
                window[1],
                run.render_scale
            );
        }
        match run.begin_stereo(blend, window, eye) {
            Ok(eyes) => eyes,
            Err(err) => {
                log::warn!("Starling VR: stereo frame: {err}");
                None
            }
        }
    }

    fn set_eye(&mut self, eye: usize) {
        if let Some(frame) = self.run.as_mut().and_then(|r| r.stereo_frame.as_mut()) {
            frame.eye = eye;
        }
    }

    fn record(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        image: &wgpu::Texture,
    ) -> bool {
        if self.failed {
            return false;
        }
        if self.run.is_none() {
            match self.session(device) {
                Ok(run) => self.run = Some(run),
                Err(err) => {
                    log::error!("Starling VR: {err}; no VR frames");
                    self.failed = true;
                    HEADSET.store(false, Ordering::Relaxed);
                    return false;
                }
            }
        }
        self.events();
        let blend = self.opened.blend;
        let Some(run) = self.run.as_mut() else { return false };
        if run.stereo_frame.is_some() {
            return match run.record_eye(device, encoder, image) {
                Ok(()) => true,
                Err(err) => {
                    log::warn!("Starling VR: eye: {err}");
                    false
                }
            };
        }
        if !run.running {
            // Not shown: keep the game from spinning.
            std::thread::sleep(Duration::from_millis(20));
            return false;
        }
        match run.frame(device, encoder, image, blend) {
            Ok(drawn) => drawn,
            Err(err) => {
                log::warn!("Starling VR: frame: {err}");
                false
            }
        }
    }

    fn submitted(&mut self) {
        let blend = self.opened.blend;
        if let Some(run) = self.run.as_mut()
            && run.stereo_frame.is_some()
        {
            if let Err(err) = run.end_eye(blend) {
                log::warn!("Starling VR: end eye: {err}");
                run.stereo_frame = None;
            }
            return;
        }
        if let Some(run) = self.run.as_mut()
            && let Err(err) = run.end(blend)
        {
            log::warn!("Starling VR: end frame: {err}");
        }
    }
}

/// A pose in the room, for a VR mod.
fn ext_pose(pose: xr::Posef) -> ext::Pose {
    let (p, q) = (pose.position, pose.orientation);
    ext::Pose { position: [p.x, p.y, p.z], rotation: [q.x, q.y, q.z, q.w] }
}

/// The controllers for a VR mod: the right one first.
fn ext_controllers(hands: &[Option<xr::Posef>; 2]) -> [Option<ext::Pose>; 2] {
    [hands[1].map(ext_pose), hands[0].map(ext_pose)]
}

fn xr_vec(v: [f32; 3]) -> xr::Vector3f {
    xr::Vector3f { x: v[0], y: v[1], z: v[2] }
}

fn xr_quat(q: [f32; 4]) -> xr::Quaternionf {
    xr::Quaternionf { x: q[0], y: q[1], z: q[2], w: q[3] }
}

/// Where `aim`'s ray (its -z) meets `quad`, in the GUI's `pixels`.
fn ray_on_quad(aim: xr::Posef, quad: &ext::Quad, pixels: [u32; 2]) -> Option<[f64; 2]> {
    let dir = math::rotate(aim.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: -1.0 });
    let rotation = xr_quat(quad.rotation);
    let normal = math::rotate(rotation, xr::Vector3f { x: 0.0, y: 0.0, z: 1.0 });
    let denom = dir.x * normal.x + dir.y * normal.y + dir.z * normal.z;
    if denom.abs() < 1e-6 {
        return None;
    }
    let (c, o) = (quad.position, aim.position);
    let t = ((c[0] - o.x) * normal.x + (c[1] - o.y) * normal.y + (c[2] - o.z) * normal.z) / denom;
    if t <= 0.0 {
        return None;
    }
    let hit = xr::Vector3f { x: o.x + dir.x * t - c[0], y: o.y + dir.y * t - c[1], z: o.z + dir.z * t - c[2] };
    let local = math::rotate(math::conjugate(rotation), hit);
    let u = local.x / quad.size[0] + 0.5;
    let v = 0.5 - local.y / quad.size[1];
    ((0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v))
        .then(|| [f64::from(u) * f64::from(pixels[0]), f64::from(v) * f64::from(pixels[1])])
}

/// The room's turn into the game's axes: about y so its forward (-z) faces the game's yaw
/// `turn` (yaw 0 faces +z, yaw 90 faces -x).
fn world_turn(turn: f32) -> xr::Quaternionf {
    let phi = std::f32::consts::PI - turn.to_radians();
    xr::Quaternionf { x: 0.0, y: (phi * 0.5).sin(), z: 0.0, w: (phi * 0.5).cos() }
}

fn xr_pose(position: [f32; 3], rotation: [f32; 4]) -> xr::Posef {
    xr::Posef { position: xr_vec(position), orientation: xr_quat(rotation) }
}

/// A quad `distance` ahead of the head, turned to face it about y only, `drop` metres lower.
fn quad_ahead(head: xr::Posef, distance: f32, drop: f32, width: f32, aspect: f32) -> ext::Quad {
    let f = math::rotate(head.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: -1.0 });
    let yaw = (-f.x).atan2(-f.z);
    let p = head.position;
    ext::Quad {
        position: [p.x - yaw.sin() * distance, p.y - drop, p.z - yaw.cos() * distance],
        rotation: [0.0, (yaw * 0.5).sin(), 0.0, (yaw * 0.5).cos()],
        size: [width, width * aspect],
        alpha: 1.0,
    }
}

impl Run {
    /// Begins a stereo frame: waits for the headset, turns the view, reads the controllers and
    /// locates the eyes, in the game's world axes.
    /// `window`: the game's window, the GUI's picture; `eye_size`: each eye's (`eye_size`).
    fn begin_stereo(
        &mut self,
        blend: xr::EnvironmentBlendMode,
        window: [u32; 2],
        eye_size: [u32; 2],
    ) -> xr::Result<Option<[xr_bridge::Eye; 2]>> {
        // A frame left begun (a draw that failed between the eyes) ends first.
        if let Some(frame) = self.stereo_frame.take() {
            self.stream.end(frame.time, blend, &[])?;
        }
        if let Some(time) = self.pending.take() {
            self.stream.end(time, blend, &[])?;
        }
        let state = self.waiter.wait()?;
        self.stream.begin()?;
        let time = state.predicted_display_time;
        self.recentre(time);
        self.apply_seated();
        // The world is up: no menus' backdrop behind it.
        self.backdrop.hide();
        // A screen over the world goes on a quad in the room, and the right hand's ray on it is
        // the mouse: where a VR mod says (`ext`), else where it opened.
        let screen_open = !input::world_view();
        // The GUI's picture is the window's (the eyes have their own size, `eye_size`).
        let pixels = window;
        let aspect = pixels[1] as f32 / pixels[0].max(1) as f32;
        let head_now = self.view.locate(&self.local, time).ok().filter(|h| {
            h.location_flags.contains(
                xr::SpaceLocationFlags::POSITION_VALID | xr::SpaceLocationFlags::ORIENTATION_VALID,
            )
        });
        let modded = ext::has_extension();
        let (screen, block) = ext::screen();
        // The container's block in the room: from the game's camera (the anchor's room point)
        // back through the turn and the scale.
        let target_block = block.zip(self.anchor).map(|(b, anchor)| {
            let back = math::rotate(
                math::conjugate(world_turn(self.turn)),
                xr::Vector3f { x: b[0] / self.scale, y: b[1] / self.scale, z: b[2] / self.scale },
            );
            [anchor.x + back.x, anchor.y + back.y, anchor.z + back.z]
        });
        let mut frame = ext::Frame {
            hmd: head_now.map(|h| ext_pose(h.pose)).unwrap_or_default(),
            controllers: ext_controllers(&self.controls.scene.hands),
            standing: self.standing,
            anchor: self.anchor.map(|a| [a.x, a.y, a.z]),
            yaw: self.turn,
            world_scale: self.scale,
            frame: self.published,
            screen_open,
            pixels,
            aspect,
            // A mod's trackers know the body's sneak (`body` is off then).
            sneaking: !modded && body::body_motion().sneak,
            in_menu_room: false,
            screen,
            target_block: screen_open.then_some(target_block).flatten(),
            play_area: self.play_area,
            ..ext::Frame::default()
        };
        if head_now.is_some() {
            ext::with(|e| e.begin(&frame));
        }
        if !screen_open {
            self.default_gui = None;
        } else if self.default_gui.is_none()
            && let Some(head) = head_now
        {
            self.default_gui = Some(quad_ahead(head.pose, DISTANCE, 0.0, WIDTH, aspect));
        }
        let default_gui = self.default_gui;
        let mut gui_mouse = |hands: &[Option<xr::Posef>; 2]| {
            head_now?;
            if modded {
                let mut f = frame;
                f.controllers = ext_controllers(hands);
                ext::with(|e| e.gui_cursor(&f)).flatten()
            } else {
                ray_on_quad(hands[1]?, default_gui.as_ref()?, pixels)
            }
        };
        if let Err(err) = self.controls.update(
            &self.session,
            &self.local,
            time,
            None,
            [1.0, 1.0],
            pixels,
            screen_open.then_some(&mut gui_mouse as input::GuiMouse<'_>),
        ) {
            log::debug!("Starling VR: controllers: {err}");
        }
        // The right stick turns: Vivecraft's `vivecraft.key.rotateAxis` (oculus_defaults.json:
        // the right joystick's position, in-game bindings only), `MCVR.processBindings`. A
        // turn right is Vivecraft's `worldRotation -= ...`, here the game's yaw growing. With
        // the mod's hands reversed, the left stick (oculus_defaults_reversed.json).
        let turn_stick = if self.controls.reverse_hands {
            self.controls.left_stick
        } else {
            self.controls.right_stick
        };
        let [x, y] = if screen_open { [0.0, 0.0] } else { turn_stick };
        let now = std::time::Instant::now();
        let dt = self
            .turned_at
            .map_or(0.0, |at| now.duration_since(at).as_secs_f32().min(0.1));
        self.turned_at = Some(now);
        // `VRInputAction.isButtonPressed` for a vector2: either axis past 0.5.
        let pressed = x.abs() > 0.5 || y.abs() > 0.5;
        match self.increment.unwrap_or(SNAP) {
            // Smooth: `worldRotation -= 10 * x` each tick (`getAxis2DUseTracked`).
            // Guess: spread over the frames at 20 ticks a second.
            increment if increment == 0.0 => {
                if x != 0.0 {
                    self.turn = (self.turn + SMOOTH_PER_TICK * TICKS_PER_SECOND * x * dt)
                        .rem_euclid(360.0);
                }
            }
            // Snap: on the press (`consumeClick`), if x is past 0.5 (`Math.abs(f5) > 0.5F`).
            increment => {
                if pressed && !self.turn_latched && x.abs() > 0.5 {
                    self.turn = (self.turn + increment * x.signum()).rem_euclid(360.0);
                }
            }
        }
        self.turn_latched = pressed;
        let (flags, views) =
            self.session
                .locate_views(xr::ViewConfigurationType::PRIMARY_STEREO, time, &self.local)?;
        let head = self.view.locate(&self.local, time)?;
        let valid = xr::SpaceLocationFlags::POSITION_VALID | xr::SpaceLocationFlags::ORIENTATION_VALID;
        if views.len() < 2
            || !flags.contains(xr::ViewStateFlags::POSITION_VALID | xr::ViewStateFlags::ORIENTATION_VALID)
            || !head.location_flags.contains(valid)
        {
            self.stream.end(time, blend, &[])?;
            return Ok(None);
        }
        // The headset's LOCAL space in the game's axes: turned about y so its forward (-z)
        // faces the game's yaw `turn` (yaw 0 faces +z, yaw 90 faces -x).
        let world = world_turn(self.turn);
        // Roomscale (Vivecraft's VRPlayer.doPlayerMoveInRoom): the anchor is the room's spot
        // under the player. The game moves the player as the head walks from it
        // (`room_offset`) and hands back how far it got (`room_moved`); what a wall stopped
        // stays between them, the head past the player as in Vivecraft.
        let h = head.pose.position;
        let tips = self.controls.scene.hands.map(|pose| {
            let tip = math::transform(pose?, xr::Vector3f { x: 0.0, y: 0.0, z: -body::TIP });
            Some([tip.x, tip.y, tip.z])
        });
        // Starling VR's own jump/sneak/swing detector, only without a VR mod: Vivecraft runs
        // its own JumpTracker, SneakTracker and SwingTracker on the game's side, so only one is live.
        if modded {
            self.body = body::Body::default();
        } else {
            self.body.update(h.y, tips);
        }
        self.published += 1;
        frame.hmd = ext_pose(head.pose);
        frame.eyes = [ext_pose(views[0].pose), ext_pose(views[1].pose)];
        frame.controllers = ext_controllers(&self.controls.scene.hands);
        frame.frame = self.published;
        let mut anchor = self.anchor.unwrap_or(h);
        // A room metre is `scale` blocks (Vivecraft's `worldScale`): the head's walk in the room
        // moves the player that many times as far, and the game's move goes back divided.
        let scale = self.scale;
        input::update_room(|[mx, mz]| {
            if mx != 0.0 || mz != 0.0 {
                let back = math::rotate(
                    math::conjugate(world),
                    xr::Vector3f { x: mx / scale, y: 0.0, z: mz / scale },
                );
                anchor.x += back.x;
                anchor.z += back.z;
            }
            let walked = math::rotate(
                world,
                xr::Vector3f { x: (h.x - anchor.x) * scale, y: 0.0, z: (h.z - anchor.z) * scale },
            );
            Some([walked.x, walked.z])
        });
        // Each eye's place from the middle between them, along the head's x axis.
        let (p0, p1) = (views[0].pose.position, views[1].pose.position);
        let half = math::rotate(
            math::conjugate(head.pose.orientation),
            xr::Vector3f {
                x: (p1.x - p0.x) * 0.5,
                y: (p1.y - p0.y) * 0.5,
                z: (p1.z - p0.z) * 0.5,
            },
        )
        .x;
        // The GUI's quad: the VR mod's (Vivecraft's `GuiHandler.applyGUIModelView`), else the
        // screen where it opened and the HUD a little below the eyes, ahead.
        let layout = ext::with(|e| e.layout(&frame)).flatten().unwrap_or_else(|| ext::Layout {
            gui: if screen_open {
                self.default_gui
            } else {
                Some(quad_ahead(head.pose, 1.2, 0.25, 1.0, aspect))
            },
            cursor_valid: screen_open,
            ..ext::Layout::default()
        });
        // The mod's turn (a vehicle's, a radial menu's rotateLeft/Right), from the next frame
        // on, as a snap turn's; its turning and scale, from the next frame's stick and walk.
        if layout.turn != 0.0 && layout.turn.is_finite() {
            self.turn = (self.turn + layout.turn).rem_euclid(360.0);
        }
        self.increment = layout.turn_increment.filter(|i| i.is_finite() && *i >= 0.0);
        self.wanted_seated = layout.seated;
        self.steer = layout.steer;
        self.controls.reverse_hands = layout.reverse_hands;
        self.controls.pause_long_press = layout.pause_long_press;
        self.controls.pause_button_mod = layout.pause_button_mod;
        self.scale = layout.scale();
        // The eyes' size from the next frame on (rare: a change makes their swapchains again).
        self.render_scale = layout.render_scale();
        let scale = self.scale;
        // The room height at the game's camera: the mod's (Vivecraft: the floor at the player's
        // feet, so the camera is as high over them as the head over the floor, times the
        // scale), else near the head's own height: it follows the head down past `DOWN` (a
        // crouch) and up past `UP`, so the game's eye height stays the view's.
        anchor.y = match layout.camera_y.filter(|y| y.is_finite()) {
            Some(y) => y,
            None => anchor.y.clamp(h.y - UP, h.y + DOWN),
        };
        self.anchor = Some(anchor);
        // A point in the room from the game's camera, in the game's axes and blocks.
        let from_camera = |p: xr::Vector3f| {
            math::rotate(
                world,
                xr::Vector3f {
                    x: (p.x - anchor.x) * scale,
                    y: (p.y - anchor.y) * scale,
                    z: (p.z - anchor.z) * scale,
                },
            )
        };
        let cursor = (screen_open && layout.cursor_valid)
            .then_some(self.controls.cursor())
            .flatten()
            .map(|[x, y]| [(x / f64::from(pixels[0])) as f32, (y / f64::from(pixels[1])) as f32]);
        let panel = |view: &xr::View, quad: &ext::Quad, cursor: Option<[f32; 2]>| {
            let centre = math::inverse_transform(view.pose, xr_vec(quad.position));
            let rotation =
                math::multiply(math::conjugate(view.pose.orientation), xr_quat(quad.rotation));
            xr_bridge::GuiPanel {
                rotation: [rotation.x, rotation.y, rotation.z, rotation.w],
                centre: [centre.x, centre.y, centre.z],
                size: quad.size,
                alpha: quad.alpha,
                cursor,
            }
        };
        // The hands and held items sit on the aim poses: Vivecraft's controller pose is SteamVR's
        // "tip" component (MCVR.updateAim), and QuestCraft's OpenXR port reads the aim pose into
        // it (MCOpenXR: `aimSpace` to `controllerPose`; the grip gives only `handRotation`). Its
        // arm ends there and runs 0.3 m back along +z through the controller, and its item
        // offsets (`xr_hand::item` in the game) are measured from it. Guess: with only the grip
        // tracked, the grip stands in (its -z tilts up from the aim's by the grip's angle).
        let grips = self.controls.scene.grips;
        let aims = self.controls.scene.hands;
        let hand_poses = [0, 1].map(|i| {
            let pose = aims[i].or(grips[i])?;
            let r = math::multiply(world, pose.orientation);
            let o = from_camera(pose.position);
            Some(([r.x, r.y, r.z, r.w], [o.x, o.y, o.z]))
        });
        let eyes = [0, 1].map(|i| {
            let view = &views[i];
            let rotation = math::multiply(world, view.pose.orientation);
            let offset = from_camera(view.pose.position);
            xr_bridge::Eye {
                rotation: [rotation.x, rotation.y, rotation.z, rotation.w],
                offset: [offset.x, offset.y, offset.z],
                tangents: [
                    view.fov.angle_left.tan(),
                    view.fov.angle_right.tan(),
                    view.fov.angle_up.tan(),
                    view.fov.angle_down.tan(),
                ],
                side: if i == 0 { -half } else { half },
                radial: layout.overlay.map(|quad| panel(view, &quad, None)),
                gui: layout.gui.map(|quad| panel(view, &quad, cursor)),
                hands: hand_poses,
                size: eye_size,
            }
        });
        // Where the head looks, as the game's yaw and pitch, for the player to face it.
        let forward = math::rotate(head.pose.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: -1.0 });
        let yaw = self.turn - (-forward.x).atan2(-forward.z).to_degrees();
        let pitch = -forward.y.clamp(-1.0, 1.0).asin().to_degrees();
        input::set_head_look(Some(((yaw + 180.0).rem_euclid(360.0) - 180.0, pitch)));
        // The controllers' aims in the game's axes, from the camera as the eyes are.
        let aims = self.controls.scene.hands.map(|pose| {
            let pose = pose?;
            let offset = from_camera(pose.position);
            let dir = math::rotate(
                math::multiply(world, pose.orientation),
                xr::Vector3f { x: 0.0, y: 0.0, z: -1.0 },
            );
            Some(input::Aim {
                offset: [offset.x, offset.y, offset.z],
                dir: [dir.x, dir.y, dir.z],
            })
        });
        input::set_hand_aims(aims);
        // The left stick walks where the left controller points (Vivecraft's default), or where
        // the mod says (the right one, or the head).
        let steer_pose = match self.steer {
            ext::Steer::LeftHand => self.controls.scene.hands[0],
            ext::Steer::RightHand => self.controls.scene.hands[1],
            ext::Steer::Head => Some(head.pose),
        };
        if let Some(pose) = steer_pose {
            let f = math::rotate(pose.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: -1.0 });
            if f.x.abs() + f.z.abs() > 1e-3 {
                let heading = |v: xr::Vector3f| (-v.x).atan2(-v.z);
                input::steer(heading(f) - heading(forward));
            }
        }
        self.stereo_frame = Some(StereoFrame {
            time,
            views,
            eye: 0,
        });
        Ok(Some(eyes))
    }

    /// Vivecraft's seated room (`ext::Layout::seated`), or back to the standing one, at a frame's
    /// start. Vivecraft's seated mode reads the poses plus `originOffset`, which
    /// `MCVR.resetPosition` sets so the centre eye is at (0, 1.62, 0): here the LOCAL space (the
    /// head where the runtime last re-centred) taken 1.62 m lower. Standing it is STAGE again.
    fn apply_seated(&mut self) {
        if self.wanted_seated == self.seated {
            return;
        }
        let (kind, pose) = if self.wanted_seated {
            (
                xr::ReferenceSpaceType::LOCAL,
                xr::Posef {
                    orientation: xr::Quaternionf::IDENTITY,
                    position: xr::Vector3f { x: 0.0, y: -SEATED_EYE, z: 0.0 },
                },
            )
        } else if self.stage {
            (xr::ReferenceSpaceType::STAGE, xr::Posef::IDENTITY)
        } else {
            (xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY)
        };
        match self.session.create_reference_space(kind, pose) {
            Ok(local) => {
                self.local = local;
                self.room_kind = kind;
                self.room_pose = pose;
                self.seated = self.wanted_seated;
                self.standing = self.seated || kind == xr::ReferenceSpaceType::STAGE;
                self.anchor = None;
                self.panel = None;
                self.default_gui = None;
                log::info!("Starling VR: {} room ({kind:?})", if self.seated { "seated" } else { "standing" });
            }
            Err(err) => {
                log::warn!("Starling VR: seated room: {err}");
                self.wanted_seated = self.seated;
            }
        }
    }

    /// A re-centre asked for (`reset_origin`): the room's space moved under the head, facing
    /// where it looks, with the game's heading kept (`turn`) and the player's spot, the window and
    /// the screen's quad placed again. Waits for a frame the head is tracked in.
    fn recentre(&mut self, time: xr::Time) {
        if !RESET_ORIGIN.load(Ordering::SeqCst) {
            return;
        }
        let Some(head) = self.view.locate(&self.local, time).ok().filter(|h| {
            h.location_flags.contains(
                xr::SpaceLocationFlags::POSITION_VALID | xr::SpaceLocationFlags::ORIENTATION_VALID,
            )
        }) else {
            return;
        };
        RESET_ORIGIN.store(false, Ordering::SeqCst);
        // The head on the floor (or at the LOCAL space's height), turned about y only.
        let yaw = math::yaw(head.pose.orientation);
        let under = xr::Posef {
            orientation: xr::Quaternionf { x: 0.0, y: (yaw * 0.5).sin(), z: 0.0, w: (yaw * 0.5).cos() },
            // Seated (`MCVR.resetPosition`): the head goes to 1.62 m over the room's y 0.
            position: xr::Vector3f {
                x: head.pose.position.x,
                y: if self.seated { head.pose.position.y - SEATED_EYE } else { 0.0 },
                z: head.pose.position.z,
            },
        };
        let room_pose = math::compose(self.room_pose, under);
        match self.session.create_reference_space(self.room_kind, room_pose) {
            Ok(local) => {
                self.local = local;
                self.room_pose = room_pose;
                // The game's yaw the head faces stays: it now faces the room's -z.
                self.turn = (self.turn - yaw.to_degrees()).rem_euclid(360.0);
                self.anchor = None;
                self.panel = None;
                self.default_gui = None;
                log::info!("Starling VR: origin reset to the head (turned {:.0} degrees)", yaw.to_degrees());
            }
            Err(err) => log::warn!("Starling VR: origin reset: {err}"),
        }
    }

    /// Copies the eye the game just drew into its swapchain (and, with the second, draws the
    /// controllers).
    fn record_eye(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        image: &wgpu::Texture,
    ) -> xr::Result<()> {
        let size = image.size();
        if !self.stereo.as_ref().is_some_and(|s| {
            s.eyes[0].width == size.width && s.eyes[0].height == size.height
        }) {
            self.stereo = None;
            let (raw, format) = pick_format(&self.session)?;
            let mut eyes = Vec::new();
            for eye in 0..2 {
                let swapchain = self.session.create_swapchain(&xr::SwapchainCreateInfo {
                    create_flags: xr::SwapchainCreateFlags::EMPTY,
                    usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                        | xr::SwapchainUsageFlags::SAMPLED,
                    format: raw,
                    sample_count: 1,
                    width: size.width,
                    height: size.height,
                    face_count: 1,
                    array_size: 1,
                    mip_count: 1,
                })?;
                let images = swapchain
                    .enumerate_images()?
                    .into_iter()
                    .enumerate()
                    .map(|(i, raw)| wrap(device, raw, format, size.width, size.height, 100 + eye * 10 + i))
                    .collect();
                eyes.push(Window {
                    swapchain,
                    images,
                    format,
                    width: size.width,
                    height: size.height,
                });
            }
            log::info!("Starling VR: eyes {}x{} as {format:?}", size.width, size.height);
            self.stereo = Some(Stereo { eyes });
        }
        let Some(frame) = &self.stereo_frame else { return Ok(()) };
        let (eye, time) = (frame.eye.min(1), frame.time);
        let Some(stereo) = self.stereo.as_mut() else { return Ok(()) };
        let window = &mut stereo.eyes[eye];
        let index = window.swapchain.acquire_image()?;
        window.swapchain.wait_image(xr::Duration::INFINITE)?;
        let target = &window.images[index as usize];
        let format = window.format;
        if !self.blit.as_ref().is_some_and(|b| b.fits(image, format)) {
            self.blit = Some(Blit::new(device, image, format));
        }
        if let Some(blit) = &self.blit {
            blit.record(device, encoder, image, target, None);
        }
        if eye == 1 {
            if self.hands.is_none() && !self.hands_failed {
                match pick_format(&self.session)
                    .and_then(|(raw, format)| hands::Hands::new(&self.session, device, raw, format))
                {
                    Ok(hands) => self.hands = Some(hands),
                    Err(err) => {
                        log::warn!("Starling VR: no controllers drawn: {err}");
                        self.hands_failed = true;
                    }
                }
            }
            // In the world the controllers show only where Vivecraft shows its menu hand
            // (`LevelRenderer.renderLevel`'s `menuHandleft` / `menuhandright`): a screen open,
            // or the mod's own (the keyboard; the main hand on the hotbar, `menu_hands`).
            let mut scene = self.controls.scene;
            let screen_open = !input::world_view();
            let menu_hands = xr_bridge::view_options().menu_hands;
            scene.show = [screen_open || menu_hands[0], screen_open || menu_hands[1]];
            if let Some(hands) = &mut self.hands
                && let Err(err) = hands.record(&self.session, &self.local, time, device, encoder, &scene)
            {
                log::debug!("Starling VR: controllers: {err}");
            }
        }
        Ok(())
    }

    /// Gives an eye back to the runtime once the game submitted it; after the second, shows the
    /// frame.
    fn end_eye(&mut self, blend: xr::EnvironmentBlendMode) -> xr::Result<()> {
        let Some(frame) = &self.stereo_frame else { return Ok(()) };
        let eye = frame.eye.min(1);
        if let Some(stereo) = self.stereo.as_mut() {
            stereo.eyes[eye].swapchain.release_image()?;
        }
        if eye == 0 {
            return Ok(());
        }
        let Some(frame) = self.stereo_frame.take() else { return Ok(()) };
        let Some(stereo) = self.stereo.as_ref() else {
            return self.stream.end(frame.time, blend, &[]);
        };
        let views: Vec<_> = stereo
            .eyes
            .iter()
            .zip(&frame.views)
            .map(|(eye, view)| {
                xr::CompositionLayerProjectionView::new()
                    .pose(view.pose)
                    .fov(view.fov)
                    .sub_image(
                        xr::SwapchainSubImage::new()
                            .swapchain(&eye.swapchain)
                            .image_rect(xr::Rect2Di {
                                offset: xr::Offset2Di { x: 0, y: 0 },
                                extent: xr::Extent2Di {
                                    width: eye.width as i32,
                                    height: eye.height as i32,
                                },
                            }),
                    )
            })
            .collect();
        let world = xr::CompositionLayerProjection::new()
            .space(&self.local)
            .views(&views);
        self.shown += 1;
        let drawn = match &mut self.hands {
            Some(hands) => hands.release()?,
            None => false,
        };
        let Some(hands) = self.hands.as_ref().filter(|_| drawn) else {
            return self.stream.end(frame.time, blend, &[&world]);
        };
        let hand_views = hands.views();
        let controllers = xr::CompositionLayerProjection::new()
            .space(&self.local)
            .layer_flags(xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA)
            .views(&hand_views);
        self.stream.end(frame.time, blend, &[&world, &controllers])
    }

    /// Waits for the headset's frame, reads the controllers and copies the game's picture into
    /// the window. True when the frame waits for [`Run::end`] after the game's submit.
    fn frame(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        image: &wgpu::Texture,
        blend: xr::EnvironmentBlendMode,
    ) -> xr::Result<bool> {
        let state = self.waiter.wait()?;
        self.stream.begin()?;
        let time = state.predicted_display_time;
        self.recentre(time);
        self.apply_seated();
        if self.panel.is_none()
            && let Ok(head) = self.view.locate(&self.local, time)
            && head.location_flags.contains(
                xr::SpaceLocationFlags::POSITION_VALID | xr::SpaceLocationFlags::ORIENTATION_VALID,
            )
        {
            let pose = math::panel_pose(head.pose, DISTANCE);
            log::info!(
                "Starling VR: window placed at {:?} (head at {:?})",
                pose.position,
                head.pose.position
            );
            self.panel = Some(pose);
        }
        if self.reported.elapsed() >= Duration::from_secs(10) {
            self.reported = std::time::Instant::now();
            log::info!(
                "Starling VR: {} frames with the window, {} without (should render {}, placed {})",
                self.shown,
                self.empty,
                state.should_render,
                self.panel.is_some()
            );
        }
        let size = image.size();
        let aspect = size.height as f32 / size.width.max(1) as f32;
        let mut panel_size = [WIDTH, WIDTH * aspect];
        // A VR mod places the title screens' window and asks for its room around it
        // (Vivecraft's `GuiHandler` in the menu room, `renderJrbuddasAwesomeMainMenuRoomNew`).
        let modded = ext::has_extension();
        if !modded {
            self.backdrop.set_room(None);
        }
        if modded
            && let Ok(head) = self.view.locate(&self.local, time)
            && head.location_flags.contains(
                xr::SpaceLocationFlags::POSITION_VALID | xr::SpaceLocationFlags::ORIENTATION_VALID,
            )
        {
            self.published += 1;
            let frame = ext::Frame {
                hmd: ext_pose(head.pose),
                eyes: [ext_pose(head.pose); 2],
                controllers: ext_controllers(&self.controls.scene.hands),
                standing: self.standing,
                anchor: None,
                yaw: self.turn,
                world_scale: 1.0,
                frame: self.published,
                screen_open: true,
                pixels: [size.width, size.height],
                aspect,
                sneaking: false,
                in_menu_room: true,
                screen: ext::screen().0,
                target_block: None,
                play_area: self.play_area,
            };
            ext::with(|e| e.begin(&frame));
            if let Some(layout) = ext::with(|e| e.layout(&frame)).flatten() {
                self.wanted_seated = layout.seated;
                self.steer = layout.steer;
                self.controls.reverse_hands = layout.reverse_hands;
                self.controls.pause_long_press = layout.pause_long_press;
                self.controls.pause_button_mod = layout.pause_button_mod;
                self.backdrop.set_room(layout.menu_room);
                if let Some(quad) = layout.gui
                    && quad.size.iter().all(|v| v.is_finite() && *v > 0.0)
                {
                    self.panel = Some(xr_pose(quad.position, quad.rotation));
                    panel_size = quad.size;
                }
            }
        }
        self.panel_size = Some(panel_size);
        if let Err(err) = self.controls.update(
            &self.session,
            &self.local,
            time,
            self.panel,
            panel_size,
            [size.width, size.height],
            None,
        ) {
            log::debug!("Starling VR: controllers: {err}");
        }
        if !state.should_render || self.panel.is_none() {
            self.empty += 1;
            self.stream.end(time, blend, &[])?;
            return Ok(false);
        }
        if let Err(err) = self.window(device, size.width, size.height) {
            self.stream.end(time, blend, &[])?;
            return Err(err);
        }
        let Some(window) = self.window.as_mut() else {
            self.stream.end(time, blend, &[])?;
            return Ok(false);
        };
        let index = window.swapchain.acquire_image()?;
        window.swapchain.wait_image(xr::Duration::INFINITE)?;
        let target = &window.images[index as usize];
        let format = window.format;
        if !self.blit.as_ref().is_some_and(|b| b.fits(image, format)) {
            self.blit = Some(Blit::new(device, image, format));
        }
        if let Some(blit) = &self.blit {
            blit.record(device, encoder, image, target, self.controls.cursor_uv);
        }
        self.backdrop.record(&self.session, device, encoder);
        if self.hands.is_none() && !self.hands_failed {
            match pick_format(&self.session)
                .and_then(|(raw, format)| hands::Hands::new(&self.session, device, raw, format))
            {
                Ok(hands) => self.hands = Some(hands),
                Err(err) => {
                    log::warn!("Starling VR: no controllers drawn: {err}");
                    self.hands_failed = true;
                }
            }
        }
        // The menus' window (title screens, the menu room): both controllers show, as
        // Vivecraft's menu hands do in its menu room.
        let mut scene = self.controls.scene;
        scene.show = [true; 2];
        if let Some(hands) = &mut self.hands
            && let Err(err) = hands.record(&self.session, &self.local, time, device, encoder, &scene)
        {
            log::debug!("Starling VR: controllers: {err}");
        }
        self.pending = Some(time);
        Ok(true)
    }

    /// Hands the drawn window to the headset, once the game has submitted its frame.
    fn end(&mut self, blend: xr::EnvironmentBlendMode) -> xr::Result<()> {
        let Some(time) = self.pending.take() else {
            return Ok(());
        };
        let Some(window) = self.window.as_mut() else {
            return self.stream.end(time, blend, &[]);
        };
        window.swapchain.release_image()?;
        self.backdrop.release()?;
        self.shown += 1;
        let Some(pose) = self.panel else {
            return self.stream.end(time, blend, &[]);
        };
        // The panorama (or the menu room) behind the window, while the menus show.
        let backdrop = self.backdrop.layer(&self.local);
        let room = self.backdrop.room_layers(&self.local);
        let mut layers: Vec<&xr::CompositionLayerBase<'_, xr::Vulkan>> = backdrop
            .as_ref()
            // SAFETY: `backdrop` and its space and swapchain outlive the frame's end below.
            .map(|cube| unsafe { backdrop::as_layer(cube) })
            .into_iter()
            .collect();
        layers.extend(room.iter().map(|quad| &**quad));
        let rect = xr::Rect2Di {
            offset: xr::Offset2Di { x: 0, y: 0 },
            extent: xr::Extent2Di {
                width: window.width as i32,
                height: window.height as i32,
            },
        };
        let [width, height] = self
            .panel_size
            .unwrap_or([WIDTH, WIDTH * window.height as f32 / window.width.max(1) as f32]);
        let layer = xr::CompositionLayerQuad::new()
            .space(&self.local)
            .eye_visibility(xr::EyeVisibility::BOTH)
            .sub_image(
                xr::SwapchainSubImage::new()
                    .swapchain(&window.swapchain)
                    .image_rect(rect),
            )
            .pose(pose)
            .size(xr::Extent2Df { width, height });
        let drawn = match &mut self.hands {
            Some(hands) => hands.release()?,
            None => false,
        };
        layers.push(&layer);
        let Some(hands) = self.hands.as_ref().filter(|_| drawn) else {
            return self.stream.end(time, blend, &layers);
        };
        let views = hands.views();
        let controllers = xr::CompositionLayerProjection::new()
            .space(&self.local)
            .layer_flags(xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA)
            .views(&views);
        layers.push(&controllers);
        self.stream.end(time, blend, &layers)
    }

    /// The window's swapchain, made again when the game's picture changes size.
    fn window(&mut self, device: &wgpu::Device, width: u32, height: u32) -> xr::Result<()> {
        if self
            .window
            .as_ref()
            .is_some_and(|w| w.width == width && w.height == height)
        {
            return Ok(());
        }
        self.window = None;
        let (raw, format) = pick_format(&self.session)?;
        let swapchain = self.session.create_swapchain(&xr::SwapchainCreateInfo {
            create_flags: xr::SwapchainCreateFlags::EMPTY,
            usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                | xr::SwapchainUsageFlags::SAMPLED,
            format: raw,
            sample_count: 1,
            width,
            height,
            face_count: 1,
            array_size: 1,
            mip_count: 1,
        })?;
        let images = swapchain
            .enumerate_images()?
            .into_iter()
            .enumerate()
            .map(|(i, raw)| wrap(device, raw, format, width, height, i))
            .collect();
        log::info!("Starling VR: window {width}x{height} as {format:?}");
        self.window = Some(Window {
            swapchain,
            images,
            format,
            width,
            height,
        });
        Ok(())
    }
}

/// Each eye's size in pixels, as Vivecraft sizes its eye framebuffers (`VRRenderer.setupRenderConfiguration`:
/// the runtime's recommended size, times `sqrt(renderScaleFactor)` each way: the factor counts
/// pixels), at most the runtime's `max`.
///
/// `renderScaleFactor` 1 is the runtime's recommended size (Meta Quest 3: 1680x1760 per eye, its
/// log says), as Vivecraft's `VRRenderer.setupRenderConfiguration` takes SteamVR's.
fn eye_size(recommended: [u32; 2], max: [u32; 2], window: [u32; 2], render_scale: f32) -> [u32; 2] {
    // Vivecraft's base: the runtime's recommended size (a Quest 3: 1680x1760), not the panel's.
    let _ = window;
    let factor = render_scale.max(0.01).sqrt();
    std::array::from_fn(|i| {
        let base = recommended[i].max(1) as f32;
        let limit = if max[i] > 0 { max[i] } else { u32::MAX };
        ((base * factor).ceil() as u32).clamp(16, limit.max(16))
    })
}

/// The display refresh rate to ask for (XR_FB_display_refresh_rate). Guess: 72 Hz, the Quest's
/// lowest and its default: the game draws its eyes near 35 a second, so a higher rate only
/// leaves more frames to the runtime's reprojection. Vivecraft has no setting for it (SteamVR's).
const REFRESH_RATE: f32 = 72.0;

/// Logs the rates the display offers and asks for `REFRESH_RATE` where it is one of them.
fn refresh_rate(session: &xr::Session<xr::Vulkan>) {
    let rates = match session.enumerate_display_refresh_rates() {
        Ok(rates) => rates,
        Err(err) => {
            log::warn!("Starling VR: refresh rates: {err}");
            return;
        }
    };
    let now = session.get_display_refresh_rate().ok();
    log::info!("Starling VR: display refresh rates {rates:?} Hz, now {now:?}");
    if now.is_some_and(|hz| (hz - REFRESH_RATE).abs() < 0.5) {
        return;
    }
    match rates.iter().find(|hz| (**hz - REFRESH_RATE).abs() < 0.5) {
        Some(&hz) => match session.request_display_refresh_rate(hz) {
            Ok(()) => log::info!("Starling VR: asked for {hz} Hz"),
            Err(err) => log::warn!("Starling VR: {hz} Hz: {err}"),
        },
        None => log::info!("Starling VR: no {REFRESH_RATE} Hz among the display's rates"),
    }
}

/// The swapchain format, sRGB first so the compositor reads the colours as the game meant them:
/// Vulkan's (as OpenXR names it) and wgpu's.
fn pick_format(session: &xr::Session<xr::Vulkan>) -> xr::Result<(u32, wgpu::TextureFormat)> {
    let formats = session.enumerate_swapchain_formats()?;
    [
        (vk::Format::R8G8B8A8_SRGB, wgpu::TextureFormat::Rgba8UnormSrgb),
        (vk::Format::B8G8R8A8_SRGB, wgpu::TextureFormat::Bgra8UnormSrgb),
        (vk::Format::R8G8B8A8_UNORM, wgpu::TextureFormat::Rgba8Unorm),
        (vk::Format::B8G8R8A8_UNORM, wgpu::TextureFormat::Bgra8Unorm),
    ]
    .into_iter()
    .map(|(raw, format)| (raw.as_raw() as u32, format))
    .find(|(raw, _)| formats.contains(raw))
    .ok_or(xr::sys::Result::ERROR_SWAPCHAIN_FORMAT_UNSUPPORTED)
}

/// A swapchain image as a wgpu texture the blit draws into. The runtime owns its memory.
fn wrap(
    device: &wgpu::Device,
    raw: u64,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    index: usize,
) -> wgpu::Texture {
    wrap_layers(device, raw, format, width, height, 1, &format!("xr window {index}"))
}

/// A swapchain image of `layers` (a cube's six faces) as a wgpu texture, as [`wrap`].
fn wrap_layers(
    device: &wgpu::Device,
    raw: u64,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    layers: u32,
    label: &str,
) -> wgpu::Texture {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: layers,
    };
    // SAFETY: the runtime's image of this session, made on this device with these properties
    // (COLOR_ATTACHMENT | SAMPLED), and in COLOR_ATTACHMENT_OPTIMAL as OpenXR hands them over.
    unsafe {
        let texture = {
            let hal = device
                .as_hal::<wgpu::hal::api::Vulkan>()
                .expect("the session is on Vulkan");
            hal.texture_from_raw(
                vk::Image::from_raw(raw),
                &wgpu::hal::TextureDescriptor {
                    label: Some(label),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUses::COLOR_TARGET | wgpu::TextureUses::RESOURCE,
                    memory_flags: wgpu::hal::MemoryFlags::empty(),
                    view_formats: Vec::new(),
                },
                Some(Box::new(|| {})),
                wgpu::hal::vulkan::TextureMemory::External,
            )
        };
        device.create_texture_from_hal::<wgpu::hal::api::Vulkan>(
            texture,
            &wgpu::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::TextureUses::COLOR_TARGET,
        )
    }
}

/// Copies the game's picture into the window: through a copy that can be read in a shader (the
/// game's own image cannot), turning its sRGB-encoded values linear for an sRGB window.
struct Blit {
    staging: wgpu::Texture,
    staging_view: wgpu::TextureView,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    target: wgpu::TextureFormat,
}

const BLIT: &str = r"
@group(0) @binding(0) var picture: texture_2d<f32>;
// The controller's cursor on the window, in pixels (z: its radius; 0 when there is none).
@group(0) @binding(1) var<uniform> cursor: vec4<f32>;

struct Out {
    @builtin(position) position: vec4<f32>,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> Out {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: Out;
    out.position = vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
    return out;
}

// A thin grey frame: the window shows even while the game's picture is black.
fn load(position: vec4<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(picture));
    let edge = min(min(position.x, position.y), min(size.x - position.x, size.y - position.y));
    if edge < 6.0 {
        return vec4<f32>(0.5, 0.5, 0.5, 1.0);
    }
    // The cursor: a white dot with a dark rim, in the encoded values the picture holds.
    let d = distance(position.xy, cursor.xy);
    if cursor.z > 0.0 && d < cursor.z {
        if d < cursor.z * 0.7 {
            return vec4<f32>(1.0, 1.0, 1.0, 1.0);
        }
        return vec4<f32>(0.1, 0.1, 0.1, 1.0);
    }
    return textureLoad(picture, vec2<i32>(position.xy), 0);
}

@fragment
fn linear(in: Out) -> @location(0) vec4<f32> {
    let c = load(in.position);
    let low = c.rgb / 12.92;
    let high = pow((c.rgb + 0.055) / 1.055, vec3<f32>(2.4));
    return vec4<f32>(select(high, low, c.rgb <= vec3<f32>(0.04045)), 1.0);
}

@fragment
fn copy(in: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(load(in.position).rgb, 1.0);
}
";

impl Blit {
    fn new(device: &wgpu::Device, image: &wgpu::Texture, target: wgpu::TextureFormat) -> Self {
        let staging = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("xr picture"),
            size: image.size(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: image.format(),
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("xr blit"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let staging_view = staging.create_view(&wgpu::TextureViewDescriptor::default());
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("xr blit"),
            source: wgpu::ShaderSource::Wgsl(BLIT.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("xr blit"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        // The game's picture holds sRGB-encoded values in a plain format: an sRGB window would
        // encode them twice, so they go in linear.
        let fragment = if target.is_srgb() && !image.format().is_srgb() {
            "linear"
        } else {
            "copy"
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("xr blit"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(fragment),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            staging,
            staging_view,
            layout,
            pipeline,
            target,
        }
    }

    fn fits(&self, image: &wgpu::Texture, target: wgpu::TextureFormat) -> bool {
        self.target == target
            && self.staging.size() == image.size()
            && self.staging.format() == image.format()
    }

    fn record(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        image: &wgpu::Texture,
        target: &wgpu::Texture,
        cursor: Option<[f32; 2]>,
    ) {
        let size = image.size();
        // About 1/90 of the window's height: easy to see from a couple of metres.
        let cursor = cursor.map_or([0.0; 4], |uv| {
            [
                uv[0] * size.width as f32,
                uv[1] * size.height as f32,
                (size.height as f32 / 90.0).max(6.0),
                0.0,
            ]
        });
        let bytes: Vec<u8> = cursor.iter().flat_map(|f| f.to_ne_bytes()).collect();
        let buffer = wgpu::util::DeviceExt::create_buffer_init(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("xr cursor"),
                contents: &bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            },
        );
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("xr blit"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&self.staging_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: buffer.as_entire_binding(),
                },
            ],
        });
        encoder.copy_texture_to_texture(
            image.as_image_copy(),
            self.staging.as_image_copy(),
            image.size(),
        );
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("xr blit"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
