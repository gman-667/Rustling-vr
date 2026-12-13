//! The controllers in the headset: on the menus a wand-style model of each controller
//! (`wand.rs`, its parts moving with the real one's inputs; the runtime's own Touch model only
//! if the wand cannot be built) and, from the hand that points, a laser to the window, drawn in
//! stereo on a projection layer over the window (transparent everywhere else). In a world with
//! no screen open no controller is drawn: Vivecraft shows its arms and hands there, and the
//! controller only where it shows its menu hand (`renderVRHands`' `menuhandright` /
//! `menuHandleft`: the menu room, a screen open, the keyboard; the main hand on the hotbar).

use openxr as xr;
use wgpu::util::DeviceExt as _;

use crate::math::{self, Vec3};

/// Each eye's picture: small, as it holds only the controllers and the laser.
const EYE: u32 = 1024;
const NEAR: f32 = 0.05;
const FAR: f32 = 100.0;

/// What there is to draw this frame, in the LOCAL space.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Scene {
    /// Each hand's aim pose, when tracked.
    pub hands: [Option<xr::Posef>; 2],
    /// Each hand's grip pose, when tracked: the controller models sit on it.
    pub grips: [Option<xr::Posef>; 2],
    /// Each hand's inputs as they are, for the wand's moving parts.
    pub pads: [crate::wand::PadInput; 2],
    /// Each hand's controller is drawn (Vivecraft's menu hand); set by the frame's caller.
    pub show: [bool; 2],
    /// The laser: from the pointing hand, this long (metres), lit when it is on the window.
    pub laser: Option<(usize, f32, bool)>,
}

struct Eye {
    swapchain: xr::Swapchain<xr::Vulkan>,
    images: Vec<wgpu::Texture>,
    depth: wgpu::TextureView,
}

pub(crate) struct Hands {
    eyes: Vec<Eye>,
    pipeline: wgpu::RenderPipeline,
    /// The eyes located for the frame drawn, for its layer.
    views: Vec<xr::View>,
    acquired: bool,
    /// The runtime's controller models (left, right), and the frames until the next try at
    /// the ones missing (a controller asleep has none until it wakes). Loaded only once the
    /// wand has failed to build (`wand_failed`): they are its fallback.
    models: [Option<crate::models::Model>; 2],
    model_wait: u32,
    wand_failed: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
    clip: [f32; 4],
    color: [f32; 4],
}

const SHADER: &str = r"
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs(@location(0) clip: vec4<f32>, @location(1) color: vec4<f32>) -> Out {
    var out: Out;
    out.position = clip;
    out.color = color;
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    return in.color;
}
";

impl Hands {
    pub(crate) fn new(
        session: &xr::Session<xr::Vulkan>,
        device: &wgpu::Device,
        raw: u32,
        format: wgpu::TextureFormat,
    ) -> xr::Result<Self> {
        let mut eyes = Vec::new();
        for eye in 0..2 {
            let swapchain = session.create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                    | xr::SwapchainUsageFlags::SAMPLED,
                format: raw,
                sample_count: 1,
                width: EYE,
                height: EYE,
                face_count: 1,
                array_size: 1,
                mip_count: 1,
            })?;
            let images = swapchain
                .enumerate_images()?
                .into_iter()
                .enumerate()
                .map(|(i, image)| crate::wrap(device, image, format, EYE, EYE, eye * 10 + i))
                .collect();
            let depth = device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("xr hands depth"),
                    size: wgpu::Extent3d {
                        width: EYE,
                        height: EYE,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Depth32Float,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default());
            eyes.push(Eye {
                swapchain,
                images,
                depth,
            });
        }
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("xr hands"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("xr hands"),
            ..Default::default()
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("xr hands"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    // Premultiplied: the layer is blended by its alpha over the window.
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Ok(Self {
            eyes,
            pipeline,
            views: Vec::new(),
            acquired: false,
            models: [None, None],
            model_wait: 0,
            wand_failed: false,
        })
    }

    /// Draws `scene` for both eyes. False when the eyes are not tracked: no layer this frame.
    pub(crate) fn record(
        &mut self,
        session: &xr::Session<xr::Vulkan>,
        local: &xr::Space,
        time: xr::Time,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
    ) -> xr::Result<bool> {
        let (flags, views) =
            session.locate_views(xr::ViewConfigurationType::PRIMARY_STEREO, time, local)?;
        if views.len() < 2
            || !flags.contains(
                xr::ViewStateFlags::POSITION_VALID | xr::ViewStateFlags::ORIENTATION_VALID,
            )
        {
            return Ok(false);
        }
        if self.wand_failed && self.models.iter().any(Option::is_none) {
            if self.model_wait == 0 {
                let loaded = crate::models::load(session);
                for (have, new) in self.models.iter_mut().zip(loaded) {
                    if have.is_none() {
                        *have = new;
                    }
                }
                // Every few seconds, until both are in.
                self.model_wait = 300;
            } else {
                self.model_wait -= 1;
            }
        }
        let triangles = triangles(scene, &self.models, &mut self.wand_failed);
        // Nothing to draw (in a world with no screen open): no layer this frame.
        if triangles.is_empty() {
            return Ok(false);
        }
        for (eye, view) in self.eyes.iter_mut().zip(&views) {
            let index = eye.swapchain.acquire_image()?;
            eye.swapchain.wait_image(xr::Duration::INFINITE)?;
            let vertices: Vec<Vertex> = triangles
                .iter()
                .map(|(p, color)| Vertex {
                    clip: clip(view, *p),
                    color: *color,
                })
                .collect();
            let target = eye.images[index as usize].create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("xr hands"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &eye.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if !vertices.is_empty() {
                let bytes: Vec<u8> = vertices
                    .iter()
                    .flat_map(|v| v.clip.iter().chain(&v.color).flat_map(|f| f.to_ne_bytes()))
                    .collect();
                let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("xr hands"),
                    contents: &bytes,
                    usage: wgpu::BufferUsages::VERTEX,
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..vertices.len() as u32, 0..1);
            }
        }
        self.views = views;
        self.acquired = true;
        Ok(true)
    }

    /// Gives the drawn eyes back to the runtime (after the submit). False when none were drawn.
    pub(crate) fn release(&mut self) -> xr::Result<bool> {
        if !std::mem::take(&mut self.acquired) {
            return Ok(false);
        }
        for eye in &mut self.eyes {
            eye.swapchain.release_image()?;
        }
        Ok(true)
    }

    /// The layer's views, for the eyes `release` gave back.
    pub(crate) fn views(&self) -> Vec<xr::CompositionLayerProjectionView<'_, xr::Vulkan>> {
        self.eyes
            .iter()
            .zip(&self.views)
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
                                    width: EYE as i32,
                                    height: EYE as i32,
                                },
                            }),
                    )
            })
            .collect()
    }
}

/// A point of the LOCAL space in an eye's clip space (wgpu's: depth 0 near, 1 far).
fn clip(view: &xr::View, p: Vec3) -> [f32; 4] {
    let v = math::inverse_transform(view.pose, p);
    let (l, r) = (view.fov.angle_left.tan(), view.fov.angle_right.tan());
    let (u, d) = (view.fov.angle_up.tan(), view.fov.angle_down.tan());
    let xs = 2.0 / (r - l);
    let xo = (r + l) / (r - l);
    let ys = 2.0 / (u - d);
    let yo = (u + d) / (u - d);
    [
        xs * v.x + xo * v.z,
        ys * v.y + yo * v.z,
        -FAR / (FAR - NEAR) * v.z - FAR * NEAR / (FAR - NEAR),
        -v.z,
    ]
}

/// Premultiplied linear colours.
const BODY: [f32; 4] = [0.05, 0.05, 0.06, 1.0];
const RING: [f32; 4] = [0.22, 0.22, 0.25, 1.0];
const BUTTONS: [f32; 4] = [0.5, 0.5, 0.55, 1.0];
const LASER: [f32; 4] = [0.35, 0.35, 0.35, 0.35];
const LASER_ON: [f32; 4] = [0.15, 0.45, 0.9, 0.9];

/// The scene's triangles, in the LOCAL space: each controller shown (`Scene::show`) as the wand
/// on its grip pose (else the runtime's model, else a few boxes along its aim pose), and the
/// laser a thin box from the pointing hand.
fn triangles(
    scene: &Scene,
    models: &[Option<crate::models::Model>; 2],
    wand_failed: &mut bool,
) -> Vec<(Vec3, [f32; 4])> {
    let mut out = Vec::new();
    for hand in 0..2 {
        if !scene.show[hand] {
            continue;
        }
        let wand = match scene.grips[hand] {
            Some(_) if !*wand_failed => {
                let corners = crate::wand::wand(&scene.pads[hand]);
                if corners.is_empty() {
                    log::warn!("Starling VR: the wand controller did not build; the runtime's models stand in");
                    *wand_failed = true;
                    None
                } else {
                    Some(corners)
                }
            }
            _ => None,
        };
        // The wand (else the runtime's model) on the grip, lit from above and a little ahead.
        let corners = wand.as_deref().or_else(|| models[hand].as_ref().map(|m| m.corners.as_slice()));
        if let (Some(corners), Some(grip)) = (corners, scene.grips[hand]) {
            let light = Vec3 { x: 0.3, y: 0.9, z: 0.3 };
            for (p, n, color) in corners {
                let n = math::rotate(grip.orientation, *n);
                let lit = 0.45 + 0.55 * (n.x * light.x + n.y * light.y + n.z * light.z).max(0.0);
                out.push((
                    math::transform(grip, *p),
                    [color[0] * lit, color[1] * lit, color[2] * lit, 1.0],
                ));
            }
            continue;
        }
        let Some(pose) = scene.hands[hand].as_ref() else { continue };
        // The grip: a slab behind the aim point, towards the wrist and down.
        cuboid(&mut out, *pose, [0.0, -0.025, 0.055], [0.017, 0.022, 0.05], BODY);
        // The face with the buttons, and the tracking ring above it.
        cuboid(&mut out, *pose, [0.0, 0.0, 0.0], [0.024, 0.008, 0.03], BUTTONS);
        cuboid(&mut out, *pose, [0.0, 0.012, -0.005], [0.04, 0.006, 0.035], RING);
    }
    if let Some((hand, length, on)) = scene.laser
        && let Some(pose) = scene.hands[hand]
    {
        let half = length * 0.5;
        cuboid(
            &mut out,
            pose,
            [0.0, 0.0, -half],
            [0.0012, 0.0012, half],
            if on { LASER_ON } else { LASER },
        );
    }
    out
}

/// A box of `half` extents centred at `centre` in `pose`'s own frame.
fn cuboid(out: &mut Vec<(Vec3, [f32; 4])>, pose: xr::Posef, centre: [f32; 3], half: [f32; 3], color: [f32; 4]) {
    let corner = |i: usize| {
        let s = |bit: usize| if i & bit != 0 { 1.0 } else { -1.0 };
        math::transform(
            pose,
            Vec3 {
                x: centre[0] + s(1) * half[0],
                y: centre[1] + s(2) * half[1],
                z: centre[2] + s(4) * half[2],
            },
        )
    };
    // Each face as two triangles of corner indices (bits: x 1, y 2, z 4).
    const FACES: [[usize; 4]; 6] = [
        [0, 2, 6, 4],
        [1, 5, 7, 3],
        [0, 4, 5, 1],
        [2, 3, 7, 6],
        [0, 1, 3, 2],
        [4, 6, 7, 5],
    ];
    for (i, face) in FACES.iter().enumerate() {
        // A little shading per face, so the boxes read as solid.
        let shade = [1.0, 0.85, 0.7, 1.15, 0.9, 1.0][i];
        let c = [color[0] * shade, color[1] * shade, color[2] * shade, color[3]];
        for &k in &[face[0], face[1], face[2], face[0], face[2], face[3]] {
            out.push((corner(k), c));
        }
    }
}
