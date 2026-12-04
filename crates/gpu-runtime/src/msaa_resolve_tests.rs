//! Multisampled colour attachments resolve into single-sampled targets on Metal,
//! and incompatible `resolve_target` attachments report validation errors cleanly.
use super::*;

const SHADER: &str = "
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index >> 1u) * 4 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}
@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.25, 0.5, 0.75, 1.0);
}
";

fn block_on_ready<T>(fut: impl Future<Output = T>) -> T {
    let mut pinned = std::pin::pin!(fut);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match pinned.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(val) => val,
        std::task::Poll::Pending => panic!("expected immediate future completion"),
    }
}

fn metal_device() -> Option<(Device, Queue)> {
    let adapter = Adapter::from_metal(MetalDevice::create_system_default()?);
    Some(
        block_on_ready(adapter.request_device(&DeviceDescriptor::default()))
            .expect("device creation must succeed"),
    )
}

fn color_texture(
    device: &Device,
    sample_count: u32,
    format: TextureFormat,
    usage: TextureUsages,
) -> Texture {
    device.create_texture(&TextureDescriptor {
        label: None,
        size: Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

fn msaa_pipeline(device: &Device, sample_count: u32) -> RenderPipeline {
    let module = device.create_shader_module(ShaderModuleDescriptor {
        label: None,
        source: ShaderSource::Wgsl(SHADER.into()),
    });
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: None,
        layout: None,
        vertex: VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        fragment: Some(FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            targets: &[Some(ColorTargetState {
                format: TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn read_pixel(device: &Device, queue: &Queue, target: &Texture) -> Vec<u8> {
    let readback = device.create_buffer(&BufferDescriptor {
        label: None,
        size: 4,
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture: target,
            mip_level: 0,
            origin: Origin3d::ZERO,
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &readback,
            layout: TexelCopyBufferLayout::default(),
        },
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));
    device.poll(PollType::wait_indefinitely()).unwrap();
    let bytes = readback.uma_slice().to_vec();
    bytes
}

#[test]
fn multisample_resolve_discard_and_store_write_resolved_pixels() {
    let Some((device, queue)) = metal_device() else {
        return;
    };
    let pipeline = msaa_pipeline(&device, 4);
    let msaa = color_texture(
        &device,
        4,
        TextureFormat::Rgba8Unorm,
        TextureUsages::RENDER_ATTACHMENT,
    );
    let msaa_view = msaa.create_view(&TextureViewDescriptor::default());

    for store in [StoreOp::Discard, StoreOp::Store] {
        let resolved = color_texture(
            &device,
            1,
            TextureFormat::Rgba8Unorm,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        );
        let resolved_view = resolved.create_view(&TextureViewDescriptor::default());
        let scope = device.push_error_scope(ErrorFilter::Validation);
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &msaa_view,
                    depth_slice: None,
                    resolve_target: Some(&resolved_view),
                    ops: Operations {
                        load: LoadOp::Clear(Color::BLACK),
                        store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.draw(0..3, 0..1);
        }
        assert!(block_on_ready(scope.pop()).is_none());
        queue.submit(Some(encoder.finish()));
        assert_eq!(read_pixel(&device, &queue, &resolved), [64, 128, 191, 255]);
    }

    // Because the second pass used StoreOp::Store, a LoadOp::Load pass with no draw
    // still resolves the retained multisample contents into a fresh target.
    let second_resolved = color_texture(
        &device,
        1,
        TextureFormat::Rgba8Unorm,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
    );
    let second_view = second_resolved.create_view(&TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
    {
        let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &msaa_view,
                depth_slice: None,
                resolve_target: Some(&second_view),
                ops: Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    }
    queue.submit(Some(encoder.finish()));
    assert_eq!(
        read_pixel(&device, &queue, &second_resolved),
        [64, 128, 191, 255]
    );
}

#[test]
fn invalid_resolve_targets_report_validation_errors_without_aborting() {
    let Some((device, queue)) = metal_device() else {
        return;
    };
    let single = color_texture(
        &device,
        1,
        TextureFormat::Rgba8Unorm,
        TextureUsages::RENDER_ATTACHMENT,
    );
    let single_view = single.create_view(&TextureViewDescriptor::default());
    let msaa = color_texture(
        &device,
        4,
        TextureFormat::Rgba8Unorm,
        TextureUsages::RENDER_ATTACHMENT,
    );
    let msaa_view = msaa.create_view(&TextureViewDescriptor::default());
    let wrong_fmt = color_texture(
        &device,
        1,
        TextureFormat::Bgra8Unorm,
        TextureUsages::RENDER_ATTACHMENT,
    );
    let wrong_fmt_view = wrong_fmt.create_view(&TextureViewDescriptor::default());

    for (att, resolve) in [
        (&single_view, &single_view),
        (&msaa_view, &msaa_view),
        (&msaa_view, &wrong_fmt_view),
    ] {
        let scope = device.push_error_scope(ErrorFilter::Validation);
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
        {
            let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: att,
                    depth_slice: None,
                    resolve_target: Some(resolve),
                    ops: Operations {
                        load: LoadOp::Clear(Color::BLACK),
                        store: StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        let err = block_on_ready(scope.pop());
        assert!(matches!(err, Some(Error::Validation { .. })), "{err:?}");
        queue.submit(Some(encoder.finish()));
    }
}
