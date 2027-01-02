//! Fade real native content against its underlying scene. Only the affected
//! rectangle is copied, entirely on the GPU. No passes or retained textures at rest.
use bytemuck::{Pod, Zeroable};
use iced::widget::shader::{Primitive, Viewport};
use iced::{advanced::Renderer as _, Rectangle};
use iced_wgpu::primitive::Renderer as _;
use std::sync::{Arc, Mutex};

pub const WGSL: &str = include_str!("../../../assets/shaders/content_opacity.wgsl");
#[derive(Clone, Debug, Default)]
pub struct Layer(Arc<Mutex<Option<Capture>>>);
#[derive(Debug)]
struct Capture {
    rect: Rectangle<u32>,
    texture: wgpu::Texture,
    uniform: wgpu::Buffer,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    rect: [f32; 4],
    viewport_alpha: [f32; 4],
}

pub fn draw(
    renderer: &mut iced::Renderer,
    viewport: Rectangle,
    area: Rectangle,
    alpha: f32,
    layer: &Layer,
    content: impl FnOnce(&mut iced::Renderer),
) {
    if alpha <= 0.0 {
        return;
    }
    if alpha >= 1.0 {
        content(renderer);
        return;
    }
    let Some(area) = area.intersection(&viewport) else {
        return;
    };
    let marker_clip = Rectangle {
        x: viewport.x - 1.0,
        y: viewport.y - 1.0,
        width: viewport.width + 2.0,
        height: viewport.height + 2.0,
    };
    let marker = |before| Fade {
        before,
        alpha,
        layer: layer.clone(),
    };
    renderer.with_layer(marker_clip, |r| r.draw_primitive(area, marker(true)));
    renderer.with_layer(viewport, content);
    renderer.with_layer(marker_clip, |r| r.draw_primitive(area, marker(false)));
}

#[derive(Debug)]
struct Fade {
    before: bool,
    alpha: f32,
    layer: Layer,
}
struct Pipeline {
    device: wgpu::Device,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    format: wgpu::TextureFormat,
}
impl iced::widget::shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("content opacity bindings"),
            entries: &[
                texture(0),
                texture(1),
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
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("content opacity"),
            source: wgpu::ShaderSource::Wgsl(WGSL.into()),
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("content opacity"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("content opacity"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        Self {
            device: device.clone(),
            layout,
            pipeline,
            format,
        }
    }
}
impl Primitive for Fade {
    type Pipeline = Pipeline;
    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let sf = viewport.scale_factor() as f32;
        let physical = viewport.physical_size();
        let x = (bounds.x * sf).floor().max(0.0).min(physical.width as f32) as u32;
        let y = (bounds.y * sf).floor().max(0.0).min(physical.height as f32) as u32;
        let right = ((bounds.x + bounds.width) * sf)
            .ceil()
            .clamp(x as f32, physical.width as f32) as u32;
        let bottom = ((bounds.y + bounds.height) * sf)
            .ceil()
            .clamp(y as f32, physical.height as f32) as u32;
        let rect = Rectangle {
            x,
            y,
            width: (right - x).max(1),
            height: (bottom - y).max(1),
        };
        let mut state = self.layer.0.lock().unwrap();
        if state
            .as_ref()
            .is_none_or(|s| (s.rect.width, s.rect.height) != (rect.width, rect.height))
        {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("card underlying pixels"),
                size: wgpu::Extent3d {
                    width: rect.width,
                    height: rect.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: pipeline.format,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let uniform = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("card opacity uniforms"),
                size: std::mem::size_of::<Uniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            *state = Some(Capture {
                rect,
                texture,
                uniform,
            });
        }
        let state = state.as_mut().unwrap();
        state.rect = rect;
        queue.write_buffer(
            &state.uniform,
            0,
            bytemuck::bytes_of(&Uniforms {
                rect: [x as f32, y as f32, rect.width as f32, rect.height as f32],
                viewport_alpha: [
                    physical.width as f32,
                    physical.height as f32,
                    self.alpha,
                    0.0,
                ],
            }),
        );
    }
    fn render(
        &self,
        pipeline: &Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip: &Rectangle<u32>,
    ) {
        iced_wgpu::peek_backdrop::with_active(|active| {
            let state = self.layer.0.lock().unwrap();
            let Some(s) = state.as_ref() else {
                return;
            };
            let r = s.rect;
            if r.x + r.width > active.width || r.y + r.height > active.height {
                return;
            }
            if self.before {
                let mut source = active.scene_tex.as_image_copy();
                source.origin = wgpu::Origin3d {
                    x: r.x,
                    y: r.y,
                    z: 0,
                };
                encoder.copy_texture_to_texture(
                    source,
                    s.texture.as_image_copy(),
                    wgpu::Extent3d {
                        width: r.width,
                        height: r.height,
                        depth_or_array_layers: 1,
                    },
                );
            } else {
                let view = s.texture.create_view(&Default::default());
                let bind = pipeline
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("content opacity"),
                        layout: &pipeline.layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(&view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(&active.snap_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: s.uniform.as_entire_binding(),
                            },
                        ],
                    });
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("content opacity composite"),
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
                pass.set_pipeline(&pipeline.pipeline);
                let x = clip.x.max(r.x);
                let y = clip.y.max(r.y);
                let right = (clip.x + clip.width).min(r.x + r.width);
                let bottom = (clip.y + clip.height).min(r.y + r.height);
                if right <= x || bottom <= y {
                    return;
                }
                pass.set_scissor_rect(x, y, right - x, bottom - y);
                pass.set_bind_group(0, &bind, &[]);
                pass.draw(0..3, 0..1);
            }
        });
    }
}
