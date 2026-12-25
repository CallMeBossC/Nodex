use std::sync::Arc;

use egui_wgpu::ScreenDescriptor;
use nodex_platform::DecodedFrame;
use nodex_protocol::StreamConfig;
use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::client::SessionTelemetry;
use crate::hud::{draw_hud, load_cjk_fonts, HudAction, HudState};

pub struct GpuRenderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    video_texture: Option<wgpu::Texture>,
    video_bind_group: Option<wgpu::BindGroup>,
    video_size: (u32, u32),
    tex_format: wgpu::TextureFormat,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    pub hud: HudState,
}

impl GpuRenderer {
    pub fn new(
        window: Arc<Window>,
        initial_cfg: StreamConfig,
        is_loopback: bool,
    ) -> anyhow::Result<Self> {
        let size = window.inner_size();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone())?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))?;

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("nodex-viewer-device"),
            ..Default::default()
        }))?;

        let caps = surface.get_capabilities(&adapter);
        let surface_format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let present_mode = if caps
            .present_modes
            .contains(&wgpu::PresentMode::Mailbox)
        {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::AutoVsync
        };

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        };
        surface.configure(&device, &config);

        // Match texture sRGB-ness to surface format to prevent washed-out double-gamma.
        let tex_format = if surface_format.is_srgb() {
            wgpu::TextureFormat::Bgra8UnormSrgb
        } else {
            wgpu::TextureFormat::Bgra8Unorm
        };

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nodex-video-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("video.wgsl").into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nodex-video-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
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

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nodex-video-pl"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nodex-video-pipeline"),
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
                    format: surface_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nodex-video-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let egui_ctx = egui::Context::default();
        load_cjk_fonts(&egui_ctx);
        let mut egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &*window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        egui_state.set_clipboard_shortcuts(false);
        let egui_renderer = egui_wgpu::Renderer::new(
            &device,
            surface_format,
            egui_wgpu::RendererOptions::default(),
        );

        let mut this = Self {
            surface,
            device,
            queue,
            config,
            pipeline,
            bind_group_layout,
            sampler,
            video_texture: None,
            video_bind_group: None,
            video_size: (0, 0),
            tex_format,
            egui_ctx,
            egui_state,
            egui_renderer,
            hud: HudState::new(initial_cfg, is_loopback),
        };
        // Seed a light placeholder texture so render pass always has valid bindings.
        let seed = [250u8, 247, 245, 255];
        this.upload_bgra(1, 1, &seed);
        Ok(this)
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
        }
    }

    pub fn on_window_event(
        &mut self,
        window: &Window,
        event: &winit::event::WindowEvent,
    ) -> bool {
        if matches!(
            event,
            winit::event::WindowEvent::KeyboardInput { .. } | winit::event::WindowEvent::Ime(_)
        ) {
            return false;
        }
        let resp = self.egui_state.on_window_event(window, event);
        resp.consumed
    }

    pub fn upload_frame(&mut self, frame: &DecodedFrame) {
        if frame.width > 0 && frame.height > 0 && frame.bgra.len() == (frame.width * frame.height * 4) as usize {
            self.upload_bgra(frame.width, frame.height, &frame.bgra);
        }
    }

    fn upload_bgra(&mut self, width: u32, height: u32, bgra: &[u8]) {
        if self.video_size != (width, height) || self.video_texture.is_none() {
            let tex = self.device.create_texture_with_data(
                &self.queue,
                &wgpu::TextureDescriptor {
                    label: Some("nodex-video-tex"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.tex_format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                bgra,
            );
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("nodex-video-bg"),
                layout: &self.bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            self.video_texture = Some(tex);
            self.video_bind_group = Some(bg);
            self.video_size = (width, height);
        } else if let Some(tex) = &self.video_texture {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bgra,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    /// Computes aspect-fitted video rect `(x, y, w, h)` in physical window pixels.
    pub fn video_viewport_rect(&self) -> (f32, f32, f32, f32) {
        let win_w = self.config.width as f32;
        let win_h = self.config.height as f32;
        let (vw, vh) = self.video_size;
        if vw <= 1 || vh <= 1 || win_w <= 0.0 || win_h <= 0.0 {
            return (0.0, 0.0, win_w.max(1.0), win_h.max(1.0));
        }
        let video_aspect = vw as f32 / vh as f32;
        let win_aspect = win_w / win_h;
        if win_aspect > video_aspect {
            let h = win_h;
            let w = h * video_aspect;
            ((win_w - w) * 0.5, 0.0, w, h)
        } else {
            let w = win_w;
            let h = w / video_aspect;
            (0.0, (win_h - h) * 0.5, w, h)
        }
    }

    pub fn render(
        &mut self,
        window: &Window,
        telemetry: &SessionTelemetry,
    ) -> anyhow::Result<(Vec<HudAction>, bool, bool)> {
        let surface_tex = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return Ok((Vec::new(), false, false));
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => {
                return Ok((Vec::new(), false, false));
            }
        };

        let view = surface_tex
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let raw_input = self.egui_state.take_egui_input(window);
        let mut actions = Vec::new();
        let mut pointer_over_hud = false;
        let full_output = self.egui_ctx.run_ui(raw_input, |ui| {
            pointer_over_hud = draw_hud(ui.ctx(), &mut self.hud, telemetry, &mut actions);
        });
        self.egui_state
            .handle_platform_output(window, full_output.platform_output);

        let screen_desc = ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: window.scale_factor() as f32,
        };
        let tris = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        for (id, deltas) in &full_output.textures_delta.set {
            for delta in deltas {
                self.egui_renderer
                    .update_texture(&self.device, &self.queue, *id, delta);
            }
        }

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("nodex-render-encoder"),
            });

        self.egui_renderer
            .update_buffers(&self.device, &self.queue, &mut encoder, &tris, &screen_desc);

        // Pass 1: Clear + draw aspect-fitted remote video quad once real frames arrive
        let has_video = self.video_size.0 > 1 && self.video_size.1 > 1;
        let clear_color = if has_video {
            wgpu::Color {
                r: 0.06,
                g: 0.09,
                b: 0.14,
                a: 1.0,
            }
        } else {
            wgpu::Color {
                r: 0.945,
                g: 0.961,
                b: 0.976,
                a: 1.0,
            }
        };
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("nodex-video-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if has_video {
                let (vx, vy, vw, vh) = self.video_viewport_rect();
                rpass.set_viewport(vx, vy, vw, vh, 0.0, 1.0);
                rpass.set_pipeline(&self.pipeline);
                if let Some(bg) = &self.video_bind_group {
                    rpass.set_bind_group(0, bg, &[]);
                    rpass.draw(0..3, 0..1);
                }
            }
        }

        // Pass 2: Composite egui floating HUD overlay on top (LoadOp::Load)
        {
            let rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("nodex-hud-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mut rpass = rpass.forget_lifetime();
            self.egui_renderer
                .render(&mut rpass, &tris, &screen_desc);
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        self.queue.present(surface_tex);

        for id in &full_output.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }

        let wants_repaint = full_output
            .viewport_output
            .values()
            .any(|v| v.repaint_delay <= std::time::Duration::from_millis(50));

        Ok((actions, pointer_over_hud, wants_repaint))
    }
}
