//! Starling VR: Vivecraft's spyglass views (`VRRenderer.telescopeFramebufferR` / `L`, drawn in
//! its SCOPER / SCOPEL render passes, `VRPassHelper`). While a spyglass is held up to an eye
//! (`xr_bridge::scopes`, from the VR mod's `TelescopeTracker`), the world is drawn from its lens
//! into a picture of its own (`Renderer::draw_xr_scopes`), and each eye shows that picture on
//! the spyglass's lens in the hand (`ItemInHandRenderer.renderArmWithItem`'s Telescope type,
//! `GameRenderer.DrawScopeFB`).

use glam::{Mat4, Quat, Vec3};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    clip: [[f32; 4]; 4],
    tint: [f32; 4],
}

/// A hand's picture: the texture its view is drawn into, bound for each eye.
struct Picture {
    texture: wgpu::Texture,
    groups: [wgpu::BindGroup; 2],
    /// A view has been drawn into it.
    drawn: bool,
}

pub(super) struct XrScope {
    /// The eyes' frame format the lenses are drawn onto.
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// `[hand][eye]`, so no eye's or hand's write overtakes another's draw.
    uniforms: [[wgpu::Buffer; 2]; 2],
    pictures: [Option<Picture>; 2],
    /// This frame's lenses (0 left hand, 1 right): the quad (camera-relative, the game's axes)
    /// and `viewPercent`.
    shown: [Option<(Mat4, f32)>; 2],
}

/// The spyglass's lens quad in its controller's frame (the aim pose: x right, y up, -z ahead,
/// metres): `applyFirstPersonItemTransforms`' Telescope type (no turn, no offset, the default
/// scale 0.7), then `renderArmWithItem`'s `translate(mainHand ? -0.01875 : 0.01875, 0.215,
/// -0.0626)`, `XP 90`, `YP 180`, `ZP 180`, and `DrawScopeFB`'s quad, 0.0785 across. Guess: the
/// swing (`transformFirstPersonVR`) is left out.
pub(super) fn lens_quad(main_hand: bool) -> Mat4 {
    let x = if main_hand { -0.01875 } else { 0.01875 };
    Mat4::from_scale(Vec3::splat(0.7))
        * Mat4::from_translation(Vec3::new(x, 0.215, -0.0626))
        * Mat4::from_rotation_x(90f32.to_radians())
        * Mat4::from_rotation_y(180f32.to_radians())
        * Mat4::from_rotation_z(180f32.to_radians())
        * Mat4::from_scale(Vec3::new(0.0785, 0.0785, 1.0))
}

/// A pose `(x, y, z, w)` and place as a matrix.
fn pose([x, y, z, w]: [f32; 4], place: [f32; 3]) -> Mat4 {
    Mat4::from_rotation_translation(Quat::from_xyzw(x, y, z, w).normalize(), Vec3::from(place))
}

/// Where `scope`'s camera is, camera-relative in the game's axes, held by the controller at
/// `controller` (`Eye::hands`): the lens's pose from its controller (both in the mod's room),
/// put on the controller the eyes see. Returns the camera's orientation and place.
pub(super) fn lens_camera(scope: &crate::xr_bridge::Scope, controller: Mat4) -> (Quat, Vec3) {
    let room_controller = pose(scope.controller.0, scope.controller.1);
    let room_lens = pose(scope.lens.0, scope.lens.1);
    let (_, rotation, place) =
        (controller * room_controller.inverse() * room_lens).to_scale_rotation_translation();
    (rotation.normalize(), place)
}

impl XrScope {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("VR spyglass lens"),
            source: wgpu::ShaderSource::Wgsl(include_str!("xr_scope.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("VR spyglass lens bindings"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("VR spyglass lens"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("VR spyglass lens"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                cull_mode: None,
                ..Default::default()
            },
            // Guess: drawn over the finished eye without a depth test (the lens is at the
            // hand, in front of the world, where the frame's depth is no longer bound).
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("VR spyglass lens"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let uniform = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("VR spyglass lens"),
                size: std::mem::size_of::<Uniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Self {
            format,
            pipeline,
            layout,
            sampler,
            uniforms: [[uniform(), uniform()], [uniform(), uniform()]],
            pictures: [None, None],
            shown: [None, None],
        }
    }

    pub(super) fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// The lenses shown this frame: none until `show` adds them.
    pub(super) fn clear_shown(&mut self) {
        self.shown = [None, None];
    }

    /// `hand`'s lens (0 left, 1 right) shows its picture this frame on `quad` (camera-relative),
    /// `view_percent` bright.
    pub(super) fn show(&mut self, hand: usize, quad: Mat4, view_percent: f32) {
        self.shown[hand.min(1)] = Some((quad, view_percent.clamp(0.0, 1.0)));
    }

    /// Whether `hand`'s picture holds a view drawn into it.
    pub(super) fn has_picture(&self, hand: usize) -> bool {
        self.pictures[hand.min(1)].as_ref().is_some_and(|p| p.drawn)
    }

    /// `hand` holds no spyglass up: its picture goes.
    pub(super) fn drop_picture(&mut self, hand: usize) {
        self.pictures[hand.min(1)] = None;
    }

    /// The texture `hand`'s view is drawn into, a frame like the offscreen one (`config`'s
    /// size, format and uses) that can also be sampled. `drawn`: whether that view was drawn.
    pub(super) fn picture(
        &mut self,
        device: &wgpu::Device,
        hand: usize,
        config: &wgpu::SurfaceConfiguration,
    ) -> wgpu::Texture {
        let hand = hand.min(1);
        // Sampled in the encoding the eye's frame is written in, so the picture lands unchanged.
        let sampled = if self.format.is_srgb() {
            config.format.add_srgb_suffix()
        } else {
            config.format.remove_srgb_suffix()
        };
        let fits = self.pictures[hand].as_ref().is_some_and(|p| {
            p.texture.width() == config.width
                && p.texture.height() == config.height
                && p.texture.format() == config.format
        });
        if !fits {
            let mut view_formats = config.view_formats.clone();
            for f in [sampled] {
                if f != config.format && !view_formats.contains(&f) {
                    view_formats.push(f);
                }
            }
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("VR spyglass picture"),
                size: wgpu::Extent3d {
                    width: config.width.max(1),
                    height: config.height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: config.format,
                usage: config.usage
                    | wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &view_formats,
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                format: Some(sampled),
                ..Default::default()
            });
            let group = |uniform: &wgpu::Buffer| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("VR spyglass lens"),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: uniform.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                    ],
                })
            };
            let groups = [group(&self.uniforms[hand][0]), group(&self.uniforms[hand][1])];
            self.pictures[hand] = Some(Picture {
                texture,
                groups,
                drawn: false,
            });
        }
        self.pictures[hand]
            .as_ref()
            .map(|p| p.texture.clone())
            .expect("made above")
    }

    /// Whether the view drawn into `hand`'s picture (`picture`) went through.
    pub(super) fn set_drawn(&mut self, hand: usize, drawn: bool) {
        if let Some(p) = &mut self.pictures[hand.min(1)] {
            p.drawn = drawn;
        }
    }

    /// Each shown lens with a picture, onto `target` (the eye's finished frame), seen through
    /// `view_proj` (the eye's lens and view, from camera-relative blocks).
    pub(super) fn draw(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        eye: usize,
        view_proj: Mat4,
    ) {
        let eye = eye.min(1);
        let lenses: Vec<(usize, Mat4, f32)> = (0..2)
            .filter_map(|hand| {
                let (quad, percent) = self.shown[hand]?;
                self.has_picture(hand).then_some((hand, quad, percent))
            })
            .collect();
        if lenses.is_empty() {
            return;
        }
        for &(hand, quad, percent) in &lenses {
            let uniform = Uniform {
                clip: (view_proj * quad).to_cols_array_2d(),
                tint: [percent, 0.0, 0.0, 0.0],
            };
            queue.write_buffer(&self.uniforms[hand][eye], 0, bytemuck::bytes_of(&uniform));
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("VR spyglass lens"),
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
        pass.set_pipeline(&self.pipeline);
        for &(hand, _, _) in &lenses {
            let Some(picture) = &self.pictures[hand] else { continue };
            pass.set_bind_group(0, &picture.groups[eye], &[]);
            pass.draw(0..4, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lens_sits_on_top_of_the_spyglass_facing_up() {
        // Vivecraft's spyglass_in_hand model, scaled 0.7 * 0.625 and moved by (-0.53, -0.5,
        // -0.6): its top's middle is at (-0.0131, 0.1504, -0.0438) in the controller's frame.
        let quad = lens_quad(true);
        let middle = quad.transform_point3(Vec3::ZERO);
        assert!(middle.distance(Vec3::new(-0.013125, 0.1505, -0.04382)) < 1e-3);
        let normal = quad.transform_vector3(Vec3::Z).normalize();
        assert!(normal.distance(Vec3::Y) < 1e-5);
    }

    #[test]
    fn the_lens_camera_follows_its_controller() {
        let scope = crate::xr_bridge::Scope {
            left: false,
            main_hand: true,
            lens: (Quat::from_rotation_x(0.3).to_array(), [1.0, 2.0, 3.0]),
            controller: (Quat::IDENTITY.to_array(), [1.0, 2.0, 3.0]),
            view_percent: 1.0,
            fov_degrees: 8.75,
        };
        let held = Mat4::from_rotation_translation(
            Quat::from_rotation_y(1.0),
            Vec3::new(0.2, -0.3, -0.4),
        );
        let (rotation, place) = lens_camera(&scope, held);
        assert!(place.distance(Vec3::new(0.2, -0.3, -0.4)) < 1e-5);
        assert!(rotation.angle_between(Quat::from_rotation_y(1.0) * Quat::from_rotation_x(0.3)) < 1e-4);
    }
}
