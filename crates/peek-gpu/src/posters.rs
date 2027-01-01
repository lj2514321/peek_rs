//! One small, ordered set of prints for the home recommendations.
use super::{create_quad_pipeline, sampler_entry, texture_entry, uniform_entry};
use iced::Rectangle;
use iced::advanced::image::{Handle, Id};
use iced::widget::shader::{Pipeline, Primitive, Viewport};
use std::collections::HashMap;
use wgpu::util::{DeviceExt, TextureDataOrder};

pub(crate) const SOURCE: &str = include_str!("../../../assets/shaders/poster.wgsl");
const MAX_LAYERS: usize = 3;

#[derive(Clone, Debug)]
pub struct Print {
    pub image: Option<Handle>,
    pub center: [f32; 2],
    pub angle: f32,
    pub projection: f32,
    pub shadow: f32,
    pub highlighted: bool,
}

#[derive(Clone, Debug)]
pub struct PosterStack {
    pub layers: Vec<Print>,
    pub size: [f32; 2],
    pub radius: f32,
    pub base: [f32; 3],
    pub accent: [f32; 3],
}

struct Artwork {
    binding: wgpu::BindGroup,
    aspect: f32,
}

pub struct PosterPipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniforms: wgpu::Buffer,
    format: wgpu::TextureFormat,
    images: HashMap<Option<Id>, Artwork>,
}

impl Pipeline for PosterPipeline {
    fn new(device: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("poster_stack"),
            source: wgpu::ShaderSource::Wgsl(SOURCE.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("poster_bindings"),
            entries: &[uniform_entry(0), texture_entry(1), sampler_entry(2)],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("poster_layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("poster_params"),
            size: std::mem::size_of::<[[[f32; 4]; 5]; MAX_LAYERS]>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let pipeline = create_quad_pipeline(
            device,
            "poster_stack",
            &pipeline_layout,
            &module,
            format,
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        let format = if format.is_srgb() {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        Self {
            pipeline,
            layout,
            sampler,
            uniforms,
            format,
            images: HashMap::new(),
        }
    }
}

impl Primitive for PosterStack {
    type Pipeline = PosterPipeline;

    fn prepare(
        &self,
        pipeline: &mut PosterPipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        _: &Viewport,
    ) {
        // Cards change depth during a turn. Cache textures by image, not depth.
        pipeline.images.retain(|id, _| {
            self.layers
                .iter()
                .any(|p| p.image.as_ref().map(Handle::id) == *id)
        });
        let mut cards = [[[0.0f32; 4]; 5]; MAX_LAYERS];
        for (card, p) in cards.iter_mut().zip(&self.layers) {
            let id = p.image.as_ref().map(Handle::id);
            let art = pipeline.images.entry(id).or_insert_with(|| {
                let (w, h, data): (u32, u32, &[u8]) = match &p.image {
                    Some(Handle::Rgba {
                        width,
                        height,
                        pixels,
                        ..
                    }) => (*width, *height, pixels),
                    _ => (1, 1, &[0; 4]),
                };
                let tex = device.create_texture_with_data(
                    queue,
                    &wgpu::TextureDescriptor {
                        label: Some("poster_art"),
                        size: wgpu::Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: pipeline.format,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    },
                    TextureDataOrder::LayerMajor,
                    data,
                );
                let view = tex.create_view(&Default::default());
                let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("poster_art"),
                    layout: &pipeline.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: pipeline.uniforms.as_entire_binding(),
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
                Artwork {
                    binding,
                    aspect: w as f32 / h as f32,
                }
            });
            let [w, h] = self.size;
            let ratio = (w / h) / art.aspect;
            let (sin, cos) = p.angle.sin_cos();
            let [r, g, b] = self.base;
            let [ar, ag, ab] = self.accent;
            *card = [
                [bounds.width, bounds.height, p.center[0], p.center[1]],
                [w, h, cos, sin],
                [ratio.min(1.0), ratio.recip().min(1.0), p.projection, p.shadow],
                [r, g, b, self.radius],
                if p.highlighted {
                    [ar, ag, ab, 1.4]
                } else {
                    [1.0, 1.0, 1.0, 0.18]
                },
            ];
        }
        queue.write_buffer(&pipeline.uniforms, 0, bytemuck::cast_slice(&cards));
    }

    fn draw(&self, pipeline: &PosterPipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        pass.set_pipeline(&pipeline.pipeline);
        for (i, layer) in self.layers.iter().take(MAX_LAYERS).enumerate() {
            let id = layer.image.as_ref().map(Handle::id);
            if let Some(art) = pipeline.images.get(&id) {
                pass.set_bind_group(0, &art.binding, &[]);
                pass.draw(0..6, i as u32..i as u32 + 1);
            }
        }
        true
    }
}
