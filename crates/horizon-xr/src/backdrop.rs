//! The menus' backdrop: what is around the floating window before a world is up.
//!
//! With a VR mod that asks for it (`ext::Layout::menu_room`), Vivecraft's menu room: a box of
//! dirt around the play area (`GameRenderer.renderJrbuddasAwesomeMainMenuRoomNew`, which
//! Vivecraft 1.18 always shows as its menu world is stubbed out). It is six quad layers on one
//! static image filled once, so the runtime draws it and it costs the game nothing per frame.
//!
//! Else the title panorama as a cube around the player (QuestCraft's panorama), an
//! XR_KHR_composition_layer_cube layer: its slow turn is only the layer's orientation. Without
//! the extension that backdrop stays black.
//!
//! The faces are the game's own (`horizon_client_render::gfx::panorama::Faces`): the ones the
//! game hands over ([`set_menu_backdrop`]), else vanilla's from the prepared resources. The
//! room's dirt is vanilla's `textures/block/dirt.png` from the prepared resources.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use horizon_client_render::gfx::panorama::Faces;

use crate::ext::MenuRoom;
use horizon_client_render::resource_source::ResourceSource;
use openxr as xr;

/// The largest cube face kept, in pixels: about 11 per degree, under the headset's ~20 but
/// 24 MiB, not 96, for a 2048 pack.
const MAX_SIDE: u32 = 1024;
/// How fast it turns, in degrees a second: half the title screen's (`panorama::Rotation`),
/// gentler with the whole view turning.
const SPIN: f32 = 1.0;
/// How long after the last stereo frame it stays hidden: a world's odd flat frame (a
/// screenshot) does not bring it back.
const WORLD_GRACE: Duration = Duration::from_secs(1);

static FACES: Mutex<Option<Arc<Faces>>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The panorama the menus' backdrop shows from now on: the game's current title artwork (its
/// resource packs' over vanilla's). Without it the backdrop is vanilla's.
pub fn set_menu_backdrop(faces: Arc<Faces>) {
    *FACES.lock().unwrap_or_else(PoisonError::into_inner) = Some(faces);
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

/// The faces to show: the game's, else vanilla's from the prepared resources (android.rs's
/// `--resources`). None for the one-colour placeholder of a game with no panorama.
fn faces() -> Option<(u32, Vec<u8>)> {
    let given = FACES.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let faces = given.unwrap_or_else(|| {
        let private = std::env::var_os("HORIZON_PRIVATE").unwrap_or_default();
        let vanilla = ResourceSource::directory(std::path::PathBuf::from(private).join("resources"));
        Arc::new(Faces::load(&vanilla, &vanilla))
    });
    (faces.size > 1).then(|| (faces.size, faces.texels()))
}

/// Vanilla's dirt (`textures/block/dirt.png`, what Vivecraft 1.18's `Screen.BACKGROUND_LOCATION`
/// shows) from the prepared resources: its size and RGBA texels.
fn dirt() -> Option<(u32, u32, Vec<u8>)> {
    let private = std::env::var_os("HORIZON_PRIVATE").unwrap_or_default();
    let vanilla = ResourceSource::directory(std::path::PathBuf::from(private).join("resources"));
    let file = vanilla.read("assets/minecraft/textures/block/dirt.png").ok()?;
    let (w, h, texels) = horizon_client_render::hud::decode_bytes(&file).ok()?;
    (w > 0 && h > 0 && texels.len() >= (w * h * 4) as usize).then_some((w, h, texels))
}

/// The menu room's image, at most this many pixels a side.
const ROOM_MAX_SIDE: u32 = 2048;
/// Pixels a dirt texel takes at most (16-texel tiles 4 a metre: 4 makes 256 pixels a metre).
const ROOM_UPSCALE: f32 = 4.0;

/// The menu room's faces tiled with `dirt` (each starting a tile at a corner, as Vivecraft's
/// UVs do), shaded: floor (width x depth), x wall (width x height), z wall (depth x height),
/// stacked. Its size and texels, and each part's rectangle.
fn room_texels(shape: MenuRoom, dirt: &(u32, u32, Vec<u8>)) -> (u32, u32, Vec<u8>, [xr::Rect2Di; 3]) {
    let (tw, th, texels) = dirt;
    let [w, d] = shape.size;
    let h = shape.height;
    let tiles = if shape.tiles_per_metre > 0.0 { shape.tiles_per_metre } else { 4.0 };
    // Pixels a metre: a few a dirt texel, the whole image under the cap.
    let wanted = tiles * *tw as f32 * ROOM_UPSCALE;
    let (iw_m, ih_m) = (w.max(d), d + 2.0 * h);
    let ppm = wanted.min(ROOM_MAX_SIDE as f32 / iw_m.max(ih_m)).max(1.0);
    let px = |m: f32| ((m * ppm).round() as u32).max(1);
    let parts = [(w, d), (w, h), (d, h)];
    let mut rects = [xr::Rect2Di::default(); 3];
    let mut y = 0;
    let mut width = 0;
    for (i, (mw, mh)) in parts.iter().enumerate() {
        let (pw, ph) = (px(*mw), px(*mh));
        rects[i] = xr::Rect2Di {
            offset: xr::Offset2Di { x: 0, y: y as i32 },
            extent: xr::Extent2Di { width: pw as i32, height: ph as i32 },
        };
        y += ph;
        width = width.max(pw);
    }
    let height = y;
    let shade = shape.shade.clamp(0.0, 1.0);
    let mut out = vec![0u8; (width * height * 4) as usize];
    for rect in &rects {
        let (pw, ph) = (rect.extent.width as u32, rect.extent.height as u32);
        for j in 0..ph {
            // From the part's bottom edge up (the quad's v grows down the image).
            let vm = (ph - 1 - j) as f32 / ppm;
            let ty = ((vm * tiles).fract() * *th as f32) as u32 % th;
            for i in 0..pw {
                let um = i as f32 / ppm;
                let tx = ((um * tiles).fract() * *tw as f32) as u32 % tw;
                let s = ((ty * tw + tx) * 4) as usize;
                let o = (((rect.offset.y as u32 + j) * width + i) * 4) as usize;
                for c in 0..3 {
                    out[o + c] = (f32::from(texels[s + c]) * shade).round() as u8;
                }
                out[o + 3] = 255;
            }
        }
    }
    (width, height, out, rects)
}

/// The menu room's static swapchain, filled in `encoder` (its image acquired), its parts, and
/// the image and upload to keep until the submit.
#[allow(clippy::type_complexity)]
fn fill_room(
    session: &xr::Session<xr::Vulkan>,
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    shape: MenuRoom,
    dirt: &(u32, u32, Vec<u8>),
) -> xr::Result<(xr::Swapchain<xr::Vulkan>, [xr::Rect2Di; 3], [wgpu::Texture; 2])> {
    let (raw, format) = crate::pick_format(session)?;
    let (width, height, texels, rects) = room_texels(shape, dirt);
    let info = |create_flags| xr::SwapchainCreateInfo {
        create_flags,
        usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT | xr::SwapchainUsageFlags::SAMPLED,
        format: raw,
        sample_count: 1,
        width,
        height,
        face_count: 1,
        array_size: 1,
        mip_count: 1,
    };
    let mut swapchain = session
        .create_swapchain(&info(xr::SwapchainCreateFlags::STATIC_IMAGE))
        .or_else(|_| session.create_swapchain(&info(xr::SwapchainCreateFlags::EMPTY)))?;
    let images = swapchain.enumerate_images()?;
    let index = swapchain.acquire_image()?;
    swapchain.wait_image(xr::Duration::INFINITE)?;
    let target =
        crate::wrap_layers(device, images[index as usize], format, width, height, 1, "xr menu room");
    let source = draw_layers(device, encoder, &target, format, [width, height], 1, &texels, false)?;
    Ok((swapchain, rects, [target, source]))
}

/// The backdrop of a session.
pub(crate) struct Backdrop {
    /// The runtime has cube layers (enabled in `open`).
    supported: bool,
    /// The faces' generation that could not be shown: none until the game hands others.
    failed: Option<u64>,
    cube: Option<Cube>,
    /// The faces being decoded off the render thread, for the generation given.
    loading: Option<(u64, Receiver<Option<(u32, Vec<u8>)>>)>,
    /// The last stereo frame: the world is up, and the backdrop hides.
    world: Option<Instant>,
    started: Instant,
    /// The menu room asked for this frame (`ext::Layout::menu_room`), and its image.
    wanted_room: Option<MenuRoom>,
    room: Option<Room>,
    /// The dirt being read off the render thread, for the room asked.
    room_loading: Option<(MenuRoom, Receiver<Option<(u32, u32, Vec<u8>)>>)>,
    /// A room that could not be made: not tried again.
    room_failed: Option<MenuRoom>,
}

/// The menu room's image: the floor (and ceiling), the x walls and the z walls side by side
/// in one static swapchain, each already tiled.
struct Room {
    swapchain: xr::Swapchain<xr::Vulkan>,
    shape: MenuRoom,
    /// Each face's place in the image: floor, x wall (width by height), z wall (depth by height).
    rects: [xr::Rect2Di; 3],
    filling: Option<[wgpu::Texture; 2]>,
    ready: bool,
}

/// The cube's swapchain, filled once.
struct Cube {
    swapchain: xr::Swapchain<xr::Vulkan>,
    generation: u64,
    /// Filled in this frame's encoder: given back to the runtime once it is submitted. The
    /// swapchain's image and the upload's texture stay until then.
    filling: Option<[wgpu::Texture; 2]>,
    ready: bool,
}

impl Backdrop {
    pub(crate) fn new(supported: bool) -> Self {
        Self {
            supported,
            failed: None,
            cube: None,
            loading: None,
            world: None,
            started: Instant::now(),
            wanted_room: None,
            room: None,
            room_loading: None,
            room_failed: None,
        }
    }

    /// The menu room for the coming menus frames; None shows the panorama.
    pub(crate) fn set_room(&mut self, room: Option<MenuRoom>) {
        self.wanted_room = room.filter(|r| {
            r.size.iter().all(|v| v.is_finite() && *v > 0.0) && r.height.is_finite() && r.height > 0.0
        });
    }

    /// A stereo frame: the world is up. The cube's memory goes back until the menus return.
    pub(crate) fn hide(&mut self) {
        self.world = Some(Instant::now());
        if self.cube.as_ref().is_some_and(|c| c.filling.is_none()) {
            self.cube = None;
        }
        if self.room.as_ref().is_some_and(|r| r.filling.is_none()) {
            self.room = None;
        }
        self.loading = None;
        self.room_loading = None;
    }

    fn in_world(&self) -> bool {
        self.world.is_some_and(|w| w.elapsed() < WORLD_GRACE)
    }

    fn hidden(&self) -> bool {
        !self.supported
            || self.wanted_room.is_some()
            || self.failed == Some(GENERATION.load(Ordering::SeqCst))
            || self.in_world()
    }

    /// A menus frame: loads the faces, and fills the cube in `encoder` once they are there.
    pub(crate) fn record(
        &mut self,
        session: &xr::Session<xr::Vulkan>,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        if let Some(room) = self.wanted_room
            && !self.in_world()
        {
            self.record_room(session, device, encoder, room);
            return;
        }
        if self.hidden() {
            return;
        }
        let generation = GENERATION.load(Ordering::SeqCst);
        if self.cube.as_ref().is_some_and(|c| c.generation == generation) {
            return;
        }
        let Some((wanted, receiver)) = &self.loading else {
            let (sender, receiver) = std::sync::mpsc::channel();
            let spawned = std::thread::Builder::new()
                .name("xr-backdrop".into())
                .spawn(move || {
                    let _ = sender.send(faces());
                });
            match spawned {
                Ok(_) => self.loading = Some((generation, receiver)),
                Err(err) => {
                    log::warn!("Starling VR: no menu backdrop: {err}");
                    self.failed = Some(generation);
                }
            }
            return;
        };
        let (wanted, faces) = match receiver.try_recv() {
            Ok(faces) => (*wanted, faces),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => (*wanted, None),
        };
        self.loading = None;
        if wanted != generation {
            // Newer faces came while these decoded: the next frame loads them.
            return;
        }
        let Some((size, texels)) = faces else {
            log::info!("Starling VR: no title panorama for the menu backdrop");
            self.failed = Some(generation);
            return;
        };
        match fill(session, device, encoder, size, &texels) {
            Ok((swapchain, textures)) => {
                log::info!("Starling VR: menu backdrop {size}px faces");
                self.cube = Some(Cube {
                    swapchain,
                    generation,
                    filling: Some(textures),
                    ready: false,
                });
            }
            Err(err) => {
                log::warn!("Starling VR: no menu backdrop: {err}");
                self.failed = Some(generation);
            }
        }
    }

    /// The frame's encoder went to the queue: a cube filled in it is the runtime's.
    pub(crate) fn release(&mut self) -> xr::Result<()> {
        if let Some(cube) = self.cube.as_mut()
            && cube.filling.take().is_some()
        {
            cube.swapchain.release_image()?;
            cube.ready = true;
        }
        if let Some(room) = self.room.as_mut()
            && room.filling.take().is_some()
        {
            room.swapchain.release_image()?;
            room.ready = true;
        }
        Ok(())
    }

    /// The menu room's dirt: read and decoded off the render thread, then tiled into its image.
    fn record_room(
        &mut self,
        session: &xr::Session<xr::Vulkan>,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        shape: MenuRoom,
    ) {
        if self.room.as_ref().is_some_and(|r| r.shape == shape) || self.room_failed == Some(shape) {
            return;
        }
        let Some((wanted, receiver)) = &self.room_loading else {
            let (sender, receiver) = std::sync::mpsc::channel();
            let spawned = std::thread::Builder::new()
                .name("xr-menu-room".into())
                .spawn(move || {
                    let _ = sender.send(dirt());
                });
            match spawned {
                Ok(_) => self.room_loading = Some((shape, receiver)),
                Err(err) => {
                    log::warn!("Starling VR: no menu room: {err}");
                    self.room_failed = Some(shape);
                }
            }
            return;
        };
        let (wanted, dirt) = match receiver.try_recv() {
            Ok(dirt) => (*wanted, dirt),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => (*wanted, None),
        };
        self.room_loading = None;
        if wanted != shape {
            return;
        }
        let Some(dirt) = dirt else {
            log::warn!("Starling VR: no dirt texture for the menu room");
            self.room_failed = Some(shape);
            return;
        };
        match fill_room(session, device, encoder, shape, &dirt) {
            Ok((swapchain, rects, textures)) => {
                log::info!(
                    "Starling VR: menu room {:.2} x {:.2} x {:.2} m",
                    shape.size[0],
                    shape.size[1],
                    shape.height
                );
                self.room = Some(Room {
                    swapchain,
                    shape,
                    rects,
                    filling: Some(textures),
                    ready: false,
                });
            }
            Err(err) => {
                log::warn!("Starling VR: no menu room: {err}");
                self.room_failed = Some(shape);
            }
        }
    }

    /// The menu room's six faces as quad layers in `space` (the room), while the menus show.
    /// Seen from inside the box, no two overlap, so their order is free.
    pub(crate) fn room_layers<'a>(
        &'a self,
        space: &'a xr::Space,
    ) -> Vec<xr::CompositionLayerQuad<'a, xr::Vulkan>> {
        let Some(room) = self
            .room
            .as_ref()
            .filter(|r| r.ready && self.wanted_room == Some(r.shape) && !self.in_world())
        else {
            return Vec::new();
        };
        let MenuRoom { size: [w, d], height: h, floor, .. } = room.shape;
        let q = |axis: [f32; 3], angle: f32| {
            let s = (angle * 0.5).sin();
            xr::Quaternionf { x: axis[0] * s, y: axis[1] * s, z: axis[2] * s, w: (angle * 0.5).cos() }
        };
        let half = std::f32::consts::FRAC_PI_2;
        let pi = std::f32::consts::PI;
        let v = |x, y, z| xr::Vector3f { x, y, z };
        let mid = floor + h / 2.0;
        // (place, orientation turning the quad's +z inwards, size, image part).
        let faces = [
            (v(0.0, floor, 0.0), q([1.0, 0.0, 0.0], -half), [w, d], 0),
            (v(0.0, floor + h, 0.0), q([1.0, 0.0, 0.0], half), [w, d], 0),
            (v(0.0, mid, -d / 2.0), q([0.0, 1.0, 0.0], 0.0), [w, h], 1),
            (v(0.0, mid, d / 2.0), q([0.0, 1.0, 0.0], pi), [w, h], 1),
            (v(-w / 2.0, mid, 0.0), q([0.0, 1.0, 0.0], half), [d, h], 2),
            (v(w / 2.0, mid, 0.0), q([0.0, 1.0, 0.0], -half), [d, h], 2),
        ];
        faces
            .into_iter()
            .map(|(position, orientation, [fw, fh], part)| {
                xr::CompositionLayerQuad::new()
                    .space(space)
                    .eye_visibility(xr::EyeVisibility::BOTH)
                    .sub_image(
                        xr::SwapchainSubImage::new()
                            .swapchain(&room.swapchain)
                            .image_rect(room.rects[part]),
                    )
                    .pose(xr::Posef { orientation, position })
                    .size(xr::Extent2Df { width: fw, height: fh })
            })
            .collect()
    }

    /// The cube layer, behind everything, while the menus show.
    pub(crate) fn layer(&self, space: &xr::Space) -> Option<xr::sys::CompositionLayerCubeKHR> {
        let cube = self.cube.as_ref().filter(|c| c.ready && !self.hidden())?;
        // The title screen's look: its cube is drawn upside down (CubeMap.render's
        // rotationX(PI)) and turned about the vertical.
        let spin = (self.started.elapsed().as_secs_f32() * -SPIN).to_radians() % std::f32::consts::TAU;
        let flip = xr::Quaternionf { x: 1.0, y: 0.0, z: 0.0, w: 0.0 };
        let turn = xr::Quaternionf { x: 0.0, y: (spin * 0.5).sin(), z: 0.0, w: (spin * 0.5).cos() };
        Some(xr::sys::CompositionLayerCubeKHR {
            ty: xr::sys::CompositionLayerCubeKHR::TYPE,
            next: std::ptr::null(),
            layer_flags: xr::CompositionLayerFlags::EMPTY,
            space: space.as_raw(),
            eye_visibility: xr::EyeVisibility::BOTH,
            swapchain: cube.swapchain.as_raw(),
            image_array_index: 0,
            orientation: crate::math::multiply(turn, flip),
        })
    }
}

/// `layer` as one of a frame's layers.
///
/// # Safety
/// `layer` must stay as it is while the frame's layers are used; its space and swapchain live.
pub(crate) unsafe fn as_layer<'a>(
    layer: &'a xr::sys::CompositionLayerCubeKHR,
) -> &'a xr::CompositionLayerBase<'a, xr::Vulkan> {
    // SAFETY: CompositionLayerBase is a transparent CompositionLayerBaseHeader, which every
    // layer struct starts with; the runtime reads the rest by its `ty`.
    unsafe { &*std::ptr::from_ref(layer).cast::<xr::CompositionLayerBase<'a, xr::Vulkan>>() }
}

// (`Future::poll` for the error scope above.)
use std::future::Future as _;

const FILL: &str = r"
@group(0) @binding(0) var faces: texture_2d_array<f32>;
@group(0) @binding(1) var face_sampler: sampler;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) face: u32,
};

@vertex
fn vs(@builtin(vertex_index) i: u32, @builtin(instance_index) face: u32) -> Out {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: Out;
    out.position = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    out.face = face;
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(textureSampleLevel(faces, face_sampler, in.uv, in.face, 0.0).rgb, 1.0);
}
";

/// A cube swapchain with the faces (`size` pixels square, texels in cube order) drawn into it
/// in `encoder`, its image acquired; and that image and the upload's texture, to keep until the
/// submit.
fn fill(
    session: &xr::Session<xr::Vulkan>,
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    size: u32,
    texels: &[u8],
) -> xr::Result<(xr::Swapchain<xr::Vulkan>, [wgpu::Texture; 2])> {
    let (raw, format) = crate::pick_format(session)?;
    let side = size.min(MAX_SIDE);
    let info = |create_flags| xr::SwapchainCreateInfo {
        create_flags,
        usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT | xr::SwapchainUsageFlags::SAMPLED,
        format: raw,
        sample_count: 1,
        width: side,
        height: side,
        face_count: 6,
        array_size: 1,
        mip_count: 1,
    };
    // One image, filled once; any the runtime cannot make static is filled once all the same.
    let mut swapchain = session
        .create_swapchain(&info(xr::SwapchainCreateFlags::STATIC_IMAGE))
        .or_else(|_| session.create_swapchain(&info(xr::SwapchainCreateFlags::EMPTY)))?;
    let images = swapchain.enumerate_images()?;
    let index = swapchain.acquire_image()?;
    swapchain.wait_image(xr::Duration::INFINITE)?;
    let target = crate::wrap_layers(device, images[index as usize], format, side, side, 6, "xr backdrop");
    let source = draw_layers(device, encoder, &target, format, [size, size], 6, texels, true)?;
    Ok((swapchain, [target, source]))
}

/// Draws `texels` (`source_size`, `layers` layers of RGBA, as encoded) into `target`'s layers,
/// scaled to fit: through a pass, as a swapchain image takes no copies. The upload's texture,
/// to keep until the submit.
#[allow(clippy::too_many_arguments)]
fn draw_layers(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::Texture,
    format: wgpu::TextureFormat,
    source_size: [u32; 2],
    layers: u32,
    texels: &[u8],
    linear: bool,
) -> xr::Result<wgpu::Texture> {
    // The faces as they are encoded: read linear for an sRGB swapchain, as they are else.
    let source_format = if format.is_srgb() {
        wgpu::TextureFormat::Rgba8UnormSrgb
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    };
    let [width, height] = source_size;
    let extent = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: layers,
    };
    let source = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("xr backdrop faces"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: source_format,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    // Rows padded to the copy's alignment.
    let row = width as usize * 4;
    let padded = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
    let bytes: Vec<u8> = if padded == row {
        texels.to_vec()
    } else {
        texels
            .chunks_exact(row)
            .flat_map(|r| r.iter().copied().chain(std::iter::repeat_n(0, padded - row)))
            .collect()
    };
    let upload = wgpu::util::DeviceExt::create_buffer_init(
        device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("xr backdrop faces"),
            contents: &bytes,
            usage: wgpu::BufferUsages::COPY_SRC,
        },
    );
    encoder.copy_buffer_to_texture(
        wgpu::TexelCopyBufferInfo {
            buffer: &upload,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded as u32),
                rows_per_image: Some(height),
            },
        },
        source.as_image_copy(),
        extent,
    );
    // A bad shader or pipeline is only a missing backdrop, never a crash: wgpu panics on
    // uncaptured errors, so they are caught here, before anything uses them.
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("xr backdrop"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let filter = if linear { wgpu::FilterMode::Linear } else { wgpu::FilterMode::Nearest };
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("xr backdrop"),
        mag_filter: filter,
        min_filter: filter,
        ..Default::default()
    });
    let source_view = source.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("xr backdrop"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&source_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
    });
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("xr backdrop"),
        source: wgpu::ShaderSource::Wgsl(FILL.into()),
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("xr backdrop"),
        bind_group_layouts: &[Some(&layout)],
        ..Default::default()
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("xr backdrop"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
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
    let mut popped = std::pin::pin!(scope.pop());
    let caught = match popped
        .as_mut()
        .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
    {
        std::task::Poll::Ready(caught) => caught,
        // Native wgpu answers at once; a scope still open is taken as fine.
        std::task::Poll::Pending => None,
    };
    if let Some(err) = caught {
        log::warn!("Starling VR: menu backdrop pipeline refused: {err}");
        return Err(xr::sys::Result::ERROR_VALIDATION_FAILURE);
    }
    for face in 0..layers {
        let view = target.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2),
            base_array_layer: face,
            array_layer_count: Some(1),
            ..Default::default()
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("xr backdrop"),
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
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.draw(0..3, face..face + 1);
    }
    Ok(source)
}
