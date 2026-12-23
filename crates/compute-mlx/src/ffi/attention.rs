//! MLX-C attention ABI compatibility, from v0.6 to the support for MLX 0.32.5.
//! In v0.7 `force_fused` precedes the stream, and `mlx_fast_cross_entropy` was
//! added in that release. MLX-C commit c7fb744 put `window_size` before the mask
//! mode and added `mlx_cuda_get_arch_list`. The version number does not tell these
//! apart: the v0.8.0 tag lacks the argument, while Homebrew's 0.8.0_3 has it.
use super::Handle;
use libloading::Library;
use std::ffi::{c_char, c_int};
type Legacy = unsafe extern "C" fn(
    *mut Handle,
    Handle,
    Handle,
    Handle,
    f32,
    *const c_char,
    Handle,
    Handle,
    Handle,
) -> c_int;
type ForceFused = unsafe extern "C" fn(
    *mut Handle,
    Handle,
    Handle,
    Handle,
    f32,
    *const c_char,
    Handle,
    Handle,
    bool,
    Handle,
) -> c_int;
type Windowed = unsafe extern "C" fn(
    *mut Handle,
    Handle,
    Handle,
    Handle,
    f32,
    c_int,
    *const c_char,
    Handle,
    Handle,
    bool,
    Handle,
) -> c_int;
/// MLX's default: attend to every key instead of a sliding window.
const NO_WINDOW: c_int = -1;
pub(crate) enum Attention {
    Legacy(Legacy),
    ForceFused(ForceFused),
    Windowed(Windowed),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Abi {
    Legacy,
    ForceFused,
    Windowed,
}
impl Abi {
    /// Newest first: a later library also exports the markers of earlier ones.
    fn detect(exports: impl Fn(&[u8]) -> bool) -> Self {
        if exports(b"mlx_cuda_get_arch_list\0") {
            Self::Windowed
        } else if exports(b"mlx_fast_cross_entropy\0") {
            Self::ForceFused
        } else {
            Self::Legacy
        }
    }
}
impl Attention {
    /// # Safety
    ///
    /// `library` must remain open for the lifetime of `Self` and originate from
    /// an audited MLX-C build whose attention symbol matches the selected variant.
    pub(super) unsafe fn load(library: &Library) -> Result<Self, String> {
        const NAME: &[u8] = b"mlx_fast_scaled_dot_product_attention\0";
        let abi = Abi::detect(|marker| {
            // SAFETY: The symbol is only a version marker probe and is never invoked through this pointer.
            unsafe { library.get::<unsafe extern "C" fn()>(marker) }.is_ok()
        });
        match abi {
            // SAFETY: Both markers are absent, which selects the MLX-C v0.6 `Legacy` signature.
            Abi::Legacy => unsafe { library.get::<Legacy>(NAME) }.map(|f| Self::Legacy(*f)),
            // SAFETY: `mlx_fast_cross_entropy` alone selects the MLX-C v0.7 `ForceFused` signature.
            Abi::ForceFused => {
                unsafe { library.get::<ForceFused>(NAME) }.map(|f| Self::ForceFused(*f))
            }
            // SAFETY: `mlx_cuda_get_arch_list` arrived in the same commit as the `Windowed` signature.
            Abi::Windowed => unsafe { library.get::<Windowed>(NAME) }.map(|f| Self::Windowed(*f)),
        }
        .map_err(|e| e.to_string())
    }
    /// # Safety
    ///
    /// `out` must point to writable initialized `Handle` storage, `mode` must be
    /// a valid NUL-terminated C string, and `q`, `k`, `v`, `mask`, `sinks`, and
    /// `stream` must be valid live MLX handles on the active synchronized `CALLS` gate.
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn call(
        &self,
        out: *mut Handle,
        q: Handle,
        k: Handle,
        v: Handle,
        scale: f32,
        mode: *const c_char,
        mask: Handle,
        sinks: Handle,
        stream: Handle,
    ) -> c_int {
        match self {
            // SAFETY: Caller upholds all handle, pointer, and synchronization preconditions for `Legacy`.
            Self::Legacy(f) => unsafe { f(out, q, k, v, scale, mode, mask, sinks, stream) },
            // SAFETY: Caller upholds all preconditions; `force_fused` defaults to `false`.
            Self::ForceFused(f) => unsafe {
                f(out, q, k, v, scale, mode, mask, sinks, false, stream)
            },
            // SAFETY: Caller upholds all preconditions; the window is off and `force_fused` is `false`.
            Self::Windowed(f) => unsafe {
                f(
                    out, q, k, v, scale, NO_WINDOW, mode, mask, sinks, false, stream,
                )
            },
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// # Safety
    ///
    /// `out` must be a valid aligned pointer to writable `Handle`.
    unsafe extern "C" fn legacy(
        out: *mut Handle,
        _q: Handle,
        _k: Handle,
        _v: Handle,
        _s: f32,
        _m: *const c_char,
        _mask: Handle,
        _sinks: Handle,
        stream: Handle,
    ) -> c_int {
        // SAFETY: Test caller passes `&mut out` pointing to stack storage.
        unsafe { *out = stream };
        17
    }
    /// # Safety
    ///
    /// `out` must be a valid aligned pointer to writable `Handle`.
    unsafe extern "C" fn current(
        out: *mut Handle,
        q: Handle,
        k: Handle,
        v: Handle,
        s: f32,
        m: *const c_char,
        mask: Handle,
        sinks: Handle,
        force: bool,
        stream: Handle,
    ) -> c_int {
        assert!(!force);
        // SAFETY: Forwards validated stack `out` pointer to `legacy`.
        unsafe { legacy(out, q, k, v, s, m, mask, sinks, stream) }
    }
    /// # Safety
    ///
    /// `out` must be a valid aligned pointer to writable `Handle`, and `m` a
    /// valid NUL-terminated C string.
    unsafe extern "C" fn windowed(
        out: *mut Handle,
        q: Handle,
        k: Handle,
        v: Handle,
        s: f32,
        window: c_int,
        m: *const c_char,
        mask: Handle,
        sinks: Handle,
        force: bool,
        stream: Handle,
    ) -> c_int {
        assert_eq!(window, -1);
        // SAFETY: Test caller passes a C string literal.
        assert_eq!(unsafe { std::ffi::CStr::from_ptr(m) }, c"causal");
        // SAFETY: Forwards validated stack `out` pointer to `current`.
        unsafe { current(out, q, k, v, s, m, mask, sinks, force, stream) }
    }
    #[test]
    fn exported_markers_select_the_newest_matching_abi() {
        let detect = |exported: &[&[u8]]| Abi::detect(|name| exported.contains(&name));
        let cross_entropy: &[u8] = b"mlx_fast_cross_entropy\0";
        let arch_list: &[u8] = b"mlx_cuda_get_arch_list\0";
        assert_eq!(detect(&[]), Abi::Legacy);
        assert_eq!(detect(&[cross_entropy]), Abi::ForceFused);
        assert_eq!(detect(&[cross_entropy, arch_list]), Abi::Windowed);
    }
    #[test]
    fn every_attention_abi_preserves_stream_mode_and_default_fusion() {
        let empty = Handle {
            ctx: std::ptr::null_mut(),
        };
        let mut token = 0u8;
        let stream = Handle {
            ctx: (&mut token as *mut u8).cast(),
        };
        for abi in [
            Attention::Legacy(legacy),
            Attention::ForceFused(current),
            Attention::Windowed(windowed),
        ] {
            let mut out = empty;
            assert_eq!(
                // SAFETY: `&mut out` and `c"causal"` are valid stack pointers for the fake ABI callbacks.
                unsafe {
                    abi.call(
                        &mut out,
                        empty,
                        empty,
                        empty,
                        1.,
                        c"causal".as_ptr(),
                        empty,
                        empty,
                        stream,
                    )
                },
                17
            );
            assert_eq!(out.ctx, stream.ctx);
        }
    }
}
