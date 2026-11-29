//! Constructs this writer would translate into MSL that compiles but computes something else.
//!
//! The writer rewrites WGSL text rather than an IR, so a few forms it cannot express are refused
//! here with an error instead of being turned into plausible but wrong Metal code.

use super::*;

/// Offsets of `word` in `text` as a whole identifier.
fn word_positions<'a>(text: &'a str, word: &'a str) -> impl Iterator<Item = usize> + 'a {
    let ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    text.match_indices(word).filter_map(move |(at, _)| {
        let before = at.checked_sub(1).map(|i| text.as_bytes()[i]);
        let after = text.as_bytes().get(at + word.len()).copied();
        (!before.is_some_and(ident) && !after.is_some_and(ident)).then_some(at)
    })
}

/// The next non-blank byte after `at`.
fn next_byte(text: &str, at: usize) -> Option<u8> {
    text.as_bytes()[at..]
        .iter()
        .copied()
        .find(|b| !b.is_ascii_whitespace())
}

/// Whether an untyped constant's text is a literal whose type the writer guesses correctly:
/// a non-negative integer (`uint`) or a decimal number (`float`).
fn literal_with_known_type(text: &str) -> bool {
    let text = text.trim().trim_end_matches(';').trim();
    let digits = text.strip_suffix('u').unwrap_or(text);
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    let number = text.strip_suffix('f').unwrap_or(text);
    number.contains('.')
        && number.parse::<f64>().is_ok()
        && number
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.' || b == b'e' || b == b'-')
        && !number.starts_with('-')
}

fn unsupported(construct: &str, place: &str) -> Error {
    Error::Unsupported {
        construct: construct.to_string(),
        place: place.to_string(),
    }
}

/// Texture sampling calls and the most arguments the writer passes on; any beyond (an offset or
/// an array layer) would be dropped.
const SAMPLING: [(&str, usize); 3] = [
    ("textureSample", 3),
    ("textureSampleLevel", 4),
    ("textureSampleCompare", 4),
];

pub(super) fn reject_unsupported(module: &Module) -> Result<(), Error> {
    let functions = module
        .functions
        .iter()
        .map(|(_, f)| f)
        .chain(module.entry_points.iter().map(|e| &e.function));
    for function in functions {
        let place = function.name.as_deref().unwrap_or("entry point");
        let body = function.body_src.as_str();
        if let Some(name) = function
            .name
            .as_deref()
            .filter(|name| shadows_builtin(name))
        {
            return Err(unsupported(
                &format!("a function named `{name}`, which is also a built-in"),
                place,
            ));
        }
        if word_positions(body, "continuing").next().is_some()
            && word_positions(body, "continue").next().is_some()
        {
            return Err(unsupported(
                "`continue` in a loop with a `continuing` block",
                place,
            ));
        }
        for ctor in ["vec2", "vec3", "vec4"] {
            if word_positions(body, ctor).any(|at| next_byte(body, at + ctor.len()) == Some(b'(')) {
                return Err(unsupported(
                    &format!("`{ctor}(...)` without an element type; write `{ctor}<f32>(...)`"),
                    place,
                ));
            }
        }
        for (call, most) in SAMPLING {
            for at in word_positions(body, call) {
                let open = at + call.len();
                if next_byte(body, open) != Some(b'(') {
                    continue;
                }
                let start = open + body[open..].find('(').unwrap_or(0);
                let Some(close) = find_matching_delim(&body[start..], '(', ')') else {
                    continue;
                };
                let args = split_comma_top_level(&body[start + 1..start + close]);
                if args.iter().filter(|a| !a.trim().is_empty()).count() > most {
                    return Err(unsupported(
                        &format!("`{call}` with an offset or array layer"),
                        place,
                    ));
                }
            }
        }
    }
    for (_, constant) in module.constants.iter() {
        let place = constant.name.as_deref().unwrap_or("constant");
        if constant.ty.is_none()
            && !constant.expr_src.trim_start().starts_with("array<")
            && !literal_with_known_type(&constant.expr_src)
        {
            return Err(unsupported(
                &format!(
                    "an untyped constant `{}`; give it a type",
                    constant.expr_src.trim()
                ),
                place,
            ));
        }
    }
    let source = crate::front::wgsl::strip_comments(&module.raw_source);
    if source.contains("atomic<i32>")
        && word_positions(&source, "atomicCompareExchangeWeak")
            .next()
            .is_some()
    {
        return Err(unsupported(
            "`atomicCompareExchangeWeak` in a module with `atomic<i32>`",
            "module",
        ));
    }
    Ok(())
}
