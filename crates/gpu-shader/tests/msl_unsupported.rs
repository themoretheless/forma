//! Constructs the MSL writer would translate into Metal code that compiles but computes something
//! else are refused with an error instead.
use gpu_shader::back::msl;
use gpu_shader::front::wgsl;
use gpu_shader::valid::{Capabilities, ValidationFlags, Validator};

fn translate(source: &str) -> Result<String, String> {
    let module = wgsl::parse_str(source).map_err(|e| format!("parse: {e}"))?;
    let info = Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .map_err(|e| format!("validate: {e:?}"))?;
    msl::write_string(
        &module,
        &info,
        &msl::Options::default(),
        &Default::default(),
    )
    .map(|(source, _)| source)
    .map_err(|e| e.to_string())
}

const BUFFER: &str = "@group(0) @binding(0) var<storage, read_write> o: array<f32>;\n";

fn kernel(body: &str) -> String {
    format!("{BUFFER}@compute @workgroup_size(1) fn main() {{ {body} }}")
}

#[test]
fn silently_wrong_translations_are_refused() {
    let cases = [
        (
            kernel(
                "var i = 0u; loop { if i >= 4u { break; } if i == 1u { continue; } \
                 o[i] = 1.0; continuing { i = i + 1u; } }",
            ),
            "continuing",
        ),
        (kernel("let v = vec2(1.0, 2.0); o[0] = v.x;"), "vec2"),
        (
            format!("const N = -1;\n{}", kernel("o[0] = f32(N);")),
            "untyped constant",
        ),
        (
            format!(
                "fn round(x: f32) -> f32 {{ return x + 100.0; }}\n{}",
                kernel("o[0] = round(o[1]);")
            ),
            "built-in",
        ),
    ];
    for (source, expected) in cases {
        let error = translate(&source).expect_err(&source);
        assert!(error.contains(expected), "{source}\n=> {error}");
        assert!(error.contains("not supported by the MSL writer"), "{error}");
    }
}

#[test]
fn the_supported_forms_still_translate() {
    for source in [
        kernel("var i = 0u; loop { if i >= 4u { break; } o[i] = 1.0; continuing { i = i + 1u; } }"),
        kernel("let v = vec2<f32>(1.0, 2.0); o[0] = v.x;"),
        format!(
            "const N = 4u;\nconst H = 0.5;\nconst M: i32 = -1;\n{}",
            kernel("o[0] = f32(N) * H + f32(M);")
        ),
        format!(
            "fn twice(x: f32) -> f32 {{ return x * 2.0; }}\n{}",
            kernel("o[0] = round(twice(o[1]));")
        ),
        kernel("for (var i = 0u; i < 4u; i++) { if i == 1u { continue; } o[i] = 1.0; }"),
    ] {
        assert!(
            translate(&source).is_ok(),
            "{source}\n=> {:?}",
            translate(&source).err()
        );
    }
}

#[test]
fn workgroup_memory_starts_at_zero() {
    let source = "var<workgroup> acc: array<f32, 4>;\nvar<workgroup> hits: atomic<u32>;\n\
        @group(0) @binding(0) var<storage, read_write> o: array<f32>;\n\
        @compute @workgroup_size(4) fn main(@builtin(local_invocation_index) li: u32) {\n\
        acc[li] += 1.0; atomicAdd(&hits, 1u); workgroupBarrier(); o[li] = acc[li]; }";
    let msl = translate(source).unwrap();
    // The shader's own index clears the bytes; no second index parameter is added.
    assert!(msl.contains("_wgpu_i = li;"), "{msl}");
    assert!(!msl.contains("_wgpu_wg_index"), "{msl}");
    for name in ["acc", "hits"] {
        assert!(msl.contains(&format!("_wgpu_i < sizeof({name})")), "{msl}");
    }
    let zeroing = msl.find("sizeof(acc)").unwrap();
    let barrier = msl[zeroing..].find("threadgroup_barrier").unwrap() + zeroing;
    let body = msl.find("acc[li] +=").unwrap();
    assert!(
        barrier < body,
        "the group waits for the clearing before the body runs"
    );

    // A kernel without workgroup memory is unchanged.
    let plain = translate(
        "@group(0) @binding(0) var<storage, read_write> o: array<f32>;\n\
         @compute @workgroup_size(1) fn main() { o[0] = 1.0; }",
    )
    .unwrap();
    assert!(!plain.contains("threads_per_threadgroup"));
}
