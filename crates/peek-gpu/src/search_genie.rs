//! Isolate native popover pixels on the GPU, warp them, then composite them back.
//! Before/after markers use the existing backdrop hook without CPU readback.
use std::sync::Mutex;

use bytemuck::{Pod, Zeroable};
use iced::Rectangle;
use iced::advanced::Renderer as _;
use iced::widget::shader::{Primitive, Viewport};
use iced_wgpu::primitive::Renderer as _;

pub const WGSL: &str = include_str!("../../../assets/shaders/search_genie.wgsl");
const VERTICES: u32 = 24 * 64 * 6;

/// Resting controls use their native draw path without extra passes or timers.
pub fn draw(
    renderer: &mut iced::Renderer,
    viewport: Rectangle,
    panel: Rectangle,
    source: Rectangle,
    progress: f32,
    content: impl FnOnce(&mut iced::Renderer),
) {
    if progress <= 0.0 {
        return;
    }
    if progress == 1.0 {
        content(renderer);
        return;
    }
    let marker = |capture| GeniePrimitive {
        capture,
        panel,
        source,
        progress,
    };
    // Different clip bounds prevent iced from merging markers with the child
    // and reordering its quads, glyphs or images around a marker.
    let marker_clip = Rectangle {
        x: viewport.x - 1.0,
        y: viewport.y - 1.0,
        width: viewport.width + 2.0,
        height: viewport.height + 2.0,
    };
    renderer.with_layer(marker_clip, |renderer| {
        renderer.draw_primitive(viewport, marker(true))
    });
    renderer.with_layer(viewport, content);
    renderer.with_layer(marker_clip, |renderer| {
        renderer.draw_primitive(viewport, marker(false))
    });
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    panel: [f32; 4],
    source: [f32; 4],
    viewport_progress_margin: [f32; 4],
}

#[derive(Debug)]
struct GeniePrimitive {
    capture: bool,
    panel: Rectangle,
    source: Rectangle,
    progress: f32,
}

struct Capture {
    size: iced::Size<u32>,
    texture: wgpu::Texture,
    bind: wgpu::BindGroup,
}

struct GeniePipeline {
    device: wgpu::Device,
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniform: wgpu::Buffer,
    restore: wgpu::RenderPipeline,
    warp: wgpu::RenderPipeline,
    capture: Mutex<Option<Capture>>,
}

impl iced::widget::shader::Pipeline for GeniePipeline {
    fn new(device: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("search genie bindings"),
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
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("search genie uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("search genie sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("search genie"),
            source: wgpu::ShaderSource::Wgsl(WGSL.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("search genie pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = |vertex, fragment, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vertex),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };
        Self {
            device: device.clone(),
            format,
            restore: pipeline("vs_restore", "fs_restore", None),
            warp: pipeline(
                "vs_genie",
                "fs_genie",
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            layout,
            sampler,
            uniform,
            capture: Mutex::new(None),
        }
    }
}

impl GeniePipeline {
    fn bind(&self, view: &wgpu::TextureView) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("search genie texture"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.uniform.as_entire_binding(),
                },
            ],
        })
    }
}

impl Primitive for GeniePrimitive {
    type Pipeline = GeniePipeline;

    fn prepare(
        &self,
        pipeline: &mut GeniePipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &Rectangle,
        viewport: &Viewport,
    ) {
        let size = viewport.physical_size();
        let mut capture = pipeline.capture.lock().unwrap();
        if capture.as_ref().is_none_or(|capture| capture.size != size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("search genie underlying scene"),
                size: wgpu::Extent3d {
                    width: size.width.max(1),
                    height: size.height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: pipeline.format,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let bind = pipeline.bind(&texture.create_view(&Default::default()));
            *capture = Some(Capture {
                size,
                texture,
                bind,
            });
        }
        if !self.capture {
            let rect = |r: Rectangle| [r.x, r.y, r.width, r.height];
            let size = viewport.logical_size();
            queue.write_buffer(
                &pipeline.uniform,
                0,
                bytemuck::bytes_of(&Uniforms {
                    panel: rect(self.panel),
                    source: rect(self.source),
                    viewport_progress_margin: [size.width, size.height, self.progress, 36.0],
                }),
            );
        }
    }

    fn render(
        &self,
        pipeline: &GeniePipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip: &Rectangle<u32>,
    ) {
        iced_wgpu::peek_backdrop::with_active(|active| {
            let capture = pipeline.capture.lock().unwrap();
            let Some(capture) = capture.as_ref() else {
                return;
            };
            if capture.size.width != active.width || capture.size.height != active.height {
                return;
            }
            if self.capture {
                encoder.copy_texture_to_texture(
                    active.scene_tex.as_image_copy(),
                    capture.texture.as_image_copy(),
                    wgpu::Extent3d {
                        width: active.width,
                        height: active.height,
                        depth_or_array_layers: 1,
                    },
                );
                // Native quads and glyphs now draw into real transparent RGBA.
                let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("search genie isolate"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
            } else {
                // The renderer's preceding snapshot now contains only the child.
                let isolated = pipeline.bind(&active.snap_view);
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("search genie composite"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&pipeline.restore);
                pass.set_bind_group(0, &capture.bind, &[]);
                pass.draw(0..3, 0..1);
                pass.set_scissor_rect(clip.x, clip.y, clip.width, clip.height);
                pass.set_pipeline(&pipeline.warp);
                pass.set_bind_group(0, &isolated, &[]);
                pass.draw(0..VERTICES, 0..1);
            }
        });
    }
}
