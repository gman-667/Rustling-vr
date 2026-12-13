//! The controllers in the headset: on the menus the HTC Vive wand of each controller (SteamVR's
//! own model when the player put a copy on the headset, `vive.rs`; else the original wand of
//! `wand.rs`; either way its parts moving with the real one's inputs; the runtime's own Touch
//! model only if the wand cannot be built) and, from the hand that points, a laser to the window, drawn in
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
    /// SteamVR's Vive wand, read on its own thread, then on the GPU.
    vive: Vive,
    format: wgpu::TextureFormat,
}

/// SteamVR's Vive wand (`vive.rs`): loading, drawn, or not there (the built-in wand stands in).
enum Vive {
    Loading(std::sync::mpsc::Receiver<Result<crate::vive::Model, (std::path::PathBuf, String)>>),
    Ready(Box<ViveGpu>),
    Off,
}

struct ViveGpu {
    model: crate::vive::Model,
    pipeline: wgpu::RenderPipeline,
    eye_layout: wgpu::BindGroupLayout,
    /// Each texture's bind group, by the model's texture index.
    textures: Vec<wgpu::BindGroup>,
}

/// A textured corner in the LOCAL space: position and light, texture coordinate.
#[repr(C)]
#[derive(Clone, Copy)]
struct TexVertex {
    pos_lit: [f32; 4],
    uv: [f32; 2],
}

const TEXTURED: &str = r"
struct Eye {
    m: mat4x4<f32>,
};
@group(0) @binding(0) var<uniform> eye: Eye;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) lit: f32,
};

@vertex
fn vs(@location(0) pos_lit: vec4<f32>, @location(1) uv: vec2<f32>) -> Out {
    var out: Out;
    out.position = eye.m * vec4<f32>(pos_lit.xyz, 1.0);
    out.uv = uv;
    out.lit = pos_lit.w;
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(textureSample(tex, samp, in.uv).rgb * in.lit, 1.0);
}
";

impl ViveGpu {
    /// The model's textures (uploaded by `encoder`) and its pipeline. Any refusal is an error.
    fn new(
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        format: wgpu::TextureFormat,
        model: crate::vive::Model,
    ) -> Result<Self, String> {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let eye_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("xr vive eye"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("xr vive texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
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
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("xr vive"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let mut textures = Vec::new();
        for image in &model.textures {
            let (width, height, _) = image.levels[0];
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("xr vive"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: image.levels.len() as u32,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            for (level, (w, h, texels)) in image.levels.iter().enumerate() {
                // Rows padded to the copy's alignment.
                let row = *w as usize * 4;
                let padded = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
                let bytes: Vec<u8> = if padded == row {
                    texels.clone()
                } else {
                    texels
                        .chunks_exact(row)
                        .flat_map(|r| r.iter().copied().chain(std::iter::repeat_n(0, padded - row)))
                        .collect()
                };
                let upload = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("xr vive"),
                    contents: &bytes,
                    usage: wgpu::BufferUsages::COPY_SRC,
                });
                encoder.copy_buffer_to_texture(
                    wgpu::TexelCopyBufferInfo {
                        buffer: &upload,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(padded as u32),
                            rows_per_image: Some(*h),
                        },
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: level as u32,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d { width: *w, height: *h, depth_or_array_layers: 1 },
                );
            }
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            textures.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("xr vive"),
                layout: &texture_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                ],
            }));
        }
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("xr vive"),
            source: wgpu::ShaderSource::Wgsl(TEXTURED.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("xr vive"),
            bind_group_layouts: &[Some(&eye_layout), Some(&texture_layout)],
            ..Default::default()
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("xr vive"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<TexVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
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
            return Err(format!("refused by the GPU: {err}"));
        }
        Ok(Self { model, pipeline, eye_layout, textures })
    }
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
            vive: {
                // Read off the frame's thread: the files are a few megabytes.
                let (send, receive) = std::sync::mpsc::channel();
                let spawned = std::thread::Builder::new()
                    .name("xr vive model".into())
                    .spawn(move || {
                        let _ = send.send(crate::vive::load());
                    });
                match spawned {
                    Ok(_) => Vive::Loading(receive),
                    Err(err) => {
                        no_vive(&crate::vive::folders()[0], &err.to_string());
                        Vive::Off
                    }
                }
            },
            format,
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
        if let Vive::Loading(receive) = &self.vive {
            match receive.try_recv() {
                Ok(Ok(model)) => {
                    let folder = model.folder.clone();
                    self.vive = match ViveGpu::new(device, encoder, self.format, model) {
                        Ok(gpu) => {
                            log::info!("Starling VR: Vive controller model from {}", folder.display());
                            Vive::Ready(Box::new(gpu))
                        }
                        Err(err) => {
                            no_vive(&folder, &err);
                            Vive::Off
                        }
                    };
                }
                Ok(Err((folder, err))) => {
                    no_vive(&folder, &err);
                    self.vive = Vive::Off;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    no_vive(&crate::vive::folders()[0], "its loader stopped");
                    self.vive = Vive::Off;
                }
            }
        }
        // SteamVR's wand on each grip shown, by texture (its flat touch highlight with the rest).
        let mut flat_extra = Vec::new();
        let mut textured: Vec<Vec<TexVertex>> = Vec::new();
        let mut vive_hands = [false; 2];
        if let Vive::Ready(gpu) = &self.vive {
            textured = (0..gpu.textures.len()).map(|_| Vec::new()).collect();
            for hand in 0..2 {
                let Some(grip) = scene.grips[hand].filter(|_| scene.show[hand]) else { continue };
                vive_hands[hand] = true;
                let posed = gpu.model.pose(&scene.pads[hand]);
                for (out, batch) in textured.iter_mut().zip(&posed.batches) {
                    out.extend(batch.iter().map(|(p, n, uv)| {
                        let p = math::transform(grip, Vec3 { x: p[0], y: p[1], z: p[2] });
                        let lit = light(grip, Vec3 { x: n[0], y: n[1], z: n[2] });
                        TexVertex { pos_lit: [p.x, p.y, p.z, lit], uv: *uv }
                    }));
                }
                for (p, n, color) in &posed.flat {
                    let lit = light(grip, *n);
                    flat_extra.push((math::transform(grip, *p), [color[0] * lit, color[1] * lit, color[2] * lit, 1.0]));
                }
            }
        }
        let mut triangles = triangles(scene, &self.models, &mut self.wand_failed, vive_hands);
        triangles.append(&mut flat_extra);
        let textured_count: usize = textured.iter().map(Vec::len).sum();
        // Nothing to draw (in a world with no screen open): no layer this frame.
        if triangles.is_empty() && textured_count == 0 {
            return Ok(false);
        }
        // The textured corners in one buffer for both eyes, each texture's run in it.
        let mut runs = Vec::new();
        let textured_buffer = (textured_count > 0).then(|| {
            let mut bytes = Vec::with_capacity(textured_count * std::mem::size_of::<TexVertex>());
            let mut start = 0u32;
            for (texture, batch) in textured.iter().enumerate() {
                if !batch.is_empty() {
                    runs.push((texture, start..start + batch.len() as u32));
                    start += batch.len() as u32;
                }
                for v in batch {
                    bytes.extend(v.pos_lit.iter().chain(&v.uv).flat_map(|f| f.to_ne_bytes()));
                }
            }
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("xr vive"),
                contents: &bytes,
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        for (eye, view) in self.eyes.iter_mut().zip(&views) {
            // The eye's matrix for the textured corners: `clip` is affine in the point.
            let eye_group = match (&self.vive, &textured_buffer) {
                (Vive::Ready(gpu), Some(_)) => {
                    let o = clip(view, Vec3 { x: 0.0, y: 0.0, z: 0.0 });
                    let mut m = [0.0f32; 16];
                    for (j, e) in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].iter().enumerate() {
                        let c = clip(view, Vec3 { x: e[0], y: e[1], z: e[2] });
                        for i in 0..4 {
                            m[j * 4 + i] = c[i] - o[i];
                        }
                    }
                    m[12..16].copy_from_slice(&o);
                    let bytes: Vec<u8> = m.iter().flat_map(|f| f.to_ne_bytes()).collect();
                    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("xr vive eye"),
                        contents: &bytes,
                        usage: wgpu::BufferUsages::UNIFORM,
                    });
                    Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("xr vive eye"),
                        layout: &gpu.eye_layout,
                        entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
                    }))
                }
                _ => None,
            };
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
            if let (Vive::Ready(gpu), Some(buffer), Some(eye_group)) = (&self.vive, &textured_buffer, &eye_group) {
                pass.set_pipeline(&gpu.pipeline);
                pass.set_bind_group(0, eye_group, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                for (texture, range) in &runs {
                    pass.set_bind_group(1, &gpu.textures[*texture], &[]);
                    pass.draw(range.clone(), 0..1);
                }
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

/// The one line said when SteamVR's wand is not drawn.
fn no_vive(folder: &std::path::Path, err: &str) {
    log::info!(
        "Starling VR: no Vive controller model at {}, drawing the built-in wand ({err})",
        folder.display()
    );
}

/// The light on a corner of normal `n` (the grip's frame) on `grip`: from above and a little
/// ahead, as on the wand.
fn light(grip: xr::Posef, n: Vec3) -> f32 {
    let light = Vec3 { x: 0.3, y: 0.9, z: 0.3 };
    let n = math::rotate(grip.orientation, n);
    0.45 + 0.55 * (n.x * light.x + n.y * light.y + n.z * light.z).max(0.0)
}

/// Premultiplied linear colours.
const BODY: [f32; 4] = [0.05, 0.05, 0.06, 1.0];
const RING: [f32; 4] = [0.22, 0.22, 0.25, 1.0];
const BUTTONS: [f32; 4] = [0.5, 0.5, 0.55, 1.0];
const LASER: [f32; 4] = [0.35, 0.35, 0.35, 0.35];
const LASER_ON: [f32; 4] = [0.15, 0.45, 0.9, 0.9];

/// The scene's flat triangles, in the LOCAL space: each controller shown (`Scene::show`) and not
/// drawn as SteamVR's wand (`vive_hands`) as the built-in wand
/// on its grip pose (else the runtime's model, else a few boxes along its aim pose), and the
/// laser a thin box from the pointing hand.
fn triangles(
    scene: &Scene,
    models: &[Option<crate::models::Model>; 2],
    wand_failed: &mut bool,
    vive_hands: [bool; 2],
) -> Vec<(Vec3, [f32; 4])> {
    let mut out = Vec::new();
    for hand in 0..2 {
        // SteamVR's wand is drawn there (textured, apart).
        if !scene.show[hand] || vive_hands[hand] {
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
            for (p, n, color) in corners {
                let lit = light(grip, *n);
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
