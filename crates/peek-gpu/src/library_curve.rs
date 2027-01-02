//! Vertical library curvature, shared by GPU geometry and native hit testing.
//! Each visible row stages its complete native RGBA on the GPU, including pixels
//! beyond a scroll edge. No CPU readback, image re-encoding or animation timer.
use bytemuck::{Pod, Zeroable};
use iced::widget::shader::{Primitive, Viewport};
use iced::{Point, Rectangle, Size, advanced::Renderer as _};
use iced_wgpu::primitive::Renderer as _;
use std::sync::{Arc, Mutex};

pub const WGSL: &str = include_str!("../../../assets/shaders/library_curve.wgsl");
pub const CURVE: f32 = 0.13;
pub const SUCTION: f32 = 0.02;
pub const TRACTION_PX: f32 = 70.0;
pub const CULL_MARGIN: f32 = 180.0;

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub viewport: Rectangle,
}
#[derive(Clone, Copy)]
struct Profile {
    cy: f32,
    cz: f32,
    tilt: f32,
    bend: f32,
    focal: f32,
    edge: f32,
    opacity: f32,
}
#[derive(Clone, Copy, Debug)]
pub struct Projection {
    pub point: Point,
    pub w: f32,
    light: f32,
    opacity: f32,
}
impl Surface {
    fn profile(self, card: Rectangle) -> Profile {
        let v = self.viewport;
        let top = 1.0 - smooth(-card.height * 0.76, TRACTION_PX, card.y - v.y);
        let bottom = 1.0
            - smooth(
                -card.height * 0.76,
                TRACTION_PX,
                v.y + v.height - card.y - card.height,
            );
        let tb = smooth(0.0, 1.0, top.powf(0.78));
        let bb = smooth(0.0, 1.0, bottom.powf(0.78));
        let edge = 1.0 - (1.0 - tb) * (1.0 - bb);
        let direction = tb - bb;
        let strength = SUCTION.powf(0.62);
        let radius = (v.height * 1.02).max(620.0) / (CURVE * 1.45);
        let center_y = card.center_y() - v.center_y();
        let phi = center_y / radius;
        let focal = (v.height * 1.65).max(940.0);
        let cy =
            radius * phi.sin() - direction * strength * (card.height * 0.42 + TRACTION_PX * 0.38);
        let cz = radius * (phi.cos() - 1.0) - edge * strength * 760.0;
        let bend = (card.height / radius + edge * strength * 2.5).min(1.6);
        let view_angle = (cy / (focal - cz)).atan();
        let tilt = (-phi + direction * strength * 1.8).clamp(
            -1.36 + view_angle + bend * 0.5,
            1.36 + view_angle - bend * 0.5,
        );
        let exit = smooth(-110.0, card.height * 0.18, card.y + card.height - v.y)
            * smooth(-110.0, card.height * 0.18, v.y + v.height - card.y);
        let opacity = (1.0 - smooth(0.84, 1.0, top) * SUCTION)
            * (1.0 - smooth(0.84, 1.0, bottom) * SUCTION)
            * (1.0 + (exit - 1.0) * (SUCTION * 5.0).min(1.0));
        Profile {
            cy,
            cz,
            tilt,
            bend,
            focal,
            edge,
            opacity,
        }
    }
    pub fn project(self, card: Rectangle, point: Point) -> Projection {
        let p = self.profile(card);
        let theta = p.tilt - p.bend * ((point.y - card.y) / card.height.max(1.0) - 0.5);
        let y = p.cy + card.height / p.bend * (p.tilt.sin() - theta.sin());
        let z = p.cz + card.height / p.bend * (theta.cos() - p.tilt.cos());
        let w = ((p.focal - z) / p.focal).max(0.1);
        Projection {
            point: Point::new(
                self.viewport.center_x() + (point.x - self.viewport.center_x()) / w,
                self.viewport.center_y() + y / w,
            ),
            w,
            light: 1.0 - (1.0 - theta.cos()) * 0.38 - p.edge * SUCTION.powf(0.62) * 0.08,
            opacity: p.opacity,
        }
    }
    /// Monotone vertical projection; horizontal convergence comes only from W.
    pub fn unproject(self, card: Rectangle, point: Point) -> Option<Point> {
        let top = self.project(card, card.position()).point.y;
        let bottom = self
            .project(card, Point::new(card.x, card.y + card.height))
            .point
            .y;
        if point.y < top || point.y > bottom {
            return None;
        }
        let (mut lo, mut hi) = (card.y, card.y + card.height);
        for _ in 0..22 {
            let y = (lo + hi) * 0.5;
            if self.project(card, Point::new(card.x, y)).point.y < point.y {
                lo = y;
            } else {
                hi = y;
            }
        }
        let y = (lo + hi) * 0.5;
        let w = self.project(card, Point::new(card.x, y)).w;
        let original = Point::new(
            self.viewport.center_x() + (point.x - self.viewport.center_x()) * w,
            y,
        );
        card.contains(original).then_some(original)
    }
    pub fn bounds(self, card: Rectangle, area: Rectangle) -> Rectangle {
        let mut left = f32::INFINITY;
        let mut right = f32::NEG_INFINITY;
        let mut top = f32::INFINITY;
        let mut bottom = f32::NEG_INFINITY;
        for row in 0..=28 {
            for x in [area.x, area.x + area.width] {
                let p = self
                    .project(
                        card,
                        Point::new(x, area.y + area.height * row as f32 / 28.0),
                    )
                    .point;
                left = left.min(p.x);
                right = right.max(p.x);
                top = top.min(p.y);
                bottom = bottom.max(p.y);
            }
        }
        Rectangle {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Layer(Arc<Mutex<Option<Capture>>>);
impl Layer {
    pub fn release(&self) {
        *self.0.lock().unwrap() = None;
    }
}
#[derive(Debug)]
struct Capture {
    size: Size<u32>,
    texture: wgpu::Texture,
    vertices: wgpu::Buffer,
    capacity: usize,
    count: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 4],
    uv: [f32; 2],
    tone: [f32; 2],
}
#[derive(Debug)]
struct Row {
    before: bool,
    layer: Layer,
    surface: Surface,
    viewport: Rectangle,
    cards: Arc<[Rectangle]>,
    margin_x: f32,
    staging: [f32; 3],
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    renderer: &mut iced::Renderer,
    viewport: Rectangle,
    surface: Surface,
    cards: Vec<Rectangle>,
    margin_x: f32,
    staging: [f32; 3],
    layer: &Layer,
    content: impl FnOnce(&mut iced::Renderer),
) {
    let cards: Arc<[Rectangle]> = cards.into();
    let marker = |before| Row {
        before,
        layer: layer.clone(),
        surface,
        viewport,
        cards: cards.clone(),
        margin_x,
        staging,
    };
    let clip = Rectangle {
        x: viewport.x - 1.0,
        y: viewport.y - 1.0,
        width: viewport.width + 2.0,
        height: viewport.height + 2.0,
    };
    renderer.with_layer(clip, |r| r.draw_primitive(viewport, marker(true)));
    renderer.with_layer(viewport, content);
    renderer.with_layer(clip, |r| r.draw_primitive(viewport, marker(false)));
}

struct Pipeline {
    device: wgpu::Device,
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    restore: wgpu::RenderPipeline,
    warp: wgpu::RenderPipeline,
}
impl iced::widget::shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("library curve bindings"),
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
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("library curve linear sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("library curve"),
            source: wgpu::ShaderSource::Wgsl(WGSL.into()),
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("library curve"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2, 2 => Float32x2];
        let vertex_layout = [wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        }];
        let make = |vertex, fragment, blend, buffers| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vertex),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers,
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
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        Self {
            device: device.clone(),
            format,
            restore: make("vs_restore", "fs_restore", None, &[]),
            warp: make(
                "vs_curve",
                "fs_curve",
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                &vertex_layout,
            ),
            layout,
            sampler,
        }
    }
}
impl Pipeline {
    fn bind(&self, view: &wgpu::TextureView) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("library curve texture"),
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
            ],
        })
    }
}
impl Primitive for Row {
    type Pipeline = Pipeline;
    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        if self.before {
            return;
        }
        let size = viewport.physical_size();
        let screen = viewport.logical_size();
        let scale = bounds.width / self.viewport.width.max(1.0);
        let dx = bounds.x - self.viewport.x * scale;
        let dy = bounds.y - self.viewport.y * scale;
        let mut vertices = Vec::with_capacity(self.cards.len() * 28 * 6);
        for &card in self.cards.iter() {
            let area = Rectangle {
                x: card.x - self.margin_x,
                y: card.y - 26.0,
                width: card.width + 2.0 * self.margin_x,
                height: card.height + 52.0,
            };
            for row in 0..28 {
                for [x, y] in [
                    [0.0, 0.0],
                    [1.0, 0.0],
                    [0.0, 1.0],
                    [0.0, 1.0],
                    [1.0, 0.0],
                    [1.0, 1.0],
                ] {
                    let original = Point::new(
                        area.x + x * area.width,
                        area.y + (row as f32 + y) / 28.0 * area.height,
                    );
                    let p = self.surface.project(card, original);
                    let sx = p.point.x * scale + dx;
                    let sy = p.point.y * scale + dy;
                    vertices.push(Vertex {
                        position: [
                            (sx / screen.width * 2.0 - 1.0) * p.w,
                            (1.0 - sy / screen.height * 2.0) * p.w,
                            0.0,
                            p.w,
                        ],
                        uv: [
                            ((original.x * self.staging[0] + self.staging[1]) * scale + dx)
                                / screen.width,
                            ((original.y * self.staging[0] + self.staging[2]) * scale + dy)
                                / screen.height,
                        ],
                        tone: [p.light, p.opacity],
                    });
                }
            }
        }
        let bytes = bytemuck::cast_slice::<Vertex, u8>(&vertices);
        let mut slot = self.layer.0.lock().unwrap();
        if slot
            .as_ref()
            .is_none_or(|c| c.size != size || c.capacity < bytes.len())
        {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("library row underlying scene"),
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
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("library row curved vertices"),
                size: bytes.len().max(32) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            *slot = Some(Capture {
                size,
                texture,
                vertices: buffer,
                capacity: bytes.len(),
                count: 0,
            });
        }
        let c = slot.as_mut().unwrap();
        c.count = vertices.len() as u32;
        queue.write_buffer(&c.vertices, 0, bytes);
    }
    fn render(
        &self,
        pipeline: &Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip: &Rectangle<u32>,
    ) {
        iced_wgpu::peek_backdrop::with_active(|active| {
            let slot = self.layer.0.lock().unwrap();
            let Some(c) = slot.as_ref() else {
                return;
            };
            if c.size.width != active.width || c.size.height != active.height {
                return;
            }
            if self.before {
                encoder.copy_texture_to_texture(
                    active.scene_tex.as_image_copy(),
                    c.texture.as_image_copy(),
                    wgpu::Extent3d {
                        width: active.width,
                        height: active.height,
                        depth_or_array_layers: 1,
                    },
                );
                let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("library row isolate"),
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
                let background = pipeline.bind(&c.texture.create_view(&Default::default()));
                let isolated = pipeline.bind(&active.snap_view);
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("library row composite"),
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
                pass.set_bind_group(0, &background, &[]);
                pass.draw(0..3, 0..1);
                pass.set_scissor_rect(clip.x, clip.y, clip.width, clip.height);
                pass.set_pipeline(&pipeline.warp);
                pass.set_bind_group(0, &isolated, &[]);
                pass.set_vertex_buffer(0, c.vertices.slice(..));
                pass.draw(0..c.count, 0..1);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn surface() -> Surface {
        Surface {
            viewport: Rectangle {
                x: 0.0,
                y: 54.0,
                width: 1280.0,
                height: 746.0,
            },
        }
    }
    #[test]
    fn projection_round_trips_edges_and_densities() {
        let s = surface();
        for height in [190.0, 330.0, 520.0] {
            for y in [-170.0, 0.0, 54.0, 124.0, 270.0, 540.0, 780.0] {
                let card = Rectangle {
                    x: 32.0,
                    y,
                    width: 200.0,
                    height,
                };
                for fy in [0.001, 0.25, 0.5, 0.75, 0.999] {
                    let original = Point::new(117.0, y + fy * height);
                    let p = s.project(card, original);
                    assert!(p.w.is_finite() && p.w > 0.0);
                    let back = s.unproject(card, p.point).unwrap();
                    assert!(
                        (back.x - original.x).abs() < 0.02 && (back.y - original.y).abs() < 0.02,
                        "{original:?} -> {back:?}"
                    );
                }
            }
        }
    }
    #[test]
    fn opposite_edges_mirror_and_converge_through_depth() {
        let s = surface();
        let v = s.viewport;
        let a = Rectangle {
            x: 32.0,
            y: 8.0,
            width: 200.0,
            height: 330.0,
        };
        let b = Rectangle {
            y: 2.0 * v.center_y() - a.y - a.height,
            ..a
        };
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let p = s.project(a, Point::new(a.x, a.y + a.height * t));
            let q = s.project(b, Point::new(b.x, b.y + b.height * (1.0 - t)));
            assert!((p.point.x - q.point.x).abs() < 0.01);
            assert!((p.point.y + q.point.y - 2.0 * v.center_y()).abs() < 0.01);
            assert!(p.w > 1.0);
        }
        let middle = s.project(a, a.center());
        let left = s.project(a, Point::new(a.x, a.center_y()));
        let right = s.project(a, Point::new(a.x + a.width, a.center_y()));
        assert!((middle.point.x - (left.point.x + right.point.x) * 0.5).abs() < 0.001);
        assert!((left.point.y - right.point.y).abs() < 0.001);
        assert!((middle.point.x - v.center_x()).abs() < (a.center_x() - v.center_x()).abs());
        assert!(
            s.unproject(a, Point::new(right.point.x + 20.0, right.point.y))
                .is_none()
        );
        let top = s.project(a, a.position());
        let bottom = s.project(a, Point::new(a.x, a.y + a.height));
        assert!(
            (top.w - bottom.w).abs() > 0.005,
            "gathering must retain depth"
        );
    }
    #[test]
    fn traction_starts_continuously_at_seventy_pixels() {
        let s = surface();
        let card = Rectangle {
            x: 32.0,
            y: s.viewport.y + TRACTION_PX,
            width: 200.0,
            height: 250.0,
        };
        assert_eq!(s.profile(card).edge, 0.0);
        let inside = s.profile(Rectangle {
            y: card.y - 0.1,
            ..card
        });
        assert!(inside.edge < 0.00001);
        assert!(
            s.profile(Rectangle {
                y: card.y - 60.0,
                ..card
            })
            .edge
                > inside.edge
        );
    }
}
