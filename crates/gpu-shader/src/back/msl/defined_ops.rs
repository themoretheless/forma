//! Division, remainder and shifts with the results WGSL defines.
//!
//! In Metal these are C++ operators: an integer divided by zero, `i32::MIN / -1` and a shift by
//! the bit width or more are undefined, and `%` does not take floats. WGSL defines all of them.
//! The writer works on text and does not know operand types, so it replaces each operator in a
//! translated function body with a call to an overloaded helper and lets the Metal compiler pick
//! the overload: `a / b` becomes `_wgpu_div(a, b)`, `%` `_wgpu_mod`, `<<` `_wgpu_shl` and `>>`
//! `_wgpu_shr`. Constant declarations outside functions are left as they are: WGSL refuses a
//! constant expression that divides by zero, and Metal needs their initialisers constant.

/// The helpers, emitted once after the prelude of a module whose functions use any of them.
pub(super) const HELPERS: &str = r#"#define _WGPU_FLOAT(T) \
    inline T _wgpu_div(T a, T b) { return a / b; } \
    inline T _wgpu_mod(T a, T b) { return metal::fmod(a, b); }
#define _WGPU_UINT(T) \
    inline T _wgpu_div(T a, T b) { return a / metal::select(b, T(1u), b == T(0u)); } \
    inline T _wgpu_mod(T a, T b) { return a % metal::select(b, T(1u), b == T(0u)); }
#define _WGPU_INT(T) \
    inline T _wgpu_divisor(T a, T b) { \
        T d = metal::select(b, T(1), b == T(0)); \
        return metal::select(d, metal::select(d, T(1), d == T(-1)), a == T(-2147483647 - 1)); \
    } \
    inline T _wgpu_div(T a, T b) { return a / _wgpu_divisor(a, b); } \
    inline T _wgpu_mod(T a, T b) { return a % _wgpu_divisor(a, b); }
#define _WGPU_MIXED(S, V) \
    inline V _wgpu_div(V a, S b) { return _wgpu_div(a, V(b)); } \
    inline V _wgpu_div(S a, V b) { return _wgpu_div(V(a), b); } \
    inline V _wgpu_mod(V a, S b) { return _wgpu_mod(a, V(b)); } \
    inline V _wgpu_mod(S a, V b) { return _wgpu_mod(V(a), b); }
#define _WGPU_LITERAL(S, T) \
    inline T _wgpu_div(T a, int b) { return _wgpu_div(a, T(S(b))); } \
    inline T _wgpu_div(int a, T b) { return _wgpu_div(T(S(a)), b); } \
    inline T _wgpu_mod(T a, int b) { return _wgpu_mod(a, T(S(b))); } \
    inline T _wgpu_mod(int a, T b) { return _wgpu_mod(T(S(a)), b); }
_WGPU_FLOAT(float) _WGPU_FLOAT(float2) _WGPU_FLOAT(float3) _WGPU_FLOAT(float4)
_WGPU_UINT(uint) _WGPU_UINT(uint2) _WGPU_UINT(uint3) _WGPU_UINT(uint4)
_WGPU_INT(int) _WGPU_INT(int2) _WGPU_INT(int3) _WGPU_INT(int4)
_WGPU_MIXED(float, float2) _WGPU_MIXED(float, float3) _WGPU_MIXED(float, float4)
_WGPU_MIXED(uint, uint2) _WGPU_MIXED(uint, uint3) _WGPU_MIXED(uint, uint4)
_WGPU_MIXED(int, int2) _WGPU_MIXED(int, int3) _WGPU_MIXED(int, int4)
_WGPU_LITERAL(float, float) _WGPU_LITERAL(float, float2) _WGPU_LITERAL(float, float3) _WGPU_LITERAL(float, float4)
_WGPU_LITERAL(uint, uint) _WGPU_LITERAL(uint, uint2) _WGPU_LITERAL(uint, uint3) _WGPU_LITERAL(uint, uint4)
template <typename A, typename B> inline A _wgpu_shl(A a, B b) { return a << (b & B(31)); }
template <typename A, typename B> inline A _wgpu_shr(A a, B b) { return a >> (b & B(31)); }

"#;

/// Whether translated text calls any of the [`HELPERS`].
pub(super) fn uses_helpers(text: &str) -> bool {
    ["_wgpu_div(", "_wgpu_mod(", "_wgpu_shl(", "_wgpu_shr("]
        .iter()
        .any(|call| text.contains(call))
}

fn ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'.'
}

/// Index of the delimiter that opens the group closed at `close`.
fn open_of(text: &[u8], close: usize) -> Option<usize> {
    let (open, shut) = match text[close] {
        b')' => (b'(', b')'),
        b']' => (b'[', b']'),
        b'}' => (b'{', b'}'),
        b'>' => (b'<', b'>'),
        _ => return None,
    };
    let mut depth = 0usize;
    for at in (0..=close).rev() {
        if text[at] == shut {
            depth += 1;
        } else if text[at] == open {
            depth -= 1;
            if depth == 0 {
                return Some(at);
            }
        }
    }
    None
}

/// Index just past the delimiter that closes the group opened at `open`.
fn close_of(text: &[u8], open: usize) -> Option<usize> {
    let (start, shut) = match text[open] {
        b'(' => (b'(', b')'),
        b'[' => (b'[', b']'),
        b'{' => (b'{', b'}'),
        b'<' => (b'<', b'>'),
        _ => return None,
    };
    let mut depth = 0usize;
    for (at, &b) in text.iter().enumerate().skip(open) {
        if b == start {
            depth += 1;
        } else if b == shut {
            depth -= 1;
            if depth == 0 {
                return Some(at + 1);
            }
        }
    }
    None
}

fn skip_spaces_back(text: &[u8], mut end: usize) -> usize {
    while end > 0 && text[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    end
}

fn skip_spaces(text: &[u8], mut at: usize) -> usize {
    while at < text.len() && text[at].is_ascii_whitespace() {
        at += 1;
    }
    at
}

/// Start of the primary expression that ends at `end`: a name or number with its member
/// accesses, calls, subscripts, template arguments and initialiser braces, or a parenthesised
/// group.
fn atom_start(text: &[u8], end: usize) -> Option<usize> {
    let mut at = end;
    loop {
        if at == 0 {
            return None;
        }
        match text[at - 1] {
            b')' | b']' | b'}' => at = open_of(text, at - 1)?,
            b'>' if at < end => at = open_of(text, at - 1)?,
            b if ident(b) => {
                while at > 0 && ident(text[at - 1]) {
                    at -= 1;
                }
                // The sign of an exponent belongs to its number: `1e-5`.
                if at >= 2
                    && matches!(text[at - 1], b'-' | b'+')
                    && matches!(text[at - 2], b'e' | b'E')
                    && text[at..end].first().is_some_and(u8::is_ascii_digit)
                {
                    let mut number = at - 2;
                    while number > 0
                        && (text[number - 1].is_ascii_digit() || text[number - 1] == b'.')
                    {
                        number -= 1;
                    }
                    if number < at - 2 && !(number > 0 && ident(text[number - 1])) {
                        at = number;
                    }
                }
                if at >= 2 && &text[at - 2..at] == b"::" {
                    at -= 2;
                    continue;
                }
            }
            _ => return None,
        }
        // A call, subscript or member access continues the same expression to the left.
        let continues = at > 0
            && (ident(text[at - 1]) || matches!(text[at - 1], b')' | b']' | b'>'))
            && matches!(text[at], b'(' | b'[' | b'{' | b'<' | b'.');
        if !continues {
            return Some(at);
        }
    }
}

/// Whether the operator character at `at` is a prefix operator: nothing it could apply to on
/// its left.
fn is_prefix(text: &[u8], at: usize) -> bool {
    let before = skip_spaces_back(text, at);
    if before == 0 {
        return true;
    }
    let b = text[before - 1];
    if ident(b) {
        // `return -x`: a keyword, not an operand.
        let mut word = before;
        while word > 0 && ident(text[word - 1]) {
            word -= 1;
        }
        return &text[word..before] == b"return";
    }
    !matches!(b, b')' | b']' | b'}')
}

/// Start of a unary expression ending at `end`: an atom with its prefix operators.
fn unary_start(text: &[u8], end: usize) -> Option<usize> {
    let mut at = atom_start(text, skip_spaces_back(text, end))?;
    loop {
        let before = skip_spaces_back(text, at);
        if before > 0
            && matches!(text[before - 1], b'-' | b'!' | b'~' | b'+')
            && is_prefix(text, before - 1)
        {
            at = before - 1;
        } else {
            return Some(at);
        }
    }
}

/// End of the primary expression that starts at `start`.
fn atom_end(text: &[u8], start: usize) -> Option<usize> {
    let mut at = start;
    match *text.get(at)? {
        b'(' => at = close_of(text, at)?,
        b if ident(b) && b != b'.'
            || b == b'.' && text.get(at + 1).is_some_and(u8::is_ascii_digit) =>
        {
            let number = b.is_ascii_digit() || b == b'.';
            while at < text.len() {
                // The sign of an exponent belongs to its number: `1e-5`.
                let exponent_sign = number
                    && matches!(text[at], b'-' | b'+')
                    && matches!(text[at - 1], b'e' | b'E')
                    && text.get(at + 1).is_some_and(u8::is_ascii_digit);
                if ident(text[at]) || exponent_sign {
                    at += 1;
                } else if text[at..].starts_with(b"::") {
                    at += 2;
                } else {
                    break;
                }
            }
        }
        _ => return None,
    }
    loop {
        match text.get(at) {
            Some(b'(' | b'[' | b'{') => at = close_of(text, at)?,
            // Template arguments directly before a call: `as_type<uint>(x)`.
            Some(b'<') if close_of(text, at).is_some_and(|end| text.get(end) == Some(&b'(')) => {
                at = close_of(text, at)?;
            }
            Some(b'.') => {
                at += 1;
                while at < text.len() && ident(text[at]) {
                    at += 1;
                }
            }
            _ => return Some(at),
        }
    }
}

/// End of a unary expression starting at `start`.
fn unary_end(text: &[u8], start: usize) -> Option<usize> {
    let mut at = skip_spaces(text, start);
    while matches!(text.get(at), Some(b'-' | b'!' | b'~' | b'+')) {
        at = skip_spaces(text, at + 1);
    }
    atom_end(text, at)
}

/// A binary operator from `ops` that ends at `end`, as its start; never part of `++`, `--`,
/// `->` or a compound assignment.
fn binary_before(text: &[u8], end: usize, ops: &[u8]) -> Option<usize> {
    let at = end.checked_sub(1)?;
    let b = text[at];
    if !ops.contains(&b) || is_prefix(text, at) {
        return None;
    }
    let doubled = at > 0 && text[at - 1] == b;
    (!doubled).then_some(at)
}

fn binary_after(text: &[u8], at: usize, ops: &[u8]) -> bool {
    let Some(&b) = text.get(at) else {
        return false;
    };
    ops.contains(&b)
        && !matches!(text.get(at + 1), Some(b'=' | b'>'))
        && text.get(at + 1) != Some(&b)
}

/// Operators that bind at least as tightly as the level of `op`.
fn level(op: &[u8]) -> &'static [u8] {
    if matches!(op, b"/" | b"%") {
        b"*/%"
    } else {
        b"*/%+-"
    }
}

/// The operands of the operator at `at`: where the left one starts and the right one ends.
fn operands(text: &[u8], at: usize, op: &[u8]) -> Option<(usize, usize)> {
    let chain = level(op);
    let mut left = unary_start(text, at)?;
    while let Some(previous) = binary_before(text, skip_spaces_back(text, left), chain) {
        left = unary_start(text, previous)?;
    }
    let mut right = unary_end(text, at + op.len())?;
    // `a / b * c` is `(a / b) * c`: only a looser operator takes a chain on its right.
    if op.len() == 2 {
        loop {
            let next = skip_spaces(text, right);
            if !binary_after(text, next, chain) {
                break;
            }
            right = unary_end(text, next + 1)?;
        }
    }
    Some((left, right))
}

fn helper(op: &[u8]) -> &'static str {
    match op {
        b"/" => "_wgpu_div",
        b"%" => "_wgpu_mod",
        b"<<" => "_wgpu_shl",
        _ => "_wgpu_shr",
    }
}

/// The first of `ops` at or after `from` that is a binary operator and not part of a longer
/// token.
fn find_operator(
    text: &[u8],
    from: usize,
    ops: &[&'static [u8]],
    assign: bool,
) -> Option<(usize, &'static [u8])> {
    for at in from..text.len() {
        for &op in ops {
            if !text[at..].starts_with(op) {
                continue;
            }
            let after = text.get(at + op.len()).copied();
            let before = at.checked_sub(1).map(|i| text[i]);
            let is_assign = after == Some(b'=');
            if is_assign != assign {
                continue;
            }
            // `//`, `/*`, `*/` and a third angle bracket are other tokens.
            if op == b"/"
                && (matches!(after, Some(b'/' | b'*')) || matches!(before, Some(b'/' | b'*')))
            {
                continue;
            }
            if op.len() == 2 && (after == Some(op[0]) || before == Some(op[0])) {
                continue;
            }
            return Some((at, op));
        }
    }
    None
}

fn replace_operators(text: &mut String, ops: &[&'static [u8]]) {
    let mut from = 0;
    while let Some((at, op)) = find_operator(text.as_bytes(), from, ops, false) {
        let Some((left, right)) = operands(text.as_bytes(), at, op) else {
            // Not an expression this pass understands: leave the operator as written.
            from = at + op.len();
            continue;
        };
        let call = format!(
            "{}({}, {})",
            helper(op),
            text[left..at].trim(),
            text[at + op.len()..right].trim()
        );
        text.replace_range(left..right, &call);
        // The operands may hold further operators inside parentheses.
        from = left + helper(op).len();
    }
}

/// `a /= b;` as `a = _wgpu_div(a, b);`, for each of the four operators.
fn replace_assignments(text: &mut String) {
    let ops: [&'static [u8]; 4] = [b"<<", b">>", b"/", b"%"];
    let mut from = 0;
    while let Some((at, op)) = find_operator(text.as_bytes(), from, &ops, true) {
        let bytes = text.as_bytes();
        let target = unary_start(bytes, at);
        let value_start = at + op.len() + 1;
        // The value runs to the end of the statement, or of a `for` header's last clause.
        let mut depth = 0usize;
        let mut value_end = None;
        for (index, &b) in bytes.iter().enumerate().skip(value_start) {
            match b {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' if depth == 0 => {
                    value_end = Some(index);
                    break;
                }
                b')' | b']' | b'}' => depth -= 1,
                b';' if depth == 0 => {
                    value_end = Some(index);
                    break;
                }
                _ => {}
            }
        }
        let (Some(target), Some(value_end)) = (target, value_end) else {
            from = value_start;
            continue;
        };
        let name = text[target..at].trim().to_string();
        let assignment = format!(
            "{name} = {}({name}, {})",
            helper(op),
            text[value_start..value_end].trim()
        );
        text.replace_range(target..value_end, &assignment);
        from = target + name.len();
    }
}

/// Rewrites the division, remainder and shift operators of a translated function body into
/// calls of the [`HELPERS`].
pub(super) fn define_operators(body: &str) -> String {
    let mut text = body.to_string();
    replace_assignments(&mut text);
    replace_operators(&mut text, &[b"/", b"%"]);
    replace_operators(&mut text, &[b"<<", b">>"]);
    text
}

#[cfg(test)]
mod tests {
    use super::define_operators as d;

    #[test]
    fn operators_become_calls_with_c_precedence() {
        for (source, expected) in [
            ("x = a / b;", "x = _wgpu_div(a, b);"),
            ("x = a / b / c;", "x = _wgpu_div(_wgpu_div(a, b), c);"),
            ("x = a * b / c;", "x = _wgpu_div(a * b, c);"),
            ("x = a / b * c;", "x = _wgpu_div(a, b) * c;"),
            ("x = a + b / c - d;", "x = a + _wgpu_div(b, c) - d;"),
            ("x = a % b + c;", "x = _wgpu_mod(a, b) + c;"),
            ("x = -a / b;", "x = _wgpu_div(-a, b);"),
            ("x = y - a / -b;", "x = y - _wgpu_div(a, -b);"),
            ("return a / b;", "return _wgpu_div(a, b);"),
            ("return -a / b;", "return _wgpu_div(-a, b);"),
            ("x = (a + b) / (c - d);", "x = _wgpu_div((a + b), (c - d));"),
            ("x = (a / b) / c;", "x = _wgpu_div((_wgpu_div(a, b)), c);"),
            (
                "x = f(a, b / c) / g(d)[1].y;",
                "x = _wgpu_div(f(a, _wgpu_div(b, c)), g(d)[1].y);",
            ),
            (
                "x = float3(v).xy / u.sizes[i];",
                "x = _wgpu_div(float3(v).xy, u.sizes[i]);",
            ),
            (
                "x = metal::distance(a, b) / 2.0;",
                "x = _wgpu_div(metal::distance(a, b), 2.0);",
            ),
            (
                "x = as_type<uint>(f) / 3u;",
                "x = _wgpu_div(as_type<uint>(f), 3u);",
            ),
            (
                "x = a / 1e-5 + 2.5e+3 / b;",
                "x = _wgpu_div(a, 1e-5) + _wgpu_div(2.5e+3, b);",
            ),
            ("x = a << b;", "x = _wgpu_shl(a, b);"),
            ("x = a >> 3u & m;", "x = _wgpu_shr(a, 3u) & m;"),
            ("x = a + b << c + d;", "x = _wgpu_shl(a + b, c + d);"),
            (
                "x = (a << 2u) / b;",
                "x = _wgpu_div((_wgpu_shl(a, 2u)), b);",
            ),
            (
                "if (a < b && c > d) { x = a / b; }",
                "if (a < b && c > d) { x = _wgpu_div(a, b); }",
            ),
        ] {
            assert_eq!(d(source), expected, "{source}");
        }
    }

    #[test]
    fn compound_assignments_keep_the_whole_right_side() {
        for (source, expected) in [
            ("x /= a + b;", "x = _wgpu_div(x, a + b);"),
            ("v[i].x %= 3u;", "v[i].x = _wgpu_mod(v[i].x, 3u);"),
            ("x <<= s;", "x = _wgpu_shl(x, s);"),
            ("x >>= a / b;", "x = _wgpu_shr(x, _wgpu_div(a, b));"),
            (
                "for (uint i = n; i > 0u; i /= 2u) { y += i; }",
                "for (uint i = n; i > 0u; i = _wgpu_div(i, 2u)) { y += i; }",
            ),
        ] {
            assert_eq!(d(source), expected, "{source}");
        }
    }

    #[test]
    fn everything_else_is_left_alone() {
        for source in [
            "x = a * b + c - d;",
            "x += a; y -= b; z *= c; i++; j--;",
            "if (a <= b || c >= d) { x = a < b ? c : d; }",
            "float2 v = float2(1.0, 2.0);",
            "x = as_type<float>(u) * 2.0;",
            "threadgroup_barrier(mem_flags::mem_threadgroup);",
        ] {
            assert_eq!(d(source), source);
        }
    }
}
