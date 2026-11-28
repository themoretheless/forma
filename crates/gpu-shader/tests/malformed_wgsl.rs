//! Malformed WGSL is refused with an error, never a panic: unbalanced delimiters, stray comment
//! ends and nested comments that never close.
use gpu_shader::front::wgsl::parse_str;

#[test]
fn unbalanced_source_is_an_error_not_a_panic() {
    for source in [
        "}",
        ")",
        "/* */ }",
        "*/ fn main() {}",
        "/* /* */",
        "fn main() { /* } */",
        "fn main() }{",
        "fn f(a: u32 { }",
        "struct S { a: u32,, }",
        "@group(0) @binding(0) var<uniform> u: ;",
        "fn main() { let x = (1 + 2; }",
        "junk fn main() {}",
        "+ fn main() {}",
        "fn main() {} junk;",
        "x struct S { a: u32 }",
    ] {
        let outcome = std::panic::catch_unwind(|| parse_str(source));
        assert!(outcome.is_ok(), "parse_str panicked on {source:?}");
        assert!(outcome.unwrap().is_err(), "parse_str accepted {source:?}");
    }
}

#[test]
fn an_item_with_an_unknown_start_names_it() {
    let error = parse_str("fn main() {}\nfoo struct S { a: u32 }").unwrap_err();
    let text = error.to_string();
    assert!(
        text.contains("expected a declaration, found `foo`"),
        "{text}"
    );
    assert!(text.contains("2:"), "the error points at line 2: {text}");
    // Keywords that start valid items still parse, with or without attributes.
    for source in [
        "enable f16;",
        "const_assert 1 < 2;",
        ";",
        "@group(0) @binding(0) var<uniform> u: vec4<f32>;",
        "alias V = vec4<f32>;",
    ] {
        assert!(
            parse_str(source).is_ok(),
            "{source}: {:?}",
            parse_str(source).err()
        );
    }
}
