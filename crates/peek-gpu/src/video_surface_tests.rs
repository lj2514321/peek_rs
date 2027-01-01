use super::*;
use shader::{Pipeline, Primitive};
use std::sync::Arc;

fn block_on<T>(future: impl std::future::Future<Output = T>) -> T {
    struct ThreadWake(std::thread::Thread);
    impl std::task::Wake for ThreadWake {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = std::task::Waker::from(Arc::new(ThreadWake(std::thread::current())));
    let mut cx = std::task::Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
        std::thread::park_timeout(std::time::Duration::from_millis(10));
    }
}

fn draw_pixel(
    primitive: &VideoSurfacePrimitive,
    pipeline: &mut VideoSurfacePipeline,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> [u8; 4] {
    let size = wgpu::Extent3d {
        width: 2,
        height: 2,
        depth_or_array_layers: 1,
    };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("video_lifecycle_test"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 512,
        mapped_at_creation: false,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
    });
    let bounds = Rectangle::new(iced::Point::ORIGIN, Size::new(2.0, 2.0));
    primitive.prepare(
        pipeline,
        device,
        queue,
        &bounds,
        &Viewport::with_physical_size(Size::new(2, 2), 1.0),
    );
    let view = target.create_view(&Default::default());
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        primitive.draw(pipeline, &mut pass);
    }
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(2),
            },
        },
        size,
    );
    queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(10)),
        })
        .unwrap();
    rx.recv().unwrap().unwrap();
    let bytes = slice.get_mapped_range();
    let pixel = bytes[..4].try_into().unwrap();
    drop(bytes);
    readback.unmap();
    pixel
}

#[test]
#[ignore = "requires Vulkan and DX12 GPU adapters; run explicitly for player rendering changes"]
fn video_surface_replaces_repeated_frame_numbers_and_clears_cached_pixels() {
    for backend in [wgpu::Backends::VULKAN, wgpu::Backends::DX12] {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: backend,
            ..Default::default()
        });
        let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
        let (device, queue) = block_on(adapter.request_device(&Default::default())).unwrap();
        let mut pipeline =
            VideoSurfacePipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let mut primitive = VideoSurfacePrimitive {
            is_sw_mode: true,
            width: 2,
            height: 2,
            generation: 10,
            frame_seq: 1,
            nt_handles: [0, 0],
            front_idx: 0,
            sw_rgba: Some(Arc::new([255, 0, 0, 255].repeat(4))),
            letterbox_rgb: [0.0; 3],
            flip_y: false,
        };
        assert_eq!(
            draw_pixel(&primitive, &mut pipeline, &device, &queue),
            [255, 0, 0, 255]
        );
        // A new session can have exactly the same dimensions and first-frame number.
        primitive.generation = 11;
        primitive.sw_rgba = Some(Arc::new([0, 255, 0, 255].repeat(4)));
        assert_eq!(
            draw_pixel(&primitive, &mut pipeline, &device, &queue),
            [0, 255, 0, 255]
        );
        primitive.frame_seq = 0;
        primitive.sw_rgba = None;
        assert_eq!(
            draw_pixel(&primitive, &mut pipeline, &device, &queue),
            [0, 0, 0, 255]
        );
        assert!(
            pipeline.sw_tex.is_none() && pipeline.sw_bg.is_none() && pipeline.gpu_cache.is_none()
        );
        primitive.generation = 12;
        primitive.frame_seq = 1;
        primitive.sw_rgba = Some(Arc::new([0, 0, 255, 255].repeat(4)));
        assert_eq!(
            draw_pixel(&primitive, &mut pipeline, &device, &queue),
            [0, 0, 255, 255]
        );
        println!(
            "video lifecycle {backend:?}: red -> green (repeated seq) -> black -> blue, pixels exact"
        );
    }
}
