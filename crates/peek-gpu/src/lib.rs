//! PEeK Phase 0 GPU shader & offscreen refraction pipeline for `iced_wgpu`.
//!
//! Renders a single `CommandEncoder` multi-pass showcase:
//! 1. Offscreen pass: `liquid_dome_transition.wgsl` blends `uTexA` and `uTexB` into `uBackdrop`.
//! 2. Screen pass A: blits `uBackdrop` to the target surface.
//! 3. Screen pass B: `liquid_dock_refract.wgsl` samples real pixels from `uBackdrop` behind the dock.
//! 4. Screen pass C: `liquid_glass.wgsl` draws an analytic SDF glass pill with press glow/light.

use std::time::Instant;

use bytemuck::{Pod, Zeroable};
use iced::widget::shader::{self, Viewport};
use iced::{Rectangle, Size};

pub mod posters;
pub mod content_opacity;
pub mod search_genie;
pub mod library_curve;

pub const LIQUID_GLASS_WGSL: &str = include_str!("../../../assets/shaders/liquid_glass.wgsl");
pub const LIQUID_DOCK_REFRACT_WGSL: &str =
    include_str!("../../../assets/shaders/liquid_dock_refract.wgsl");
pub const LIQUID_DOME_TRANSITION_WGSL: &str =
    include_str!("../../../assets/shaders/liquid_dome_transition.wgsl");

const BLIT_WGSL: &str = r#"
struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let c = corners[vid];
    var out: VsOut;
    out.pos = vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(src_tex, src_sampler, in.uv);
}
"#;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct LiquidGlassUniforms {
    pub size_radius: [f32; 4],
    pub rect_viewport: [f32; 4],
    pub base_tint: [f32; 4],
    pub accent: [f32; 4],
    pub glow: [f32; 4],
    pub light: [f32; 4],
    pub droplet: [f32; 4],
    pub params: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct LiquidDockRefractUniforms {
    pub size_radius_bevel: [f32; 4],
    pub opt: [f32; 4],
    pub rect_viewport: [f32; 4],
    pub tint: [f32; 4],
    pub accent: [f32; 4],
    pub glow: [f32; 4],
    pub light: [f32; 4],
    pub lens: [f32; 4],
    pub uv_rect: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct LiquidDomeUniforms {
    pub size_prog_dir: [f32; 4],
    pub origin_str_rad: [f32; 4],
    pub accent_opaque: [f32; 4],
    pub rect_viewport: [f32; 4],
}

#[derive(Debug, Clone, Copy)]
pub struct ShowcasePrimitive {
    pub progress: f32,
    pub direction: f32,
    pub is_radial: bool,
    pub origin: [f32; 2],
    pub lens_center_ratio: f32,
    pub lens_lift: f32,
    pub press_glow: f32,
    pub accent: [f32; 3],
    pub viewport_size: Size,
    pub bounds_origin: [f32; 2],
    pub bounds_size: [f32; 2],
}

pub struct LiquidPipeline {
    format: wgpu::TextureFormat,
    compile_ms: f32,
    logged_init: bool,

    sampler: wgpu::Sampler,

    backdrop_size: (u32, u32),
    backdrop_tex: Option<wgpu::Texture>,
    backdrop_view: Option<wgpu::TextureView>,

    dome_pipeline: wgpu::RenderPipeline,
    dome_buf: wgpu::Buffer,
    dome_bg: wgpu::BindGroup,

    blit_pipeline: wgpu::RenderPipeline,
    blit_bgl: wgpu::BindGroupLayout,
    blit_bg: Option<wgpu::BindGroup>,

    dock_pipeline: wgpu::RenderPipeline,
    dock_bgl: wgpu::BindGroupLayout,
    dock_buf: wgpu::Buffer,
    dock_bg: Option<wgpu::BindGroup>,

    glass_pipeline: wgpu::RenderPipeline,
    glass_buf: wgpu::Buffer,
    glass_bg: wgpu::BindGroup,
}

impl LiquidPipeline {
    fn ensure_backdrop(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.backdrop_size == (w, h) && self.backdrop_view.is_some() {
            return;
        }
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("peek_backdrop_rt"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());

        self.blit_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("peek_blit_bg"),
            layout: &self.blit_bgl,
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
        }));

        self.dock_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("peek_dock_bg"),
            layout: &self.dock_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.dock_buf.as_entire_binding(),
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
        }));

        self.backdrop_size = (w, h);
        self.backdrop_tex = Some(tex);
        self.backdrop_view = Some(view);
    }

    pub fn compile_ms(&self) -> f32 {
        self.compile_ms
    }
}

impl shader::Pipeline for LiquidPipeline {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        let t0 = Instant::now();

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("peek_linear_clamp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let tex_a_view = create_poster_scene_texture(device, queue, format, SceneKind::Champagne);
        let tex_b_view = create_poster_scene_texture(device, queue, format, SceneKind::Sapphire);

        // --- Dome transition pipeline ---
        let dome_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("liquid_dome_transition"),
            source: wgpu::ShaderSource::Wgsl(LIQUID_DOME_TRANSITION_WGSL.into()),
        });
        let dome_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("dome_bgl"),
            entries: &[
                uniform_entry(0),
                texture_entry(1),
                texture_entry(2),
                sampler_entry(3),
            ],
        });
        let dome_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dome_uniforms"),
            size: std::mem::size_of::<LiquidDomeUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let dome_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("dome_bg"),
            layout: &dome_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: dome_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&tex_a_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&tex_b_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let dome_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("dome_layout"),
            bind_group_layouts: &[&dome_bgl],
            push_constant_ranges: &[],
        });
        let dome_pipeline = create_quad_pipeline(
            device,
            "dome_pipeline",
            &dome_layout,
            &dome_shader,
            format,
            None,
        );

        // --- Blit pipeline ---
        let blit_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("peek_blit"),
            source: wgpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
        });
        let blit_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blit_bgl"),
            entries: &[texture_entry(0), sampler_entry(1)],
        });
        let blit_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("blit_layout"),
            bind_group_layouts: &[&blit_bgl],
            push_constant_ranges: &[],
        });
        let blit_pipeline = create_quad_pipeline(
            device,
            "blit_pipeline",
            &blit_layout,
            &blit_shader,
            format,
            None,
        );

        // --- Dock refraction pipeline ---
        let dock_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("liquid_dock_refract"),
            source: wgpu::ShaderSource::Wgsl(LIQUID_DOCK_REFRACT_WGSL.into()),
        });
        let dock_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("dock_bgl"),
            entries: &[uniform_entry(0), texture_entry(1), sampler_entry(2)],
        });
        let dock_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dock_uniforms"),
            size: std::mem::size_of::<LiquidDockRefractUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let dock_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("dock_layout"),
            bind_group_layouts: &[&dock_bgl],
            push_constant_ranges: &[],
        });
        let dock_pipeline = create_quad_pipeline(
            device,
            "dock_pipeline",
            &dock_layout,
            &dock_shader,
            format,
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );

        // --- Analytic liquid glass pill pipeline ---
        let glass_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("liquid_glass"),
            source: wgpu::ShaderSource::Wgsl(LIQUID_GLASS_WGSL.into()),
        });
        let glass_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glass_bgl"),
            entries: &[uniform_entry(0)],
        });
        let glass_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glass_uniforms"),
            size: std::mem::size_of::<LiquidGlassUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let glass_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass_bg"),
            layout: &glass_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: glass_buf.as_entire_binding(),
            }],
        });
        let glass_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glass_layout"),
            bind_group_layouts: &[&glass_bgl],
            push_constant_ranges: &[],
        });
        let glass_pipeline = create_quad_pipeline(
            device,
            "glass_pipeline",
            &glass_layout,
            &glass_shader,
            format,
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );

        let compile_ms = t0.elapsed().as_secs_f32() * 1000.0;
        println!(
            "{{\"event\":\"gpu_pipeline_ready\",\"format\":\"{:?}\",\"compile_ms\":{:.2}}}",
            format, compile_ms
        );

        Self {
            format,
            compile_ms,
            logged_init: false,
            sampler,
            backdrop_size: (0, 0),
            backdrop_tex: None,
            backdrop_view: None,
            dome_pipeline,
            dome_buf,
            dome_bg,
            blit_pipeline,
            blit_bgl,
            blit_bg: None,
            dock_pipeline,
            dock_bgl,
            dock_buf,
            dock_bg: None,
            glass_pipeline,
            glass_buf,
            glass_bg,
        }
    }
}

impl shader::Primitive for ShowcasePrimitive {
    type Pipeline = LiquidPipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let scale = viewport.scale_factor();
        let bw = (bounds.width * scale).round().max(2.0) as u32;
        let bh = (bounds.height * scale).round().max(2.0) as u32;
        pipeline.ensure_backdrop(device, bw, bh);

        if !pipeline.logged_init {
            pipeline.logged_init = true;
            println!(
                "{{\"event\":\"first_prepare\",\"bounds_px\":[{},{}],\"scale\":{:.2},\"compile_ms\":{:.2}}}",
                bw, bh, scale, pipeline.compile_ms
            );
        }

        let w = bounds.width.max(1.0);
        let h = bounds.height.max(1.0);

        let dome_u = LiquidDomeUniforms {
            size_prog_dir: [w, h, self.progress.clamp(0.0, 1.0), self.direction],
            origin_str_rad: [
                self.origin[0],
                self.origin[1],
                0.88,
                if self.is_radial { 1.0 } else { 0.0 },
            ],
            accent_opaque: [self.accent[0], self.accent[1], self.accent[2], 1.0],
            rect_viewport: [0.0, 0.0, w, h],
        };
        queue.write_buffer(&pipeline.dome_buf, 0, bytemuck::bytes_of(&dome_u));

        // Floating dock centered near bottom of shader canvas.
        let dock_w = (w * 0.62).clamp(300.0, 620.0);
        let dock_h = 58.0;
        let dock_x = (w - dock_w) * 0.5;
        let dock_y = h - dock_h - 22.0;
        let tab_w = dock_w / 5.0;
        let lens_x = tab_w * 0.5 + self.lens_center_ratio.clamp(0.0, 1.0) * (dock_w - tab_w);

        let dock_u = LiquidDockRefractUniforms {
            size_radius_bevel: [dock_w, dock_h, dock_h * 0.5, 18.0],
            opt: [14.0, 0.24, 1.0, 0.0],
            rect_viewport: [dock_x, dock_y, w, h],
            tint: [0.04, 0.045, 0.06, 0.26],
            accent: [self.accent[0], self.accent[1], self.accent[2], 0.9],
            glow: [lens_x, dock_h * 0.5, 72.0, self.press_glow],
            light: [lens_x, dock_h * 0.5, 58.0, self.press_glow * 0.35],
            lens: [lens_x, tab_w * 0.44, dock_h * 0.40, self.lens_lift],
            uv_rect: [dock_x / w, dock_y / h, 1.0 / w, 1.0 / h],
        };
        queue.write_buffer(&pipeline.dock_buf, 0, bytemuck::bytes_of(&dock_u));

        // Floating analytic liquid glass badge near top-right.
        let pill_w = 188.0_f32.min(w * 0.35);
        let pill_h = 42.0;
        let pill_x = w - pill_w - 24.0;
        let pill_y = 20.0;
        let glass_u = LiquidGlassUniforms {
            size_radius: [pill_w, pill_h, pill_h * 0.5, 0.0],
            rect_viewport: [pill_x, pill_y, w, h],
            base_tint: [0.06, 0.07, 0.09, 0.46],
            accent: [self.accent[0], self.accent[1], self.accent[2], 0.72],
            glow: [pill_w * 0.5, pill_h * 0.5, 64.0, self.press_glow * 0.8],
            light: [pill_w * 0.35, pill_h * 0.4, 48.0, self.press_glow * 0.3],
            droplet: [0.0, 0.0, 0.0, 0.0],
            params: [0.0, 1.0, 0.22, 1.0],
        };
        queue.write_buffer(&pipeline.glass_buf, 0, bytemuck::bytes_of(&glass_u));
    }

    fn render(
        &self,
        pipeline: &Self::Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        let Some(backdrop_view) = &pipeline.backdrop_view else {
            return;
        };
        let Some(blit_bg) = &pipeline.blit_bg else {
            return;
        };
        let Some(dock_bg) = &pipeline.dock_bg else {
            return;
        };

        // Pass 1: Dome transition -> offscreen uBackdrop RT
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("peek_dome_to_backdrop"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: backdrop_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&pipeline.dome_pipeline);
            pass.set_bind_group(0, &pipeline.dome_bg, &[]);
            pass.draw(0..6, 0..1);
        }

        // Pass 2: Blit backdrop + refract dock + liquid glass pill directly to target clip rect
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("peek_composite_target"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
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
            });
            pass.set_scissor_rect(
                clip_bounds.x,
                clip_bounds.y,
                clip_bounds.width,
                clip_bounds.height,
            );
            pass.set_viewport(
                clip_bounds.x as f32,
                clip_bounds.y as f32,
                clip_bounds.width.max(1) as f32,
                clip_bounds.height.max(1) as f32,
                0.0,
                1.0,
            );

            // Background scene from uBackdrop
            pass.set_pipeline(&pipeline.blit_pipeline);
            pass.set_bind_group(0, blit_bg, &[]);
            pass.draw(0..6, 0..1);

            // Real Snell refraction floating dock sampling uBackdrop
            pass.set_pipeline(&pipeline.dock_pipeline);
            pass.set_bind_group(0, dock_bg, &[]);
            pass.draw(0..6, 0..1);

            // Analytic SDF liquid glass pill
            pass.set_pipeline(&pipeline.glass_pipeline);
            pass.set_bind_group(0, &pipeline.glass_bg, &[]);
            pass.draw(0..6, 0..1);
        }
    }
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn create_quad_pipeline(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

enum SceneKind {
    Champagne,
    Sapphire,
}

fn create_poster_scene_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: wgpu::TextureFormat,
    kind: SceneKind,
) -> wgpu::TextureView {
    let w: u32 = 640;
    let h: u32 = 360;
    let is_bgra = matches!(
        format,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
    );
    let mut pixels = vec![0u8; (w * h * 4) as usize];

    for y in 0..h {
        let fy = y as f32 / h as f32;
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let (mut r, mut g, mut b) = match kind {
                SceneKind::Champagne => {
                    let glow = (1.0 - ((fx - 0.25).powi(2) + (fy - 0.28).powi(2)).sqrt() * 1.4)
                        .clamp(0.0, 1.0);
                    (
                        0.06 + glow * 0.30 + fy * 0.04,
                        0.05 + glow * 0.20 + fy * 0.03,
                        0.06 + glow * 0.08 + fx * 0.05,
                    )
                }
                SceneKind::Sapphire => {
                    let glow = (1.0 - ((fx - 0.72).powi(2) + (fy - 0.30).powi(2)).sqrt() * 1.35)
                        .clamp(0.0, 1.0);
                    (
                        0.03 + glow * 0.08 + fy * 0.03,
                        0.06 + glow * 0.22 + fx * 0.04,
                        0.12 + glow * 0.38 + (1.0 - fy) * 0.06,
                    )
                }
            };

            // Procedural cinema poster card grid behind the floating dock so refraction bends real edges!
            let cols = 6;
            let cell_w = 1.0 / cols as f32;
            let col = (fx / cell_w).floor() as i32;
            let lx = (fx - col as f32 * cell_w) / cell_w;
            let in_poster = (0.14..0.86).contains(&lx)
                && ((0.18..0.54).contains(&fy) || (0.60..0.94).contains(&fy));

            if in_poster {
                let row = if fy < 0.56 { 0 } else { 1 };
                let seed = (col * 37 + row * 91) as f32;
                let hue_mix = ((seed * 0.13).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                let stripe = ((fx * 28.0 + fy * 12.0 + seed).sin() * 0.5 + 0.5) * 0.12;
                match kind {
                    SceneKind::Champagne => {
                        r = 0.28 + hue_mix * 0.56 + stripe;
                        g = 0.16 + (1.0 - hue_mix) * 0.42 + stripe * 0.8;
                        b = 0.12 + (hue_mix * 0.38) + stripe * 0.4;
                    }
                    SceneKind::Sapphire => {
                        r = 0.12 + hue_mix * 0.26 + stripe * 0.5;
                        g = 0.30 + (1.0 - hue_mix) * 0.46 + stripe;
                        b = 0.52 + hue_mix * 0.40 + stripe * 0.9;
                    }
                }
                // Crisp poster specular border highlight
                if lx < 0.17 || lx > 0.83 || (fy > 0.18 && fy < 0.20) || (fy > 0.60 && fy < 0.62) {
                    r += 0.22;
                    g += 0.22;
                    b += 0.22;
                }
            }

            let c = [
                (r.clamp(0.0, 1.0) * 255.0) as u8,
                (g.clamp(0.0, 1.0) * 255.0) as u8,
                (b.clamp(0.0, 1.0) * 255.0) as u8,
                255u8,
            ];
            let idx = ((y * w + x) * 4) as usize;
            if is_bgra {
                pixels[idx] = c[2];
                pixels[idx + 1] = c[1];
                pixels[idx + 2] = c[0];
                pixels[idx + 3] = c[3];
            } else {
                pixels[idx..idx + 4].copy_from_slice(&c);
            }
        }
    }

    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("peek_poster_scene"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * 4),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Lightweight single-pass analytic SDF liquid glass capsule (`liquid_glass.wgsl`).
/// Uses `Primitive::draw` directly inside Iced's active render pass (zero extra pass overhead).
#[derive(Debug, Clone, Copy)]
pub struct GlassCapsulePrimitive {
    pub radius: f32,
    pub base_tint: [f32; 4],
    pub accent: [f32; 4],
    pub rim_intensity: f32,
    pub dispersion: f32,
    pub is_tinted: f32,
    pub glow: [f32; 4],
    pub light: [f32; 4],
    pub droplet: [f32; 4],
}

impl Default for GlassCapsulePrimitive {
    fn default() -> Self {
        Self {
            radius: 20.0,
            base_tint: [0.06, 0.08, 0.12, 0.42],
            accent: [0.89, 0.74, 0.45, 0.55],
            rim_intensity: 0.85,
            dispersion: 0.14,
            is_tinted: 0.0,
            glow: [0.0, 0.0, 1.0, 0.0],
            light: [0.0, 0.0, 1.0, 0.0],
            droplet: [0.0, 0.0, 0.0, 0.0],
        }
    }
}

pub struct GlassCapsulePipeline {
    pipeline: wgpu::RenderPipeline,
    buf: wgpu::Buffer,
    bg: wgpu::BindGroup,
}

impl shader::Pipeline for GlassCapsulePipeline {
    fn new(
        device: &wgpu::Device,
        _queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("peek_dock_liquid_glass"),
            source: wgpu::ShaderSource::Wgsl(LIQUID_GLASS_WGSL.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("peek_dock_glass_bgl"),
            entries: &[uniform_entry(0)],
        });
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("peek_dock_glass_uniforms"),
            size: std::mem::size_of::<LiquidGlassUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("peek_dock_glass_bg"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buf.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("peek_dock_glass_layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = create_quad_pipeline(
            device,
            "peek_dock_glass_pipeline",
            &layout,
            &shader,
            format,
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        Self { pipeline, buf, bg }
    }
}

impl shader::Primitive for GlassCapsulePrimitive {
    type Pipeline = GlassCapsulePipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
        let w = bounds.width.max(1.0);
        let h = bounds.height.max(1.0);
        let u = LiquidGlassUniforms {
            size_radius: [w, h, self.radius.min(h * 0.5), 0.0],
            rect_viewport: [0.0, 0.0, w, h],
            base_tint: self.base_tint,
            accent: self.accent,
            glow: self.glow,
            light: self.light,
            droplet: self.droplet,
            params: [self.is_tinted, self.rim_intensity, self.dispersion, 1.0],
        };
        queue.write_buffer(&pipeline.buf, 0, bytemuck::bytes_of(&u));
    }

    fn draw(
        &self,
        pipeline: &Self::Pipeline,
        render_pass: &mut wgpu::RenderPass<'_>,
    ) -> bool {
        render_pass.set_pipeline(&pipeline.pipeline);
        render_pass.set_bind_group(0, &pipeline.bg, &[]);
        render_pass.draw(0..6, 0..1);
        true
    }
}

/// Real-pixel Snell-refraction floating glass primitive powered by `liquid_dock_refract.wgsl`.
/// Reads the REAL rendered scene behind the control from `iced_wgpu::peek_backdrop` (zero fake strips).
#[derive(Debug, Clone, Copy)]
pub struct RealDockRefractPrimitive {
    /// Distinct slot per simultaneously rendered glass surface (`0..12`) so each surface
    /// keeps its own GPU uniform buffer during `prepare()` -> `render()`.
    pub slot: u8,
    pub radius: f32,
    pub bevel: f32,
    pub refract: f32,
    pub dispersion: f32,
    pub opacity: f32,
    pub is_light: bool,
    pub tint: [f32; 4],
    pub accent: [f32; 4],
    /// `[center_x_px, half_w_px, half_h_px, lift]`
    pub lens: [f32; 4],
    /// `[cx_px, cy_px, radius_px, strength]`
    pub glow: [f32; 4],
    /// `[cx_px, cy_px, radius_px, strength]`
    pub light: [f32; 4],
}

const MAX_REFRACT_SLOTS: usize = 12;

pub struct RealDockRefractPipeline {
    device: wgpu::Device,
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    bufs: [wgpu::Buffer; MAX_REFRACT_SLOTS],
    cached_bgs: std::sync::Mutex<Option<(u64, Vec<wgpu::BindGroup>)>>,
}

impl shader::Pipeline for RealDockRefractPipeline {
    fn new(
        device: &wgpu::Device,
        _queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("peek_real_dock_refract"),
            source: wgpu::ShaderSource::Wgsl(LIQUID_DOCK_REFRACT_WGSL.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("peek_real_dock_bgl"),
            entries: &[uniform_entry(0), texture_entry(1), sampler_entry(2)],
        });
        let bufs = std::array::from_fn(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("peek_real_dock_uniforms"),
                size: std::mem::size_of::<LiquidDockRefractUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("peek_real_dock_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("peek_real_dock_layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = create_quad_pipeline(
            device,
            "peek_real_dock_pipeline",
            &layout,
            &shader,
            format,
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        Self {
            device: device.clone(),
            pipeline,
            bgl,
            sampler,
            bufs,
            cached_bgs: std::sync::Mutex::new(None),
        }
    }
}

impl shader::Primitive for RealDockRefractPrimitive {
    type Pipeline = RealDockRefractPipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let slot_idx = (self.slot as usize).min(MAX_REFRACT_SLOTS - 1);
        let w = bounds.width.max(1.0);
        let h = bounds.height.max(1.0);
        let vp = viewport.logical_size();
        let vp_w = vp.width.max(1.0);
        let vp_h = vp.height.max(1.0);
        // Exact 1:1 UV mapping to the real scene pixels behind this widget (DPI-invariant).
        let u = LiquidDockRefractUniforms {
            size_radius_bevel: [w, h, self.radius.min(h * 0.5), self.bevel],
            opt: [
                self.refract,
                self.dispersion,
                self.opacity,
                if self.is_light { 1.0 } else { 0.0 },
            ],
            rect_viewport: [0.0, 0.0, w, h],
            tint: self.tint,
            accent: self.accent,
            glow: self.glow,
            light: self.light,
            lens: self.lens,
            uv_rect: [bounds.x / vp_w, bounds.y / vp_h, 1.0 / vp_w, 1.0 / vp_h],
        };
        queue.write_buffer(&pipeline.bufs[slot_idx], 0, bytemuck::bytes_of(&u));
    }

    fn render(
        &self,
        pipeline: &Self::Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        let slot_idx = (self.slot as usize).min(MAX_REFRACT_SLOTS - 1);
        let Some(bg_ready) = iced_wgpu::peek_backdrop::with_active(|active| {
            let mut slot = pipeline.cached_bgs.lock().unwrap();
            let rebuild = match slot.as_ref() {
                Some((g, _)) => *g != active.generation,
                None => true,
            };
            if rebuild {
                let bgs: Vec<wgpu::BindGroup> = pipeline
                    .bufs
                    .iter()
                    .map(|buf| {
                        pipeline.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("peek_real_dock_bg"),
                            layout: &pipeline.bgl,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: buf.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::TextureView(&active.snap_view),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
                                },
                            ],
                        })
                    })
                    .collect();
                *slot = Some((active.generation, bgs));
            }
            slot.is_some()
        }) else {
            return;
        };
        if !bg_ready {
            return;
        }
        let guard = pipeline.cached_bgs.lock().unwrap();
        let Some((_, bgs)) = guard.as_ref() else {
            return;
        };
        let bg = &bgs[slot_idx];

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("peek_real_dock_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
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
        });
        pass.set_scissor_rect(
            clip_bounds.x,
            clip_bounds.y,
            clip_bounds.width,
            clip_bounds.height,
        );
        pass.set_viewport(
            clip_bounds.x as f32,
            clip_bounds.y as f32,
            clip_bounds.width.max(1) as f32,
            clip_bounds.height.max(1) as f32,
            0.0,
            1.0,
        );
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, bg, &[]);
        pass.draw(0..6, 0..1);
    }
}

/// Real dual-texture 2B Liquid Crystal Dome transition powered by `liquid_dome_transition.wgsl`.
/// Blends the REAL frozen old page (`frozen_view`) into the REAL new page (`snap_view`).
/// At rest (`active == false`), snapshots the rendered content layer into `frozen_tex`.
#[derive(Debug, Clone, Copy)]
pub struct RealDomeTransitionPrimitive {
    pub active: bool,
    pub progress: f32,
    pub direction: f32,
    pub is_radial: bool,
    pub origin: [f32; 2],
    pub strength: f32,
    pub accent: [f32; 3],
}

pub struct RealDomeTransitionPipeline {
    device: wgpu::Device,
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    buf: wgpu::Buffer,
    cached_bg: std::sync::Mutex<Option<(u64, wgpu::BindGroup)>>,
}

impl shader::Pipeline for RealDomeTransitionPipeline {
    fn new(
        device: &wgpu::Device,
        _queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("peek_real_dome_transition"),
            source: wgpu::ShaderSource::Wgsl(LIQUID_DOME_TRANSITION_WGSL.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("peek_real_dome_bgl"),
            entries: &[
                uniform_entry(0),
                texture_entry(1),
                texture_entry(2),
                sampler_entry(3),
            ],
        });
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("peek_real_dome_uniforms"),
            size: std::mem::size_of::<LiquidDomeUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("peek_real_dome_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("peek_real_dome_layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = create_quad_pipeline(
            device,
            "peek_real_dome_pipeline",
            &layout,
            &shader,
            format,
            None,
        );
        Self {
            device: device.clone(),
            pipeline,
            bgl,
            sampler,
            buf,
            cached_bg: std::sync::Mutex::new(None),
        }
    }
}

impl shader::Primitive for RealDomeTransitionPrimitive {
    type Pipeline = RealDomeTransitionPipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
        if !self.active {
            return;
        }
        let w = bounds.width.max(1.0);
        let h = bounds.height.max(1.0);
        let u = LiquidDomeUniforms {
            size_prog_dir: [w, h, self.progress.clamp(0.0, 1.0), self.direction],
            origin_str_rad: [
                self.origin[0],
                self.origin[1],
                self.strength,
                if self.is_radial { 1.0 } else { 0.0 },
            ],
            accent_opaque: [self.accent[0], self.accent[1], self.accent[2], 1.0],
            rect_viewport: [0.0, 0.0, w, h],
        };
        queue.write_buffer(&pipeline.buf, 0, bytemuck::bytes_of(&u));
    }

    fn render(
        &self,
        pipeline: &Self::Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        if !self.active {
            // Save the settled real rendered content page (without top bar / dock) as u_tex_a.
            iced_wgpu::peek_backdrop::request_freeze_page_a();
            return;
        }

        let Some(ready) = iced_wgpu::peek_backdrop::with_active(|active| {
            if !active.has_frozen {
                return false;
            }
            let mut slot = pipeline.cached_bg.lock().unwrap();
            let rebuild = match slot.as_ref() {
                Some((g, _)) => *g != active.generation,
                None => true,
            };
            if rebuild {
                let bg = pipeline.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("peek_real_dome_bg"),
                    layout: &pipeline.bgl,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: pipeline.buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&active.frozen_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&active.snap_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
                        },
                    ],
                });
                *slot = Some((active.generation, bg));
            }
            true
        }) else {
            return;
        };
        if !ready {
            return;
        }

        let guard = pipeline.cached_bg.lock().unwrap();
        let Some((_, bg)) = guard.as_ref() else {
            return;
        };

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("peek_real_dome_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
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
        });
        pass.set_scissor_rect(
            clip_bounds.x,
            clip_bounds.y,
            clip_bounds.width,
            clip_bounds.height,
        );
        pass.set_viewport(
            clip_bounds.x as f32,
            clip_bounds.y as f32,
            clip_bounds.width.max(1) as f32,
            clip_bounds.height.max(1) as f32,
            0.0,
            1.0,
        );
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, bg, &[]);
        pass.draw(0..6, 0..1);
    }
}

const AMBIENT_BACKDROP_WGSL: &str = r#"
struct AmbientUniforms {
    base_color: vec4<f32>,
    glow_a: vec4<f32>, // rgb + intensity
    glow_b: vec4<f32>, // rgb + intensity
    params: vec4<f32>, // x=aspect, yzw=unused
};

@group(0) @binding(0) var<uniform> u: AmbientUniforms;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let c = corners[vid];
    var out: VsOut;
    out.pos = vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let aspect = max(u.params.x, 0.5);
    let p_a = vec2<f32>((in.uv.x - 0.16) * aspect, in.uv.y - 0.10);
    let p_b = vec2<f32>((in.uv.x - 0.84) * aspect, in.uv.y - 0.82);
    let da = exp(-dot(p_a, p_a) * 1.65) * u.glow_a.w;
    let db = exp(-dot(p_b, p_b) * 1.85) * u.glow_b.w;
    let base = u.base_color.rgb;
    let sum_d = da + db;
    let glow_add = u.glow_a.rgb * da + u.glow_b.rgb * db;
    let dark_col = base + glow_add;
    let wash_dir = glow_add / max(sum_d, 1e-4);
    let light_col = mix(base, wash_dir, clamp(sum_d * 1.10, 0.0, 0.42));
    let col = mix(dark_col, light_col, clamp(u.params.y, 0.0, 1.0));
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct AmbientUniforms {
    pub base_color: [f32; 4],
    pub glow_a: [f32; 4],
    pub glow_b: [f32; 4],
    pub params: [f32; 4],
}

#[derive(Debug, Clone, Copy)]
pub struct AmbientBackdropPrimitive {
    pub base_color: [f32; 3],
    pub glow_a: [f32; 4],
    pub glow_b: [f32; 4],
    pub is_light: bool,
}

pub struct AmbientBackdropPipeline {
    pipeline: wgpu::RenderPipeline,
    buf: wgpu::Buffer,
    bg: wgpu::BindGroup,
}

impl shader::Pipeline for AmbientBackdropPipeline {
    fn new(
        device: &wgpu::Device,
        _queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("peek_ambient_backdrop"),
            source: wgpu::ShaderSource::Wgsl(AMBIENT_BACKDROP_WGSL.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("peek_ambient_bgl"),
            entries: &[uniform_entry(0)],
        });
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("peek_ambient_uniforms"),
            size: std::mem::size_of::<AmbientUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("peek_ambient_bg"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buf.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("peek_ambient_layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = create_quad_pipeline(
            device,
            "peek_ambient_pipeline",
            &layout,
            &shader,
            format,
            None,
        );
        Self { pipeline, buf, bg }
    }
}

impl shader::Primitive for AmbientBackdropPrimitive {
    type Pipeline = AmbientBackdropPipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
        let aspect = bounds.width.max(1.0) / bounds.height.max(1.0);
        let u = AmbientUniforms {
            base_color: [self.base_color[0], self.base_color[1], self.base_color[2], 1.0],
            glow_a: self.glow_a,
            glow_b: self.glow_b,
            params: [aspect, if self.is_light { 1.0 } else { 0.0 }, 0.0, 0.0],
        };
        queue.write_buffer(&pipeline.buf, 0, bytemuck::bytes_of(&u));
    }

    fn draw(
        &self,
        pipeline: &Self::Pipeline,
        render_pass: &mut wgpu::RenderPass<'_>,
    ) -> bool {
        render_pass.set_pipeline(&pipeline.pipeline);
        render_pass.set_bind_group(0, &pipeline.bg, &[]);
        render_pass.draw(0..6, 0..1);
        true
    }
}

const DETAIL_BACKDROP_WGSL: &str = r#"
struct DetailBackdropUniforms {
    dims: vec4<f32>,   // x=quad_w, y=quad_h, z=tex_w, w=tex_h
    params: vec4<f32>, // x=scroll_y, y=stage_h, z=is_light (0/1), w=has_tex (0/1)
};

@group(0) @binding(0) var<uniform> u: DetailBackdropUniforms;
@group(0) @binding(1) var u_tex: texture_2d<f32>;
@group(0) @binding(2) var u_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let c = corners[vid];
    var out: VsOut;
    out.pos = vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if u.params.w < 0.5 {
        return vec4<f32>(0.0);
    }
    let stage_h = max(u.params.y, 1.0);
    let scroll_y = max(u.params.x, 0.0);
    let px = in.uv * max(u.dims.xy, vec2<f32>(1.0));
    let t = (px.y + scroll_y * 0.35) / stage_h;
    if t >= 1.0 {
        return vec4<f32>(0.0);
    }

    // Smooth C^1 bottom feather -> exact 0.0 at t = 1.0 (zero seam over AmbientBackdrop).
    let v_fade = 1.0 - smoothstep(0.28, 1.0, t);
    // Gentle dissolve as user scrolls past the Hero.
    let scroll_fade = 1.0 - smoothstep(140.0, 560.0, scroll_y);
    // Horizontal readability attenuation: calmer behind left copy, richer on right.
    let h_fade = mix(0.24, 0.94, smoothstep(0.04, 0.86, in.uv.x));
    // Soften slightly behind the floating top bar.
    let top_fade = mix(0.76, 1.0, smoothstep(0.0, 0.14, t));
    let base_alpha = select(0.54, 0.30, u.params.z > 0.5);
    let alpha = clamp(base_alpha * v_fade * scroll_fade * h_fade * top_fade, 0.0, 1.0);
    if alpha <= 0.001 {
        return vec4<f32>(0.0);
    }

    // Aspect-correct Cover UV mapping over (quad_w, stage_h).
    let target_aspect = max(u.dims.x, 1.0) / stage_h;
    let tex_aspect = max(u.dims.z, 1.0) / max(u.dims.w, 1.0);
    var suv = vec2<f32>(in.uv.x, clamp(t, 0.0, 1.0));
    if tex_aspect > target_aspect {
        let scale_x = target_aspect / tex_aspect;
        suv.x = (suv.x - 0.5) * scale_x + 0.5;
    } else {
        let scale_y = tex_aspect / target_aspect;
        suv.y = (suv.y - 0.5) * scale_y + 0.5;
    }
    let tex_col = textureSample(u_tex, u_sampler, clamp(suv, vec2<f32>(0.001), vec2<f32>(0.999)));
    return vec4<f32>(tex_col.rgb * alpha, alpha);
}
"#;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct DetailBackdropUniforms {
    pub dims: [f32; 4],
    pub params: [f32; 4],
}

#[derive(Debug, Clone)]
pub struct DetailBackdropPrimitive {
    pub handle: Option<iced::widget::image::Handle>,
    pub scroll_y: f32,
    pub is_light: bool,
    pub stage_height: f32,
}

pub struct DetailBackdropPipeline {
    tex_format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    buf: wgpu::Buffer,
    cached_id: Option<iced::advanced::image::Id>,
    tex_size: (u32, u32),
    tex: Option<wgpu::Texture>,
    tex_bg: Option<wgpu::BindGroup>,
    has_tex: bool,
}

impl shader::Pipeline for DetailBackdropPipeline {
    fn new(
        device: &wgpu::Device,
        _queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        let tex_format = if format.is_srgb() {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("peek_detail_backdrop"),
            source: wgpu::ShaderSource::Wgsl(DETAIL_BACKDROP_WGSL.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("peek_detail_backdrop_bgl"),
            entries: &[uniform_entry(0), texture_entry(1), sampler_entry(2)],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("peek_detail_backdrop_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("peek_detail_backdrop_uniforms"),
            size: std::mem::size_of::<DetailBackdropUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("peek_detail_backdrop_layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = create_quad_pipeline(
            device,
            "peek_detail_backdrop_pipeline",
            &layout,
            &shader,
            format,
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        Self {
            tex_format,
            pipeline,
            bgl,
            sampler,
            buf,
            cached_id: None,
            tex_size: (0, 0),
            tex: None,
            tex_bg: None,
            has_tex: false,
        }
    }
}

impl shader::Primitive for DetailBackdropPrimitive {
    type Pipeline = DetailBackdropPipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
        let mut active_dims = (1u32, 1u32);
        let mut has_tex = false;
        if let Some(iced::widget::image::Handle::Rgba {
            id,
            width,
            height,
            pixels,
        }) = &self.handle
        {
            let needed = (*width as usize).saturating_mul(*height as usize).saturating_mul(4);
            if *width > 0 && *height > 0 && pixels.len() >= needed {
                has_tex = true;
                active_dims = (*width, *height);
                if pipeline.cached_id != Some(*id) || pipeline.tex_size != (*width, *height) {
                    let tex = device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("peek_detail_backdrop_tex"),
                        size: wgpu::Extent3d {
                            width: *width,
                            height: *height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: pipeline.tex_format,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    });
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &tex,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        &pixels[..needed],
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(*width * 4),
                            rows_per_image: Some(*height),
                        },
                        wgpu::Extent3d {
                            width: *width,
                            height: *height,
                            depth_or_array_layers: 1,
                        },
                    );
                    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("peek_detail_backdrop_bg"),
                        layout: &pipeline.bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: pipeline.buf.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(&view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
                            },
                        ],
                    });
                    pipeline.cached_id = Some(*id);
                    pipeline.tex_size = (*width, *height);
                    pipeline.tex = Some(tex);
                    pipeline.tex_bg = Some(bg);
                }
            }
        }
        pipeline.has_tex = has_tex && pipeline.tex_bg.is_some();
        let u = DetailBackdropUniforms {
            dims: [
                bounds.width.max(1.0),
                bounds.height.max(1.0),
                active_dims.0 as f32,
                active_dims.1 as f32,
            ],
            params: [
                self.scroll_y,
                self.stage_height.max(1.0),
                if self.is_light { 1.0 } else { 0.0 },
                if pipeline.has_tex { 1.0 } else { 0.0 },
            ],
        };
        queue.write_buffer(&pipeline.buf, 0, bytemuck::bytes_of(&u));
    }

    fn draw(
        &self,
        pipeline: &Self::Pipeline,
        render_pass: &mut wgpu::RenderPass<'_>,
    ) -> bool {
        if !pipeline.has_tex {
            return true;
        }
        let Some(bg) = &pipeline.tex_bg else {
            return true;
        };
        render_pass.set_pipeline(&pipeline.pipeline);
        render_pass.set_bind_group(0, bg, &[]);
        render_pass.draw(0..6, 0..1);
        true
    }
}

const LOADING_SPINNER_WGSL: &str = r#"
struct SpinnerUniforms {
    params: vec4<f32>, // x = phase (radians), y = stroke_px, z = size_px, w = arc_len (radians)
    color: vec4<f32>,  // rgb = accent, a = opacity
    track: vec4<f32>,  // rgb = track, a = track opacity
};

@group(0) @binding(0) var<uniform> u: SpinnerUniforms;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local_px: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let c = corners[vid];
    var out: VsOut;
    out.pos = vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.local_px = c * u.params.z;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let size = max(u.params.z, 1.0);
    let half = size * 0.5;
    let stroke = max(u.params.y, 1.0);
    let p = in.local_px - vec2<f32>(half, half);
    let dist = length(p);
    let radius = half - stroke * 0.5 - 1.0;
    let ring_d = abs(dist - radius) - stroke * 0.5;
    let ring_aa = 1.0 - smoothstep(-0.75, 0.75, ring_d);
    if ring_aa <= 0.001 {
        return vec4<f32>(0.0);
    }

    let track_a = ring_aa * u.track.a;

    // Compute angular distance along the sweeping arc behind the head.
    let ang = atan2(p.y, p.x);
    let tau = 6.2831853;
    let rel = fract((u.params.x - ang) / tau) * tau;
    let arc_len = clamp(u.params.w, 0.4, 5.6);

    // Smooth trailing tail + rounded leading cap.
    var arc_mask = 0.0;
    if rel <= arc_len {
        let t = 1.0 - rel / arc_len;
        arc_mask = smoothstep(0.0, 0.25, t) * (0.28 + 0.72 * t);
    }
    // Rounded cap at leading head (rel near 0).
    let head_pos = vec2<f32>(cos(u.params.x), sin(u.params.x)) * radius;
    let head_d = length(p - head_pos) - stroke * 0.5;
    let head_aa = 1.0 - smoothstep(-0.75, 0.75, head_d);
    let arc_final = max(ring_aa * arc_mask, head_aa) * u.color.a;

    let col = mix(u.track.rgb * track_a, u.color.rgb * arc_final, clamp(arc_final / max(track_a + arc_final - track_a * arc_final, 0.001), 0.0, 1.0));
    let out_a = clamp(track_a + arc_final * (1.0 - track_a), 0.0, 1.0);
    return vec4<f32>(col, out_a);
}
"#;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct LoadingSpinnerUniforms {
    pub params: [f32; 4],
    pub color: [f32; 4],
    pub track: [f32; 4],
}

/// Smooth GPU-rendered thin-arc cinema loading spinner (`L1`).
#[derive(Debug, Clone, Copy)]
pub struct LoadingSpinnerPrimitive {
    pub phase: f32,
    pub stroke: f32,
    pub arc_len: f32,
    pub color: [f32; 4],
    pub track: [f32; 4],
}

pub struct LoadingSpinnerPipeline {
    pipeline: wgpu::RenderPipeline,
    buf: wgpu::Buffer,
    bg: wgpu::BindGroup,
}

impl shader::Pipeline for LoadingSpinnerPipeline {
    fn new(
        device: &wgpu::Device,
        _queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("peek_loading_spinner"),
            source: wgpu::ShaderSource::Wgsl(LOADING_SPINNER_WGSL.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("peek_loading_spinner_bgl"),
            entries: &[uniform_entry(0)],
        });
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("peek_loading_spinner_uniforms"),
            size: std::mem::size_of::<LoadingSpinnerUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("peek_loading_spinner_bg"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buf.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("peek_loading_spinner_layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = create_quad_pipeline(
            device,
            "peek_loading_spinner_pipeline",
            &layout,
            &shader,
            format,
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        Self {
            pipeline,
            buf,
            bg,
        }
    }
}

impl shader::Primitive for LoadingSpinnerPrimitive {
    type Pipeline = LoadingSpinnerPipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
        let size = bounds.width.min(bounds.height).max(1.0);
        let u = LoadingSpinnerUniforms {
            params: [self.phase, self.stroke, size, self.arc_len],
            color: self.color,
            track: self.track,
        };
        queue.write_buffer(&pipeline.buf, 0, bytemuck::bytes_of(&u));
    }

    fn draw(
        &self,
        pipeline: &Self::Pipeline,
        render_pass: &mut wgpu::RenderPass<'_>,
    ) -> bool {
        render_pass.set_pipeline(&pipeline.pipeline);
        render_pass.set_bind_group(0, &pipeline.bg, &[]);
        render_pass.draw(0..6, 0..1);
        true
    }
}

const VIDEO_SURFACE_WGSL: &str = r#"
struct VideoUniforms {
    dims: vec4<f32>,   // x=view_w, y=view_h, z=video_w, w=video_h
    bg: vec4<f32>,     // rgb=letterbox color, w=opacity
    flags: vec4<f32>,  // x=has_frame (0/1), y=flip_y (0/1), z=0, w=0
};

@group(0) @binding(0) var<uniform> u: VideoUniforms;
@group(0) @binding(1) var video_tex: texture_2d<f32>;
@group(0) @binding(2) var video_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let c = corners[vid];
    var out: VsOut;
    out.pos = vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if u.flags.x < 0.5 || u.dims.z < 1.0 || u.dims.w < 1.0 {
        return vec4<f32>(u.bg.rgb, 1.0);
    }
    let view_aspect = max(u.dims.x, 1.0) / max(u.dims.y, 1.0);
    let vid_aspect = max(u.dims.z, 1.0) / max(u.dims.w, 1.0);
    var uv = in.uv;
    if view_aspect > vid_aspect {
        let scale = vid_aspect / view_aspect;
        uv.x = (uv.x - 0.5) / scale + 0.5;
    } else {
        let scale = view_aspect / vid_aspect;
        uv.y = (uv.y - 0.5) / scale + 0.5;
    }
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 {
        return vec4<f32>(u.bg.rgb, 1.0);
    }
    if u.flags.y > 0.5 {
        uv.y = 1.0 - uv.y;
    }
    let col = textureSample(video_tex, video_sampler, uv);
    let out_rgb = mix(u.bg.rgb, col.rgb, clamp(u.bg.w, 0.0, 1.0));
    return vec4<f32>(out_rgb, 1.0);
}
"#;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct VideoUniforms {
    pub dims: [f32; 4],
    pub bg: [f32; 4],
    pub flags: [f32; 4],
}

/// Zero-copy (`GpuInteropD3d11`) or explicit software-upload (`SoftwareUpload`)
/// in-app video surface rendered inside `iced_wgpu`'s `scene_tex` so floating
/// `RealDockRefractPrimitive` HUD controls refract live video frames directly.
#[derive(Debug, Clone)]
pub struct VideoSurfacePrimitive {
    pub is_sw_mode: bool,
    pub width: u32,
    pub height: u32,
    pub generation: u64,
    pub frame_seq: u64,
    pub nt_handles: [isize; 2],
    pub front_idx: usize,
    pub sw_rgba: Option<std::sync::Arc<Vec<u8>>>,
    pub letterbox_rgb: [f32; 3],
    pub flip_y: bool,
}

struct CachedGpuTextures {
    generation: u64,
    width: u32,
    height: u32,
    handles: [isize; 2],
    #[allow(dead_code)] // Owns backing GPU textures referenced by `bgs`
    textures: [wgpu::Texture; 2],
    bgs: [wgpu::BindGroup; 2],
}

pub struct VideoSurfacePipeline {
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    buf: wgpu::Buffer,
    fallback_bg: wgpu::BindGroup,
    gpu_cache: Option<CachedGpuTextures>,
    sw_size: (u32, u32),
    sw_seq: u64,
    sw_generation: u64,
    sw_tex: Option<wgpu::Texture>,
    sw_bg: Option<wgpu::BindGroup>,
    last_mode_sw: bool,
    last_front: usize,
    active_bg: bool,
}

impl shader::Pipeline for VideoSurfacePipeline {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("peek_video_surface"),
            source: wgpu::ShaderSource::Wgsl(VIDEO_SURFACE_WGSL.into()),
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("peek_video_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("peek_video_bgl"),
            entries: &[uniform_entry(0), texture_entry(1), sampler_entry(2)],
        });
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("peek_video_uniforms"),
            size: std::mem::size_of::<VideoUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let black_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("peek_video_dummy_black"),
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
            wgpu::TexelCopyTextureInfo {
                texture: &black_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[10u8, 12, 16, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let black_view = black_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let fallback_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("peek_video_fallback_bg"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&black_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("peek_video_layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = create_quad_pipeline(
            device,
            "peek_video_pipeline",
            &layout,
            &shader,
            format,
            None,
        );
        Self {
            pipeline,
            bgl,
            sampler,
            buf,
            fallback_bg,
            gpu_cache: None,
            sw_size: (0, 0),
            sw_seq: 0,
            sw_generation: 0,
            sw_tex: None,
            sw_bg: None,
            last_mode_sw: false,
            last_front: 0,
            active_bg: false,
        }
    }
}

fn import_shared_d3d11_texture(
    device: &wgpu::Device,
    handle_raw: isize,
    width: u32,
    height: u32,
) -> Option<wgpu::Texture> {
    if handle_raw == 0 || width < 1 || height < 1 {
        return None;
    }
    let handle = windows::Win32::Foundation::HANDLE(handle_raw as *mut _);
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let hal_desc = wgpu_hal::TextureDescriptor {
        label: Some("peek_video_shared_d3d11"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUses::RESOURCE,
        memory_flags: wgpu_hal::MemoryFlags::empty(),
        view_formats: vec![],
    };
    let wgpu_desc = wgpu::TextureDescriptor {
        label: Some("peek_video_shared_d3d11"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    };

    // Vulkan path (default backend)
    let vk_tex = unsafe {
        device.as_hal::<wgpu_hal::vulkan::Api>().and_then(|vk_dev| {
            vk_dev.texture_from_d3d11_shared_handle(handle, &hal_desc).ok()
        })
    };
    if let Some(t) = vk_tex {
        return Some(unsafe { device.create_texture_from_hal::<wgpu_hal::vulkan::Api>(t, &wgpu_desc) });
    }

    // DX12 path (automatic fallback backend)
    let dx_tex = unsafe {
        device.as_hal::<wgpu_hal::dx12::Api>().and_then(|dx_dev| {
            let mut res: Option<windows::Win32::Graphics::Direct3D12::ID3D12Resource> = None;
            dx_dev.raw_device().OpenSharedHandle(handle, &mut res).ok()?;
            let res = res?;
            Some(wgpu_hal::dx12::Device::texture_from_raw(
                res,
                wgpu::TextureFormat::Rgba8Unorm,
                wgpu::TextureDimension::D2,
                size,
                1,
                1,
            ))
        })
    };
    dx_tex.map(|t| unsafe { device.create_texture_from_hal::<wgpu_hal::dx12::Api>(t, &wgpu_desc) })
}

impl shader::Primitive for VideoSurfacePrimitive {
    type Pipeline = VideoSurfacePipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
        pipeline.last_mode_sw = self.is_sw_mode;
        pipeline.last_front = self.front_idx.min(1);
        pipeline.active_bg = false;

        let mut has_frame = self.frame_seq > 0 && self.width > 0 && self.height > 0;
        if !has_frame || self.is_sw_mode {
            pipeline.gpu_cache = None;
        }
        if !has_frame || !self.is_sw_mode {
            pipeline.sw_bg = None;
            pipeline.sw_tex = None;
            pipeline.sw_size = (0, 0);
            pipeline.sw_seq = 0;
            pipeline.sw_generation = 0;
        }
        if !self.is_sw_mode && has_frame {
            let rebuild = match &pipeline.gpu_cache {
                Some(c) => {
                    c.generation != self.generation
                        || c.width != self.width
                        || c.height != self.height
                        || c.handles != self.nt_handles
                }
                None => true,
            };
            if rebuild {
                let ta = import_shared_d3d11_texture(device, self.nt_handles[0], self.width, self.height);
                let tb = import_shared_d3d11_texture(device, self.nt_handles[1], self.width, self.height);
                if let (Some(ta), Some(tb)) = (ta, tb) {
                    let va = ta.create_view(&wgpu::TextureViewDescriptor::default());
                    let vb = tb.create_view(&wgpu::TextureViewDescriptor::default());
                    let bg_a = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("peek_video_gpu_bg_a"),
                        layout: &pipeline.bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: pipeline.buf.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(&va),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
                            },
                        ],
                    });
                    let bg_b = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("peek_video_gpu_bg_b"),
                        layout: &pipeline.bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: pipeline.buf.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(&vb),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
                            },
                        ],
                    });
                    pipeline.gpu_cache = Some(CachedGpuTextures {
                        generation: self.generation,
                        width: self.width,
                        height: self.height,
                        handles: self.nt_handles,
                        textures: [ta, tb],
                        bgs: [bg_a, bg_b],
                    });
                } else {
                    pipeline.gpu_cache = None;
                }
            }
            if pipeline.gpu_cache.is_some() {
                pipeline.active_bg = true;
            } else {
                has_frame = false;
            }
        } else if self.is_sw_mode && has_frame {
            if let Some(bytes) = &self.sw_rgba {
                let expected = (self.width as usize) * (self.height as usize) * 4;
                if bytes.len() >= expected {
                    if pipeline.sw_size != (self.width, self.height) || pipeline.sw_tex.is_none() {
                        let tex = device.create_texture(&wgpu::TextureDescriptor {
                            label: Some("peek_video_sw_tex"),
                            size: wgpu::Extent3d {
                                width: self.width,
                                height: self.height,
                                depth_or_array_layers: 1,
                            },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format: wgpu::TextureFormat::Rgba8Unorm,
                            usage: wgpu::TextureUsages::TEXTURE_BINDING
                                | wgpu::TextureUsages::COPY_DST,
                            view_formats: &[],
                        });
                        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("peek_video_sw_bg"),
                            layout: &pipeline.bgl,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: pipeline.buf.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::TextureView(&view),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
                                },
                            ],
                        });
                        pipeline.sw_size = (self.width, self.height);
                        pipeline.sw_tex = Some(tex);
                        pipeline.sw_bg = Some(bg);
                        pipeline.sw_seq = 0;
                    }
                    if pipeline.sw_generation != self.generation || pipeline.sw_seq != self.frame_seq {
                        if let Some(tex) = &pipeline.sw_tex {
                            queue.write_texture(
                                wgpu::TexelCopyTextureInfo {
                                    texture: tex,
                                    mip_level: 0,
                                    origin: wgpu::Origin3d::ZERO,
                                    aspect: wgpu::TextureAspect::All,
                                },
                                &bytes[..expected],
                                wgpu::TexelCopyBufferLayout {
                                    offset: 0,
                                    bytes_per_row: Some(self.width * 4),
                                    rows_per_image: Some(self.height),
                                },
                                wgpu::Extent3d {
                                    width: self.width,
                                    height: self.height,
                                    depth_or_array_layers: 1,
                                },
                            );
                        }
                        pipeline.sw_seq = self.frame_seq;
                        pipeline.sw_generation = self.generation;
                    }
                    pipeline.active_bg = pipeline.sw_bg.is_some();
                } else {
                    has_frame = false;
                }
            } else {
                has_frame = false;
            }
        }

        let u = VideoUniforms {
            dims: [
                bounds.width.max(1.0),
                bounds.height.max(1.0),
                self.width as f32,
                self.height as f32,
            ],
            bg: [
                self.letterbox_rgb[0],
                self.letterbox_rgb[1],
                self.letterbox_rgb[2],
                1.0,
            ],
            flags: [
                if has_frame { 1.0 } else { 0.0 },
                if self.flip_y { 1.0 } else { 0.0 },
                0.0,
                0.0,
            ],
        };
        queue.write_buffer(&pipeline.buf, 0, bytemuck::bytes_of(&u));
    }

    fn draw(
        &self,
        pipeline: &Self::Pipeline,
        render_pass: &mut wgpu::RenderPass<'_>,
    ) -> bool {
        let bg = if pipeline.active_bg {
            if !pipeline.last_mode_sw {
                pipeline
                    .gpu_cache
                    .as_ref()
                    .map(|c| &c.bgs[pipeline.last_front])
                    .unwrap_or(&pipeline.fallback_bg)
            } else {
                pipeline.sw_bg.as_ref().unwrap_or(&pipeline.fallback_bg)
            }
        } else {
            &pipeline.fallback_bg
        };
        render_pass.set_pipeline(&pipeline.pipeline);
        render_pass.set_bind_group(0, bg, &[]);
        render_pass.draw(0..6, 0..1);
        true
    }
}

#[cfg(test)]
mod video_surface_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_structs_are_16_byte_aligned() {
        assert_eq!(std::mem::size_of::<LiquidGlassUniforms>() % 16, 0);
        assert_eq!(std::mem::size_of::<LiquidDockRefractUniforms>() % 16, 0);
        assert_eq!(std::mem::size_of::<LiquidDomeUniforms>() % 16, 0);
        assert_eq!(std::mem::size_of::<LiquidGlassUniforms>(), 128);
        assert_eq!(std::mem::size_of::<LiquidDockRefractUniforms>(), 144);
        assert_eq!(std::mem::size_of::<LiquidDomeUniforms>(), 64);
        assert_eq!(std::mem::size_of::<DetailBackdropUniforms>(), 32);
    }

    #[test]
    fn wgsl_sources_non_empty() {
        assert!(LIQUID_GLASS_WGSL.contains("fn fs_main"));
        assert!(LIQUID_DOCK_REFRACT_WGSL.contains("u_backdrop"));
        assert!(LIQUID_DOME_TRANSITION_WGSL.contains("u_tex_a"));
        assert!(LIQUID_DOME_TRANSITION_WGSL.contains("u_tex_b"));
    }

    #[test]
    fn max_refract_slots_supports_dock_topbar_player_and_floating_rails() {
        assert_eq!(MAX_REFRACT_SLOTS, 12);
        let p = RealDockRefractPrimitive {
            slot: 11,
            radius: 21.0,
            bevel: 10.0,
            refract: 10.5,
            dispersion: 0.12,
            opacity: 1.0,
            is_light: true,
            tint: [0.98, 0.97, 0.95, 0.26],
            accent: [0.42, 0.49, 0.44, 0.4],
            lens: [0.0; 4],
            glow: [0.0, 0.0, 1.0, 0.0],
            light: [0.0, 0.0, 1.0, 0.0],
        };
        assert_eq!(p.slot, 11);
        assert!(p.is_light);
    }

    #[test]
    fn all_wgsl_shaders_parse_and_validate_with_naga() {
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        for (name, src) in [
            ("liquid_glass.wgsl", LIQUID_GLASS_WGSL),
            ("liquid_dock_refract.wgsl", LIQUID_DOCK_REFRACT_WGSL),
            ("liquid_dome_transition.wgsl", LIQUID_DOME_TRANSITION_WGSL),
            ("blit.wgsl", BLIT_WGSL),
            ("search_genie.wgsl", search_genie::WGSL),
            ("content_opacity.wgsl", content_opacity::WGSL),
            ("library_curve.wgsl", library_curve::WGSL),
            ("ambient_backdrop.wgsl", AMBIENT_BACKDROP_WGSL),
            ("detail_backdrop.wgsl", DETAIL_BACKDROP_WGSL),
            ("loading_spinner.wgsl", LOADING_SPINNER_WGSL),
            ("poster.wgsl", posters::SOURCE),
            ("video_surface.wgsl", VIDEO_SURFACE_WGSL),
        ] {
            let module = naga::front::wgsl::parse_str(src)
                .unwrap_or_else(|e| panic!("WGSL parse failed for {name}:\n{}", e.emit_to_string(src)));
            validator
                .validate(&module)
                .unwrap_or_else(|e| panic!("WGSL validation failed for {name}: {e:?}"));
        }
    }
}
