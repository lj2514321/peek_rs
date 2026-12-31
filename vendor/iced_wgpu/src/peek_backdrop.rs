//! Minimal PEeK offscreen scene & real-pixel backdrop hook for `iced_wgpu`.
//!
//! Renders all `iced_wgpu` layers into a dedicated `scene_tex` configured with
//! `RENDER_ATTACHMENT | TEXTURE_BINDING | COPY_SRC | COPY_DST`, then exposes
//! GPU-only `TextureView` snapshots (`snap_view` and `frozen_view`) to custom
//! `shader::Primitive::render` passes before blitting `scene_tex` to the swapchain.

use std::cell::RefCell;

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

pub struct BackdropTarget {
    pub width: u32,
    pub height: u32,
    pub format: wgpu::TextureFormat,
    pub scene_tex: wgpu::Texture,
    pub scene_view: wgpu::TextureView,
    pub snap_tex: wgpu::Texture,
    pub snap_view: wgpu::TextureView,
    pub frozen_tex: wgpu::Texture,
    pub frozen_view: wgpu::TextureView,
    pub has_frozen: bool,
    blit_pipeline: wgpu::RenderPipeline,
    blit_bg: wgpu::BindGroup,
}

impl BackdropTarget {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let scene_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("peek_iced_scene_rt"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let snap_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("peek_iced_backdrop_snap"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let frozen_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("peek_iced_frozen_page_a"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        let scene_view = scene_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let snap_view = snap_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let frozen_view = frozen_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("peek_iced_blit"),
            source: wgpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("peek_iced_blit_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("peek_iced_blit_bgl"),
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
        let blit_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("peek_iced_blit_bg"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&scene_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("peek_iced_blit_layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("peek_iced_blit_pipeline"),
            layout: Some(&layout),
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
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        Self {
            width: w,
            height: h,
            format,
            scene_tex,
            scene_view,
            snap_tex,
            snap_view,
            frozen_tex,
            frozen_view,
            has_frozen: false,
            blit_pipeline,
            blit_bg,
        }
    }

    pub fn snapshot_scene(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.scene_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &self.snap_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
    }

    pub fn freeze_scene(&mut self, encoder: &mut wgpu::CommandEncoder) {
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.scene_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &self.frozen_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        self.has_frozen = true;
    }

    pub fn blit_to_swapchain(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("peek_iced_blit_to_swapchain"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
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
        });
        pass.set_pipeline(&self.blit_pipeline);
        pass.set_bind_group(0, &self.blit_bg, &[]);
        pass.draw(0..6, 0..1);
    }
}

/// Active per-render-thread handles available ONLY inside `Primitive::render`.
pub struct ActiveBackdrop {
    pub width: u32,
    pub height: u32,
    pub snap_view: wgpu::TextureView,
    pub frozen_view: wgpu::TextureView,
    pub scene_tex: wgpu::Texture,
    pub frozen_tex: wgpu::Texture,
    pub has_frozen: bool,
    pub generation: u64,
}

thread_local! {
    static ACTIVE: RefCell<Option<ActiveBackdrop>> = const { RefCell::new(None) };
    static FREEZE_FLAG: RefCell<bool> = const { RefCell::new(false) };
    static GENERATION: RefCell<u64> = const { RefCell::new(1) };
}

pub fn set_active(backdrop: ActiveBackdrop) {
    ACTIVE.with(|slot| *slot.borrow_mut() = Some(backdrop));
}

pub fn clear_active() {
    ACTIVE.with(|slot| *slot.borrow_mut() = None);
}

pub fn next_generation() -> u64 {
    GENERATION.with(|g| {
        let mut v = g.borrow_mut();
        *v += 1;
        *v
    })
}

/// Requests `iced_wgpu` to copy the rendered content into `frozen_tex` after the current
/// dome pass finishes (or during resting frames).
pub fn request_freeze_page_a() {
    FREEZE_FLAG.with(|f| *f.borrow_mut() = true);
}

pub fn take_freeze_request() -> bool {
    FREEZE_FLAG.with(|f| {
        let mut v = f.borrow_mut();
        let out = *v;
        *v = false;
        out
    })
}

/// Accesses the real current-frame backdrop snapshot (`snap_view`) and the frozen previous
/// page (`frozen_view`) during `shader::Primitive::render`.
pub fn with_active<R>(f: impl FnOnce(&ActiveBackdrop) -> R) -> Option<R> {
    ACTIVE.with(|slot| slot.borrow().as_ref().map(f))
}
