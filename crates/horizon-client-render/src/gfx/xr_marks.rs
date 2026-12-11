//! Starling VR: what each eye draws besides the world, as Vivecraft's `GameRenderer` does in its
//! eye passes: the game's marks in the world (`xr_bridge::view_marks`: the crosshair at the aim
//! ray's end, `renderCrosshairAtDepth`; the shadow under the feet, `renderVrShadow`), the black
//! over a view whose eye is in a block (`renderFaceOverlay` / `renderFaceInBlock`), and the
//! comfort vignette (`fovreduction.fsh`'s FOV reduction).

use glam::{DVec3, Mat4};

use crate::xr_bridge::{FovReduction, Mark};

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
}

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
    mark_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// `[eye][mark]`, so no eye's write overtakes another's draw in the same submission.
    mark_uniforms: [[wgpu::Buffer; MARKS]; 2],
    /// `[eye][0 black, 1 vignette]`, with their bind groups.
    shades: [[(wgpu::Buffer, wgpu::BindGroup); 2]; 2],
    /// A white texel for an untextured mark when there is no atlas yet.
    white: wgpu::Texture,
    /// The comfort vignette's radius (`Minecraft.fov`), moved each eye as Vivecraft moves it.
    fov: f32,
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
            mark_layout,
            sampler,
            mark_uniforms: [
                [mark_uniform(), mark_uniform()],
                [mark_uniform(), mark_uniform()],
            ],
            shades: [[shade_entry(), shade_entry()], [shade_entry(), shade_entry()]],
            white,
            fov: 1.0,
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
        };
        queue.write_buffer(buffer, 0, bytemuck::bytes_of(&uniform));
        self.shade_pass(encoder, target, group, "VR eye in a block");
    }

    /// Vivecraft's FOV reduction for `eye` (0 left): its radius closes 0.05 a view down to
    /// `fovReductionMin` while the player moves, opens 0.01 a view up to 0.8 otherwise, and is
    /// 1 (none) when off (`Minecraft`, per eye, before `fovreduction.fsh`). Drawn below 0.8.
    pub(super) fn draw_vignette(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        eye: usize,
        reduction: Option<FovReduction>,
    ) {
        match reduction {
            Some(r) if r.moving => self.fov = (self.fov - 0.05).max(r.min),
            Some(_) => self.fov = (self.fov + 0.01).min(0.8),
            None => self.fov = 1.0,
        }
        let Some(r) = reduction.filter(|_| self.fov < 0.8) else {
            return;
        };
        // `circle_center = (0.5 + eye * circle_offset, 0.5)`, `eye` 1 for LEFT, -1 for RIGHT.
        let side = if eye == 0 { 1.0 } else { -1.0 };
        let (buffer, group) = &self.shades[eye.min(1)][1];
        let uniform = ShadeUniform {
            params: [1.0, self.fov, 0.06, 0.5 + side * r.offset],
        };
        queue.write_buffer(buffer, 0, bytemuck::bytes_of(&uniform));
        self.shade_pass(encoder, target, group, "VR comfort vignette");
    }

    fn shade_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        group: &wgpu::BindGroup,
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
        pass.set_pipeline(&self.shade);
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
