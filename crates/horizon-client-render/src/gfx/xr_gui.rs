//! Starling VR: Vivecraft's `guiFramebuffer`. In the world, the GUI (the HUD and any screen) is
//! drawn as on the flat window into a picture of its own, and that picture on a quad in the
//! room in each eye (`GameRenderer.renderGuiLayer`), where Vivecraft's `GuiHandler` puts it
//! (a VR mod, through horizon-xr's `ext`).

use glam::{Mat4, Quat, Vec3};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    clip: [[f32; 4]; 4],
    cursor: [f32; 4],
    picture: [f32; 4],
}

pub(super) struct XrGui {
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// One per eye, so neither overwrites the other's before it is drawn.
    uniforms: [wgpu::Buffer; 2],
    target: Option<(wgpu::Texture, wgpu::TextureView, [wgpu::BindGroup; 2])>,
}

impl XrGui {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("VR GUI"),
            source: wgpu::ShaderSource::Wgsl(include_str!("xr_gui.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("VR GUI bindings"),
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
            label: Some("VR GUI"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        // The picture is premultiplied (the shader makes it so).
        let blend = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("VR GUI quad"),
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
                    blend: Some(wgpu::BlendState {
                        color: blend,
                        alpha: blend,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                // renderGuiLayer: RenderSystem.disableCull().
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        // GL_LINEAR: the picture is several times the quad's pixels in the lens.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("VR GUI"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let uniform = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("VR GUI quad"),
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
            uniforms: [uniform(), uniform()],
            target: None,
        }
    }

    pub(super) fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// The GUI's picture, `size` big, cleared: the HUD draws into it.
    pub(super) fn begin(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        size: [u32; 2],
    ) -> &wgpu::TextureView {
        let fits = self
            .target
            .as_ref()
            .is_some_and(|(t, _, _)| t.width() == size[0] && t.height() == size[1]);
        if !fits {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("VR GUI picture"),
                size: wgpu::Extent3d {
                    width: size[0].max(1),
                    height: size[1].max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let group = |uniform: &wgpu::Buffer| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("VR GUI quad"),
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
            let groups = [group(&self.uniforms[0]), group(&self.uniforms[1])];
            self.target = Some((texture, view, groups));
        }
        let (_, view, _) = self.target.as_ref().expect("made above");
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("VR GUI clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        view
    }

    /// Draws the picture on `panel`'s quad, seen through `projection` (the eye's lens), into
    /// `target`. `gui_scale` is the GUI's pixels per GUI unit, for the cursor's size.
    pub(super) fn draw(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        eye: usize,
        projection: Mat4,
        panel: &crate::xr_bridge::GuiPanel,
        gui_scale: f32,
        menu_crosshair_scale: f32,
    ) {
        let Some((texture, _, groups)) = &self.target else { return };
        let [x, y, z, w] = panel.rotation;
        let model = Mat4::from_scale_rotation_translation(
            Vec3::new(panel.size[0], panel.size[1], 1.0),
            Quat::from_xyzw(x, y, z, w).normalize(),
            Vec3::from(panel.centre),
        );
        // Gui.drawMouseMenuQuad: icons.png's crosshair (15 GUI pixels across, its arms one
        // wide) drawn 16 × menuCrosshairScale GUI pixels big.
        let size = 16.0 * menu_crosshair_scale * gui_scale;
        let cursor = match panel.cursor {
            Some([u, v]) => [u, v, size * 0.5, (size / 15.0 * 0.5).max(1.0)],
            None => [-1.0, -1.0, 0.0, 0.0],
        };
        let uniform = Uniform {
            clip: (projection * model).to_cols_array_2d(),
            cursor,
            picture: [
                texture.width() as f32,
                texture.height() as f32,
                0.0,
                panel.alpha,
            ],
        };
        let eye = eye.min(1);
        queue.write_buffer(&self.uniforms[eye], 0, bytemuck::bytes_of(&uniform));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("VR GUI quad"),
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
        pass.set_bind_group(0, &groups[eye], &[]);
        pass.draw(0..4, 0..1);
    }
}
