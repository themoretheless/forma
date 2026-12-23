//! AppKit presentation policy for the Metal sublayer owned by this window.
//! wgpu's default resize gravity stretches the previous drawable during live
//! resize. Anchor its contents top-left and disable implicit geometry animations.
// objc 0.2 macros use a legacy cargo-clippy cfg; scope compatibility to this shim.
#![allow(unexpected_cfgs)]
use objc::{
    class, msg_send,
    runtime::{BOOL, Object, YES},
    sel, sel_impl,
};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

#[link(name = "QuartzCore", kind = "framework")]
extern "C" {
    static kCAGravityTopLeft: *mut Object;
}

unsafe fn layer_for(window: &Window) -> Result<*mut Object, String> {
    let RawWindowHandle::AppKit(handle) =
        window.window_handle().map_err(|e| e.to_string())?.as_raw()
    else {
        return Err("Expected AppKit window".into());
    };
    // SAFETY: called on winit's main thread; Window outlives the NSView and its
    // layers. We only touch its CAMetalLayer, never a global/root app policy.
    // All Objective-C objects are retained by their owning view/layer or by the
    // dictionary property before this autorelease pool drains.
    unsafe {
        let view = handle.ns_view.as_ptr().cast::<Object>();
        let root: *mut Object = msg_send![view, layer];
        if root.is_null() {
            return Err("Metal root layer missing".into());
        }
        let mut layer = root;
        let is_metal: BOOL = msg_send![root,isKindOfClass:class!(CAMetalLayer)];
        if is_metal != YES {
            layer = std::ptr::null_mut();
            let children: *mut Object = msg_send![root, sublayers];
            let count: usize = msg_send![children, count];
            for i in 0..count {
                let child: *mut Object = msg_send![children,objectAtIndex:i];
                let is_metal: BOOL = msg_send![child,isKindOfClass:class!(CAMetalLayer)];
                if is_metal == YES {
                    layer = child;
                    break;
                }
            }
        }
        if layer.is_null() {
            return Err("Window Metal layer missing".into());
        }
        Ok(layer)
    }
}

/// Softbuffer owns a sibling CALayer. Keep its last CPU frame from covering
/// subsequent Metal frames, and hide Metal while the software layer presents.
pub(super) fn set_visible(window: &Window, visible: bool) -> Result<(), String> {
    // SAFETY: winit main thread; the window retains the view and its layers.
    unsafe {
        let layer = layer_for(window)?;
        let _: () = msg_send![class!(CATransaction), begin];
        let _: () = msg_send![class!(CATransaction),setDisableActions:YES];
        let hidden: BOOL = if visible { objc::runtime::NO } else { YES };
        let _: () = msg_send![layer,setHidden:hidden];
        let _: () = msg_send![layer,setContentsScale:window.scale_factor()];
        let _: () = msg_send![layer,setZPosition:1.0f64];
        let _: () = msg_send![class!(CATransaction), commit];
    }
    Ok(())
}

pub(super) fn configure(window: &Window) -> Result<(), String> {
    // SAFETY: winit main thread; layers are retained by the window.
    unsafe {
        let layer = layer_for(window)?;
        let names = [
            c"bounds",
            c"position",
            c"contents",
            c"contentsScale",
            c"drawableSize",
        ];
        let keys: Vec<*mut Object> = names
            .iter()
            .map(|name| msg_send![class!(NSString),stringWithUTF8String:name.as_ptr()])
            .collect();
        let null: *mut Object = msg_send![class!(NSNull), null];
        let values = vec![null; keys.len()];
        let actions: *mut Object = msg_send![class!(NSDictionary),dictionaryWithObjects:values.as_ptr() forKeys:keys.as_ptr() count:keys.len()];
        let _: () = msg_send![class!(CATransaction), begin];
        let _: () = msg_send![class!(CATransaction),setDisableActions:YES];
        let _: () = msg_send![layer,setActions:actions];
        let _: () = msg_send![layer,setContentsScale:window.scale_factor()];
        let _: () = msg_send![layer,setContentsGravity:kCAGravityTopLeft];
        // wgpu 29 reads this flag when acquiring the drawable and uses the
        // transaction-aware present path (waitUntilScheduled + drawable.present).
        let _: () = msg_send![layer,setPresentsWithTransaction:YES];
        let _: () = msg_send![class!(CATransaction), commit];
        let gravity: *mut Object = msg_send![layer, contentsGravity];
        let correct: BOOL = msg_send![gravity,isEqual:kCAGravityTopLeft];
        if correct != YES {
            return Err("Metal contents gravity was not applied".into());
        }
        let transactional: BOOL = msg_send![layer, presentsWithTransaction];
        if transactional != YES {
            return Err("Metal transactional presentation was not applied".into());
        }
    }
    println!(
        "Presentation: Metal topLeft + synchronized transaction; implicit resize animations disabled"
    );
    Ok(())
}

#[repr(C)]
#[derive(Clone, Copy)]
struct NSPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct NSSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct NSRect {
    origin: NSPoint,
    size: NSSize,
}

const NS_WINDOW_STYLE_MASK_FULL_SCREEN: usize = 1 << 14;

pub(crate) fn is_native_fullscreen(window: &Window) -> bool {
    let Ok(handle) = window.window_handle() else {
        return false;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return false;
    };
    unsafe {
        let view = appkit.ns_view.as_ptr().cast::<Object>();
        let ns_window: *mut Object = msg_send![view, window];
        if ns_window.is_null() {
            return false;
        }
        let mask: usize = msg_send![ns_window, styleMask];
        (mask & NS_WINDOW_STYLE_MASK_FULL_SCREEN) != 0
    }
}

/// Vertically centers the standard macOS traffic-light buttons inside a unified
/// `height`-point application header bar when not in native fullscreen.
pub(crate) fn align_traffic_lights(window: &Window, height: f64) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };
    unsafe {
        let view = appkit.ns_view.as_ptr().cast::<Object>();
        let ns_window: *mut Object = msg_send![view, window];
        if ns_window.is_null() {
            return;
        }
        let mask: usize = msg_send![ns_window, styleMask];
        if (mask & NS_WINDOW_STYLE_MASK_FULL_SCREEN) != 0 {
            return;
        }
        let close: *mut Object = msg_send![ns_window, standardWindowButton: 0usize];
        if close.is_null() {
            return;
        }
        let titlebar_view: *mut Object = msg_send![close, superview];
        if titlebar_view.is_null() {
            return;
        }
        let container: *mut Object = msg_send![titlebar_view, superview];
        if !container.is_null() {
            let win_frame: NSRect = msg_send![ns_window, frame];
            let mut c_frame: NSRect = msg_send![container, frame];
            c_frame.size.height = height;
            c_frame.origin.y = win_frame.size.height - height;
            let _: () = msg_send![container, setFrame: c_frame];

            let mut tb_frame: NSRect = msg_send![titlebar_view, frame];
            tb_frame.origin.y = 0.;
            tb_frame.size.height = height;
            let _: () = msg_send![titlebar_view, setFrame: tb_frame];
        }
        for (idx, x) in [(0usize, 14.0f64), (1, 34.0), (2, 54.0)] {
            let btn: *mut Object = msg_send![ns_window, standardWindowButton: idx];
            if !btn.is_null() {
                let b_frame: NSRect = msg_send![btn, frame];
                let y = ((height - b_frame.size.height) * 0.5).round();
                let _: () = msg_send![btn, setFrameOrigin: NSPoint { x, y }];
            }
        }
    }
}

/// Mark the content view dirty in AppKit's current run-loop mode, including
/// event tracking. Multiple frame changes can share one drawRect callback.
pub(crate) fn invalidate_view(window: &Window) -> Result<(), String> {
    let RawWindowHandle::AppKit(handle) =
        window.window_handle().map_err(|e| e.to_string())?.as_raw()
    else {
        return Err("Expected AppKit window".into());
    };
    // SAFETY: the native event handler runs on the main thread and holds
    // the window alive throughout this synchronous view message.
    unsafe {
        let view = handle.ns_view.as_ptr().cast::<Object>();
        let _: () = msg_send![view, setNeedsDisplay: YES];
    }
    Ok(())
}
