//! wgpu 26 renderer: tree mesh, instanced lights, GPU-computed snow and a
//! CPU-drawn HUD overlay. All shaders are inline (prelude + include_str).

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Instant;
use winit::window::Window;

use crate::common::*;
use crate::geometry;
use crate::hud;

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

fn shader(device: &wgpu::Device, label: &str, src: String) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(Cow::Owned(src)),
    })
}

fn prelude(extra: &str) -> String {
    format!("{}\n{}\n", GLOBALS_WGSL, extra)
}

pub struct Renderer {
    pub window: Arc<Window>,

    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth_view: wgpu::TextureView,

    globals_buf: wgpu::Buffer,
    scene_bg: wgpu::BindGroup,
    snow_compute_bg: wgpu::BindGroup,
    hud_bg: wgpu::BindGroup,

    tree_vbuf: wgpu::Buffer,
    tree_count: u32,
    tree_pipe: wgpu::RenderPipeline,

    light_vbuf: wgpu::Buffer,
    light_count: u32,
    light_pipe: wgpu::RenderPipeline,

    particle_buf: wgpu::Buffer,
    particle_count: u32,
    snow_compute_pipe: wgpu::ComputePipeline,
    snow_render_pipe: wgpu::RenderPipeline,

    hud_tex: wgpu::Texture,
    hud_pipe: wgpu::RenderPipeline,

    pub stat: FrameStat,
    pub toggle: HudToggle,
    pub backend: BackendInfo,
    source: AutoSource,
    params: EffectParams,

    last_frame: Instant,
    frame_index: u64,
}

impl Renderer {
    pub fn new(window: Arc<Window>) -> anyhow::Result<Self> {
        let backends = choose_backends();
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends,
            ..Default::default()
        });

        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);

        let surface = instance.create_surface(window.clone())?;

        let (adapter, info, all_adapters) = pollster::block_on(async {
            // wgpu 26 returns Result<Adapter, RequestAdapterError> here
            // (older wgpu returned Option), so this is map_err, not ok_or_else.
            let a = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: false,
                })
                .await
                .map_err(|e| anyhow::anyhow!("no compatible GPU adapter: {e}"))?;
            let i = a.get_info();
            let list: Vec<wgpu::AdapterInfo> = instance
                .enumerate_adapters(backends)
                .into_iter()
                .map(|x| x.get_info())
                .collect();
            Ok::<_, anyhow::Error>((a, i, list))
        })?;

        let backend = BackendInfo::from_wgpu(&info, &all_adapters);
        log::info!("active backend: {} | adapter: {}", backend.active, backend.adapter_name);
        log::info!("available backends: {:?}", backend.available);

        let (device, queue) = pollster::block_on(async {
            adapter
                .request_device(&wgpu::DeviceDescriptor {
                    label: None,
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    ..Default::default()
                })
                .await
        })?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let present_mode = match std::env::var("PRESENT_MODE").as_deref() {
            Ok("fifo") if caps.present_modes.contains(&wgpu::PresentMode::Fifo) => wgpu::PresentMode::Fifo,
            Ok("mailbox") if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) => wgpu::PresentMode::Mailbox,
            Ok("immediate") if caps.present_modes.contains(&wgpu::PresentMode::Immediate) => wgpu::PresentMode::Immediate,
            _ => caps.present_modes[0], // 默认回退
        };


        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode, // 👈 这里使用上面计算出来的变量
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        
        surface.configure(&device, &config);
        let depth_view = make_depth(&device, width, height);

        // ---- Uniforms -----------------------------------------------------
        let globals_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: 36 * 4,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // ---- Shader modules -----------------------------------------------
        let tree_shader = shader(
            &device,
            "tree",
            prelude("") + include_str!("../shaders/tree.wgsl"),
        );
        let light_shader = shader(
            &device,
            "lights",
            prelude("") + include_str!("../shaders/lights.wgsl"),
        );
        let snow_cs = shader(
            &device,
            "snow compute",
            prelude(PARTICLE_WGSL) + include_str!("../shaders/snow.wgsl"),
        );
        let snow_vs = shader(
            &device,
            "snow render",
            prelude("") + include_str!("../shaders/snow_render.wgsl"),
        );
        let hud_shader = shader(
            &device,
            "hud",
            prelude("") + include_str!("../shaders/hud.wgsl"),
        );

        // ---- Bind group layouts -------------------------------------------
        let scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let compute_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("snow compute bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let hud_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hud bgl"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        // ---- Geometry buffers ---------------------------------------------
        let tree = geometry::tree_vertices();
        let tree_count = tree.len() as u32;
        let tree_vbuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tree vertices"),
            size: (std::mem::size_of_val(tree.as_slice())) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&tree_vbuf, 0, bytemuck::cast_slice(&tree));

        let lights = geometry::light_instances();
        let light_count = lights.len() as u32;
        let light_vbuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("light instances"),
            size: (std::mem::size_of_val(lights.as_slice())) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&light_vbuf, 0, bytemuck::cast_slice(&lights));

        let particles = geometry::initial_particles();
        let particle_count = particles.len() as u32;
        let particle_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("snow particles"),
            size: (std::mem::size_of_val(particles.as_slice())) as u64,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&particle_buf, 0, bytemuck::cast_slice(&particles));

        // ---- Bind groups ---------------------------------------------------
        let scene_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene bg"),
            layout: &scene_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buf.as_entire_binding(),
            }],
        });

        let snow_compute_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("snow compute bg"),
            layout: &compute_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: particle_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: globals_buf.as_entire_binding() },
            ],
        });

        // ---- HUD texture ---------------------------------------------------
        let hud_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hud texture"),
            size: wgpu::Extent3d { width: hud::HUD_W, height: hud::HUD_H, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let hud_view = hud_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let hud_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("hud sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let hud_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hud bg"),
            layout: &hud_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&hud_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&hud_sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: globals_buf.as_entire_binding() },
            ],
        });

        // ---- Pipelines -----------------------------------------------------
        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene layout"),
            bind_group_layouts: &[&scene_bgl],
            push_constant_ranges: &[],
        });
        let compute_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("compute layout"),
            bind_group_layouts: &[&compute_bgl],
            push_constant_ranges: &[],
        });
        let hud_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hud layout"),
            bind_group_layouts: &[&hud_bgl],
            push_constant_ranges: &[],
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<geometry::Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x3 },
                wgpu::VertexAttribute { offset: 12, shader_location: 1, format: wgpu::VertexFormat::Float32x3 },
                wgpu::VertexAttribute { offset: 24, shader_location: 2, format: wgpu::VertexFormat::Float32x3 },
            ],
        };
        let light_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<geometry::Light>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x4 },
                wgpu::VertexAttribute { offset: 16, shader_location: 1, format: wgpu::VertexFormat::Float32x4 },
            ],
        };
        let particle_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<geometry::Particle>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x4 },
                wgpu::VertexAttribute { offset: 16, shader_location: 1, format: wgpu::VertexFormat::Float32x4 },
            ],
        };

        let depth = |write: bool| Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: write,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        });

        let tree_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tree pipeline"),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState {
                module: &tree_shader,
                entry_point: Some("vs_main"),
                buffers: std::slice::from_ref(&vertex_layout),
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &tree_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            // No back-face culling: winding of the procedurally generated
            // cone tiers is not guaranteed, and a wrong cull would hide the tree.
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: depth(true),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let light_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("lights pipeline"),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState {
                module: &light_shader,
                entry_point: Some("vs_main"),
                buffers: &[light_layout],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &light_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: depth(false),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let snow_render_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("snow render pipeline"),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState {
                module: &snow_vs,
                entry_point: Some("vs_main"),
                buffers: &[particle_layout],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &snow_vs,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: depth(false),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let snow_compute_pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("snow compute pipeline"),
            layout: Some(&compute_layout),
            module: &snow_cs,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let hud_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hud pipeline"),
            layout: Some(&hud_layout),
            vertex: wgpu::VertexState {
                module: &hud_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &hud_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            // The main pass has a depth attachment; give the HUD a compatible
            // state that never rejects and never writes depth.
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Always,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        Ok(Self {
            window,
            surface,
            device,
            queue,
            config,
            depth_view,
            globals_buf,
            scene_bg,
            snow_compute_bg,
            hud_bg,
            tree_vbuf,
            tree_count,
            tree_pipe,
            light_vbuf,
            light_count,
            light_pipe,
            particle_buf,
            particle_count,
            snow_compute_pipe,
            snow_render_pipe,
            hud_tex,
            hud_pipe,
            stat: FrameStat::new(120),
            toggle: HudToggle::default(),
            backend,
            source: AutoSource::new(),
            params: EffectParams::default(),
            last_frame: Instant::now(),
            frame_index: 0,
        })
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        let (w, h) = (w.max(1), h.max(1));
        if self.config.width == w && self.config.height == h { return; }
        self.config.width = w;
        self.config.height = h;
        self.surface.configure(&self.device, &self.config);
        self.depth_view = make_depth(&self.device, w, h);
    }

    pub fn toggle_key(&mut self, code: winit::keyboard::KeyCode) -> bool {
        use winit::keyboard::KeyCode as K;
        match code {
            K::F1 => self.toggle.enable_hud = !self.toggle.enable_hud,
            K::F2 => self.toggle.show_fps = !self.toggle.show_fps,
            K::F3 => self.toggle.show_frame_ms = !self.toggle.show_frame_ms,
            K::F4 => self.toggle.show_p1 = !self.toggle.show_p1,
            K::F5 => self.toggle.show_backend = !self.toggle.show_backend,
            _ => return false,
        }
        true
    }

    pub fn render(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        self.stat.push(dt * 1000.0);

        self.params = self.source.update(dt);
        self.frame_index += 1;

        let (w, h) = (self.config.width, self.config.height);
        let t = self.params.time;

        // slow orbiting camera
        let a = t * 0.12;
        let eye = [a.sin() * 8.5, 3.4, a.cos() * 8.5];
        let (view, right, up) = look_at(eye, [0.0, 0.35, 0.0], [0.0, 1.0, 0.0]);
        let proj = perspective(50f32.to_radians(), w as f32 / h as f32, 0.1, 100.0);
        let vp = mat4_mul(&proj, &view);

        let g = GlobalsBuilder::new()
            .view_proj(&vp)
            .basis(right, up)
            .params(t, dt, self.params.light_flash_rate, self.params.wind)
            .params2(self.params.snow_speed, self.params.snow_density, self.params.gesture_strength)
            .screen(w, h)
            .d;
        self.queue.write_buffer(&self.globals_buf, 0, bytemuck::cast_slice(&[g]));

        // HUD only needs refreshing a few times per second.
        if self.frame_index % 6 == 1 {
            let rgba = hud::build(&self.stat, &self.toggle, &self.backend, self.particle_count, &self.params);
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.hud_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(hud::HUD_W * 4),
                    rows_per_image: Some(hud::HUD_H),
                },
                wgpu::Extent3d { width: hud::HUD_W, height: hud::HUD_H, depth_or_array_layers: 1 },
            );
        }

        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            Err(e) => { log::error!("surface error: {e:?}"); return; }
        };
        let view_tex = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());

        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });

        // 1. Compute: update snow positions.
        {
            let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("snow update"),
                timestamp_writes: None,
            });
            cp.set_pipeline(&self.snow_compute_pipe);
            cp.set_bind_group(0, &self.snow_compute_bg, &[]);
            cp.dispatch_workgroups(self.particle_count.div_ceil(64), 1, 1);
        }

        // 2. Render scene + HUD.
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view_tex,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.012, g: 0.020, b: 0.055, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            rp.set_pipeline(&self.tree_pipe);
            rp.set_bind_group(0, &self.scene_bg, &[]);
            rp.set_vertex_buffer(0, self.tree_vbuf.slice(..));
            rp.draw(0..self.tree_count, 0..1);

            rp.set_pipeline(&self.light_pipe);
            rp.set_vertex_buffer(0, self.light_vbuf.slice(..));
            rp.draw(0..6, 0..self.light_count);

            rp.set_pipeline(&self.snow_render_pipe);
            rp.set_vertex_buffer(0, self.particle_buf.slice(..));
            rp.draw(0..6, 0..(self.particle_count as f32 * self.params.snow_density) as u32);

            rp.set_pipeline(&self.hud_pipe);
            rp.set_bind_group(0, &self.hud_bg, &[]);
            rp.draw(0..6, 0..1);
        }

        self.queue.submit(std::iter::once(enc.finish()));
        frame.present();
    }
}

fn make_depth(device: &wgpu::Device, w: u32, h: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}
