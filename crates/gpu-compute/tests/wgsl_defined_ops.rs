//! Division, remainder and shifts give the results WGSL defines on the GPU, where the target
//! language leaves them undefined: an integer divided by zero, `i32::MIN / -1`, and a shift by
//! more than the bit width. Operands come from a buffer so nothing is folded at compile time.
use gpu_compute::{ByteReadback, GpuContext, wgpu};
use std::time::Duration;

const KERNEL: &str = "
@group(0) @binding(0) var<storage, read_write> v: array<u32>;
@compute @workgroup_size(1)
fn main() {
    let zero = v[0];
    let seven = v[1];
    let lowest = i32(v[2]);
    let minus_one = i32(v[3]);
    let wide = v[4];
    v[8] = seven / zero;
    v[9] = seven % zero;
    v[10] = u32(lowest / minus_one);
    v[11] = u32(lowest % minus_one);
    v[12] = seven << wide;
    v[13] = seven >> wide;
    v[14] = u32(i32(seven) / i32(zero));
    var x = seven;
    x /= zero;
    v[15] = x;
    v[16] = u32(f32(seven) % 4.0);
    v[17] = (seven + 5u) / 4u * 2u;
    v[18] = (vec2<u32>(seven, 9u) / vec2<u32>(zero, 2u)).x + (vec2<u32>(seven, 9u) / 2u).y;
}";

#[test]
fn integer_division_and_shifts_follow_wgsl() {
    let context = GpuContext::new();
    assert!(
        context.is_some() || std::env::var_os("COMPUTE_REQUIRE_GPU").is_none(),
        "GPU required"
    );
    let Some(context) = context else { return };
    let mut words = [0u32; 32];
    words[..5].copy_from_slice(&[0, 7, i32::MIN as u32, -1i32 as u32, 33]);
    let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: bytes.len() as u64,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    context.queue.write_buffer(&buffer, 0, &bytes);
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(KERNEL.into()),
        });
    let pipeline = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
    let bindings = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
    let mut encoder = context.device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
    let mut read =
        ByteReadback::copy_buffer(&context.device, &mut encoder, &buffer, 8 * 4, 11 * 4).unwrap();
    read.submitted(context.queue.submit([encoder.finish()]));
    let out: Vec<u32> = read
        .wait(Duration::from_secs(60))
        .unwrap()
        .chunks_exact(4)
        .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
        .collect();
    assert_eq!(
        out,
        [
            7,               // 7 / 0 is the dividend
            0,               // 7 % 0 is zero
            i32::MIN as u32, // MIN / -1 is MIN
            0,               // MIN % -1 is zero
            14,              // a shift by 33 is a shift by 1
            3,
            7,     // the same for signed operands
            7,     // and for a compound assignment
            3,     // a float remainder
            6,     // (7 + 5) / 4 * 2 keeps its grouping
            7 + 4, // per component, with a scalar on either side
        ]
    );
}
