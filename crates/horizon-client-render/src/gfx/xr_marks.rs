//! Starling VR: what each eye draws besides the world, as Vivecraft's `GameRenderer` does in its
//! eye passes: the game's marks in the world (`xr_bridge::view_marks`: the crosshair at the aim
//! ray's end, `renderCrosshairAtDepth`; the shadow under the feet, `renderVrShadow`), the black
//! over a view whose eye is in a block (`renderFaceOverlay` / `renderFaceInBlock`), and the
//! per-eye post pass over the finished eye (`Minecraft.renderSingleView`'s `postprocesseye`,
//! `fovreduction.fsh`): the water wobble and tint, the hurt flash and low-health pulse,
//! freezing, the sleep darkness, the pumpkin's circle and the comfort vignette (FOV reduction).

use glam::{DVec3, Mat4};

use crate::xr_bridge::{EyeEffects, FovReduction, Mark, WorldVertex};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MarkUniform {
    clip: [[f32; 4]; 4],
    corners: [[f32; 4]; 4],
    uvs: [[f32; 4]; 4],
    color: [f32; 4],
    flags: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ShadeUniform {
    params: [f32; 4],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct WarpUniform {
    params: [f32; 4],
}

/// `fovreduction.fsh`'s `orange`, the pumpkin's rim.
const ORANGE: [f32; 4] = [0.25, 0.125, 0.0, 1.0];

/// Marks a frame draws at most: the shadow and the crosshair.
const MARKS: usize = 2;

/// How the world's depth hides a mark.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Depth {
    /// Behind the world where the world is closer (reversed depth: `GreaterEqual`).
    Test,
    /// Over everything, with the world's depth attached.
    Always,
    /// No depth attached.
    None,
}

pub(super) struct XrMarks {
    format: wgpu::TextureFormat,
    /// `[invert][depth]`: alpha blended or the crosshair's inverting blend, by `Depth`.
    marks: [[wgpu::RenderPipeline; 3]; 2],
    shade: wgpu::RenderPipeline,
    /// The tints, multiplying the eye (`ZERO, SRC_COLOR`).
    tint: wgpu::RenderPipeline,
    /// The wobbles, the eye's copy drawn back displaced.
    warp: wgpu::RenderPipeline,
    warp_layout: wgpu::BindGroupLayout,
    /// `[eye]`: the wobble's uniform.
    warp_uniforms: [wgpu::Buffer; 2],
    /// The eye's copy the wobble reads (texture, its view, size, format).
    copy: Option<(wgpu::Texture, wgpu::TextureView, [u32; 2], wgpu::TextureFormat)>,
    mark_layout: wgpu::BindGroupLayout,
    /// A VR mod's triangles in the world (`xr_bridge::world_triangles`).
    tris: wgpu::RenderPipeline,
    /// `[eye]`: their uniform and vertices (with room for that many).
    tri_uniforms: [wgpu::Buffer; 2],
    tri_vertices: [Option<(wgpu::Buffer, usize)>; 2],
    sampler: wgpu::Sampler,
    /// `[eye][mark]`, so no eye's write overtakes another's draw in the same submission.
    mark_uniforms: [[wgpu::Buffer; MARKS]; 2],
    /// `[eye][0 black, 1 vignette, 2 tint]`, with their bind groups.
    shades: [[(wgpu::Buffer, wgpu::BindGroup); 3]; 2],
    /// A white texel for an untextured mark when there is no atlas yet.
    white: wgpu::Texture,
    /// The comfort vignette's radius (`Minecraft.fov`), moved each eye as Vivecraft moves it.
    fov: f32,
    /// `Minecraft.watereffect`, stepped each eye as Vivecraft steps it.
    water: f32,
    /// `GameRenderer.wasinwater`.
    was_in_water: bool,
    /// `Util.getMillis()`'s start: the wobbles' clock.
    start: std::time::Instant,
}

fn shade_uniform(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("VR view shade"),
        size: std::mem::size_of::<ShadeUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl XrMarks {
    pub(super) fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("VR view marks"),
            source: wgpu::ShaderSource::Wgsl(include_str!("xr_marks.wgsl").into()),
        });
        let uniform_entry = |visibility| wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let mark_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("VR view marks"),
            entries: &[
                uniform_entry(wgpu::ShaderStages::VERTEX_FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let shade_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("VR view shade"),
            entries: &[uniform_entry(wgpu::ShaderStages::FRAGMENT)],
        });
        let mark_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("VR view marks"),
            bind_group_layouts: &[Some(&mark_layout)],
            ..Default::default()
        });
        let shade_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("VR view shade"),
            bind_group_layouts: &[Some(&shade_layout)],
            ..Default::default()
        });
        let alpha = wgpu::BlendState::ALPHA_BLENDING;
        // Vivecraft's crosshair: `blendFuncSeparate(ONE_MINUS_DST_COLOR, ZERO, ONE,
        // ONE_MINUS_SRC_ALPHA)`.
        let invert = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::OneMinusDst,
                dst_factor: wgpu::BlendFactor::Zero,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let mark_pipeline = |blend: wgpu::BlendState, depth: Depth| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("VR view mark"),
                layout: Some(&mark_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_mark"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_mark"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    // Both: `disableCull`.
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: match depth {
                    Depth::None => None,
                    Depth::Test | Depth::Always => Some(wgpu::DepthStencilState {
                        format: wgpu::TextureFormat::Depth32Float,
                        // Guess: no depth written (nothing after them reads it: the hands
                        // clear it).
                        depth_write_enabled: Some(false),
                        depth_compare: Some(if depth == Depth::Test {
                            wgpu::CompareFunction::GreaterEqual
                        } else {
                            wgpu::CompareFunction::Always
                        }),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                },
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let row = |blend| {
            [
                mark_pipeline(blend, Depth::Test),
                mark_pipeline(blend, Depth::Always),
                mark_pipeline(blend, Depth::None),
            ]
        };
        let marks = [row(alpha), row(invert)];
        let tris = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("VR world triangles"),
            layout: Some(&mark_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_tri"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<WorldVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3,
                        1 => Float32x2,
                        2 => Float32x4,
                        3 => Float32,
                    ],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_tri"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(alpha),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                // `disableCull`.
                cull_mode: None,
                ..Default::default()
            },
            // Guess: no depth at all. Vivecraft draws the boxes with `depthFunc(ALWAYS)` (to
            // see the back faces and labels) and the labels with LEQUAL after them.
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let tri_uniform = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("VR world triangles"),
                size: 64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let shade = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("VR view shade"),
            layout: Some(&shade_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shade"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_shade"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(alpha),
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        // `mix(c, tinted, a)` per channel: the eye times the tint's colour.
        let multiply = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::Src,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let tint = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("VR eye tint"),
            layout: Some(&shade_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shade"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_shade"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(multiply),
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let warp_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("VR eye wobble"),
            entries: &[
                uniform_entry(wgpu::ShaderStages::FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let warp_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("VR eye wobble"),
            bind_group_layouts: &[Some(&warp_layout)],
            ..Default::default()
        });
        let warp = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("VR eye wobble"),
            layout: Some(&warp_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shade"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_warp"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let warp_uniform = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("VR eye wobble"),
                size: std::mem::size_of::<WarpUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        // The atlas's texels as they are (Vivecraft's `GUI_ICONS_LOCATION` is sampled nearest).
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("VR view marks"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let mark_uniform = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("VR view mark"),
                size: std::mem::size_of::<MarkUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let shade_entry = || {
            let buffer = shade_uniform(device);
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("VR view shade"),
                layout: &shade_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });
            (buffer, group)
        };
        let white = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("VR view marks white"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            white.as_image_copy(),
            &[255; 4],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        Self {
            format,
            marks,
            shade,
            tint,
            warp,
            warp_layout,
            warp_uniforms: [warp_uniform(), warp_uniform()],
            copy: None,
            mark_layout,
            tris,
            tri_uniforms: [tri_uniform(), tri_uniform()],
            tri_vertices: [None, None],
            sampler,
            mark_uniforms: [
                [mark_uniform(), mark_uniform()],
                [mark_uniform(), mark_uniform()],
            ],
            shades: [
                [shade_entry(), shade_entry(), shade_entry()],
                [shade_entry(), shade_entry(), shade_entry()],
            ],
            white,
            fov: 1.0,
            water: 0.0,
            was_in_water: false,
            start: std::time::Instant::now(),
        }
    }

    pub(super) fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// `marks` (at most `MARKS`, in order) onto `target` for `eye`, seen through `view_proj`
    /// (camera-relative blocks to clip space) from `camera`, tested against `depth` (the
    /// world's, reversed) when there is one, textured from `atlas` (the GUI atlas).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_marks(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        depth: Option<&wgpu::TextureView>,
        atlas: Option<&wgpu::Texture>,
        eye: usize,
        view_proj: Mat4,
        camera: DVec3,
        marks: &[Mark],
    ) {
        let eye = eye.min(1);
        let marks = &marks[..marks.len().min(MARKS)];
        if marks.is_empty() {
            return;
        }
        let atlas_view = atlas
            .unwrap_or(&self.white)
            .create_view(&wgpu::TextureViewDescriptor::default());
        let groups: Vec<wgpu::BindGroup> = marks
            .iter()
            .enumerate()
            .map(|(i, mark)| {
                let corners = mark.corners.map(|c| {
                    let p = DVec3::from_array(c) - camera;
                    [p.x as f32, p.y as f32, p.z as f32, 1.0]
                });
                let textured = mark.uv.is_some() && atlas.is_some();
                let uvs = mark.uv.unwrap_or_default().map(|[u, v]| [u, v, 0.0, 0.0]);
                let uniform = MarkUniform {
                    clip: view_proj.to_cols_array_2d(),
                    corners,
                    uvs,
                    color: mark.color,
                    flags: [
                        f32::from(u8::from(textured)),
                        f32::from(u8::from(mark.invert)),
                        0.0,
                        0.0,
                    ],
                };
                let buffer = &self.mark_uniforms[eye][i];
                queue.write_buffer(buffer, 0, bytemuck::bytes_of(&uniform));
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("VR view mark"),
                    layout: &self.mark_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&atlas_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                    ],
                })
            })
            .collect();
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("VR view marks"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: depth.map(|view| wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        for (mark, group) in marks.iter().zip(&groups) {
            let d = match (depth.is_some(), mark.occluded) {
                (false, _) => Depth::None,
                (true, true) => Depth::Test,
                (true, false) => Depth::Always,
            } as usize;
            pass.set_pipeline(&self.marks[usize::from(mark.invert)][d]);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..4, 0..1);
        }
    }

    /// A VR mod's `triangles` (camera-relative, three vertices each) onto `target` for `eye`,
    /// seen through `view_proj`, the textured ones from `atlas` (the GUI atlas).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_triangles(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        atlas: Option<&wgpu::Texture>,
        eye: usize,
        view_proj: Mat4,
        triangles: &[WorldVertex],
    ) {
        let eye = eye.min(1);
        let count = triangles.len() / 3 * 3;
        if count == 0 {
            return;
        }
        if self.tri_vertices[eye].as_ref().is_none_or(|(_, room)| *room < count) {
            let room = count.next_power_of_two();
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("VR world triangles"),
                size: (room * std::mem::size_of::<WorldVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.tri_vertices[eye] = Some((buffer, room));
        }
        let Some((vertices, _)) = &self.tri_vertices[eye] else { return };
        queue.write_buffer(vertices, 0, bytemuck::cast_slice(&triangles[..count]));
        queue.write_buffer(
            &self.tri_uniforms[eye],
            0,
            bytemuck::bytes_of(&view_proj.to_cols_array_2d()),
        );
        let atlas_view = atlas
            .unwrap_or(&self.white)
            .create_view(&wgpu::TextureViewDescriptor::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("VR world triangles"),
            layout: &self.mark_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.tri_uniforms[eye].as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("VR world triangles"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.tris);
        pass.set_bind_group(0, &group, &[]);
        pass.set_vertex_buffer(0, vertices.slice(..(count * std::mem::size_of::<WorldVertex>()) as u64));
        pass.draw(0..count as u32, 0..1);
    }

    /// `renderFaceInBlock`: black over the whole of `target` (`inBlock` is 0 or 1 in
    /// Vivecraft_118: `getNearOpaqueBlock` returns 1 whenever it finds a block).
    pub(super) fn draw_black(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        eye: usize,
    ) {
        let (buffer, group) = &self.shades[eye.min(1)][0];
        let uniform = ShadeUniform {
            params: [0.0, 1.0, 0.0, 0.0],
            color: [0.0, 0.0, 0.0, 1.0],
        };
        queue.write_buffer(buffer, 0, bytemuck::bytes_of(&uniform));
        self.shade_pass(encoder, target, group, "VR eye in a block");
    }

    /// Vivecraft's per-eye post pass over the finished `target` of `eye` (0 left), as
    /// `Minecraft.renderSingleView` runs `fovreduction.fsh` after each eye: `copy_from` is the
    /// texture `target` views when it can be copied (the water wobble reads a copy; without it
    /// only the wobble is left out), `shaders` a shader pack is on (`Config.isShaders()`: no
    /// water effect).
    ///
    /// The vignette's radius (`Minecraft.fov`) closes 0.05 a view down to `fovReductionMin`
    /// while the player moves with `useFOVReduction`, opens 0.01 a view up to 0.8 otherwise,
    /// and is 1 (none) when off; the pumpkin makes it 0.3 with no border, rimmed orange. The
    /// water effect is 2.3 when the eye goes into or out of water, then falls 1/120 a view in
    /// water and 1/60 out of it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_post(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        copy_from: Option<&wgpu::Texture>,
        eye: usize,
        reduction: Option<FovReduction>,
        effects: EyeEffects,
        shaders: bool,
    ) {
        let eye = eye.min(1);
        match reduction {
            Some(r) if r.moving => self.fov = (self.fov - 0.05).max(r.min),
            Some(_) => self.fov = (self.fov + 0.01).min(0.8),
            None => self.fov = 1.0,
        }
        let time = self.start.elapsed().as_secs_f32();
        let pumpkin;
        if effects.in_world {
            if self.was_in_water != effects.in_water {
                self.water = 2.3;
            } else {
                self.water -= if effects.in_water { 1.0 / 120.0 } else { 1.0 / 60.0 };
                self.water = self.water.max(0.0);
            }
            self.was_in_water = effects.in_water;
            if shaders {
                self.water = 0.0;
            }
            pumpkin = effects.pumpkin;
        } else {
            self.water = 0.0;
            pumpkin = false;
        }
        // The wobble (`water > 0`; `portal` is never on in Vivecraft_118).
        if self.water > 0.0
            && let Some(source) = copy_from
        {
            self.draw_warp(device, queue, encoder, target, source, eye, time);
        }
        // The tints, each `mix(c, tinted c, a)` a scale per channel: water `(0, 0, b)` by 0.1,
        // red `(r, 0, 0)`, blue `(0, g / 2, b)`, black.
        let mut scale = [1.0f32; 3];
        if self.water > 0.0 {
            scale = [scale[0] * 0.9, scale[1] * 0.9, scale[2]];
        }
        if effects.red > 0.0 {
            let a = effects.red;
            scale = [scale[0], scale[1] * (1.0 - a), scale[2] * (1.0 - a)];
        }
        if effects.blue > 0.0 {
            let a = effects.blue;
            scale = [scale[0] * (1.0 - a), scale[1] * (1.0 - a / 2.0), scale[2]];
        }
        if effects.black > 0.0 {
            scale = scale.map(|c| c * (1.0 - effects.black));
        }
        if scale != [1.0; 3] {
            let (buffer, group) = &self.shades[eye][2];
            let uniform = ShadeUniform {
                params: [2.0, 0.0, 0.0, 0.0],
                color: [scale[0], scale[1], scale[2], 1.0],
            };
            queue.write_buffer(buffer, 0, bytemuck::bytes_of(&uniform));
            self.shade_pass_with(encoder, target, group, &self.tint, "VR eye tint");
        }
        let (radius, border, rim) = if pumpkin {
            (0.3, 0.0, ORANGE)
        } else {
            (self.fov, 0.06, [0.0, 0.0, 0.0, 1.0])
        };
        if radius >= 0.8 {
            return;
        }
        // `circle_center = (0.5 + eye * circle_offset, 0.5)`, `eye` 1 for LEFT, -1 for RIGHT;
        // `fovRedutioncOffset`. Guess: its default 0.1 while FOV reduction is off (the mod only
        // sends it with the reduction).
        let offset = reduction.map_or(0.1, |r| r.offset);
        let side = if eye == 0 { 1.0 } else { -1.0 };
        let (buffer, group) = &self.shades[eye][1];
        let uniform = ShadeUniform {
            params: [1.0, radius, border, 0.5 + side * offset],
            color: rim,
        };
        queue.write_buffer(buffer, 0, bytemuck::bytes_of(&uniform));
        self.shade_pass(encoder, target, group, "VR eye vignette");
    }

    /// The water wobble: `source` (what `target` views) copied, then drawn back displaced.
    #[allow(clippy::too_many_arguments)]
    fn draw_warp(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        source: &wgpu::Texture,
        eye: usize,
        time: f32,
    ) {
        let size = [source.width(), source.height()];
        let format = source.format();
        if !source.usage().contains(wgpu::TextureUsages::COPY_SRC)
            || source.sample_count() != 1
            || format.remove_srgb_suffix() != self.format.remove_srgb_suffix()
        {
            return;
        }
        if self.copy.as_ref().is_none_or(|c| c.2 != size || c.3 != format) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("VR eye copy"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[self.format],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                format: Some(self.format),
                ..Default::default()
            });
            self.copy = Some((texture, view, size, format));
        }
        let Some((texture, view, _, _)) = &self.copy else { return };
        encoder.copy_texture_to_texture(
            source.as_image_copy(),
            texture.as_image_copy(),
            wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
        );
        let buffer = &self.warp_uniforms[eye];
        let uniform = WarpUniform {
            params: [self.water, time, 0.0, 0.0],
        };
        queue.write_buffer(buffer, 0, bytemuck::bytes_of(&uniform));
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("VR eye wobble"),
            layout: &self.warp_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        self.shade_pass_with(encoder, target, &group, &self.warp, "VR eye wobble");
    }

    fn shade_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        group: &wgpu::BindGroup,
        label: &str,
    ) {
        self.shade_pass_with(encoder, target, group, &self.shade, label);
    }

    fn shade_pass_with(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        group: &wgpu::BindGroup,
        pipeline: &wgpu::RenderPipeline,
        label: &str,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use crate::xr_bridge::Blockers;

    #[test]
    fn blockers_find_a_block_within_the_margin() {
        let mut b = Blockers {
            origin: [10, 64, -3],
            bits: 0,
        };
        let bit = b.bit([11, 64, -3]).unwrap();
        b.bits |= 1 << bit;
        assert!(b.near([10.99, 64.5, -2.5], 0.02));
        assert!(!b.near([10.95, 64.5, -2.5], 0.02));
        assert!(b.bit([13, 64, -3]).is_none());
    }
}
