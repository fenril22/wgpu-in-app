use crate::wgpu_canvas::WgpuCanvas;
use app_surface::{AppSurface, IOSViewObj};

#[unsafe(no_mangle)]
pub fn create_wgpu_canvas(ios_obj: IOSViewObj) -> *mut libc::c_void {
    println!(
        "create_wgpu_canvas, maximum frames: {}",
        ios_obj.maximum_frames
    );
    crate::init_logger();

    let obj = WgpuCanvas::new(AppSurface::new(ios_obj), 0_i32);
    let box_obj = Box::new(obj);
    Box::into_raw(box_obj) as *mut libc::c_void
}

#[unsafe(no_mangle)]
pub fn enter_frame(obj: *mut libc::c_void) {
    let obj = unsafe { &mut *(obj as *mut WgpuCanvas) };
    obj.enter_frame();
}

#[unsafe(no_mangle)]
pub fn change_example(obj: *mut libc::c_void, idx: i32) {
    let obj = unsafe { &mut *(obj as *mut WgpuCanvas) };
    obj.change_example(idx);
}

#[unsafe(no_mangle)]
pub fn set_offscreen_mode(obj: *mut libc::c_void, offscreen: bool) {
    let obj = unsafe { &mut *(obj as *mut WgpuCanvas) };
    obj.set_offscreen_mode(offscreen);
}

/// Set an IOSurface for zero-copy offscreen rendering.
/// The IOSurface must remain valid while offscreen mode is active.
/// Pass null to clear.
#[unsafe(no_mangle)]
pub fn set_offscreen_iosurface(obj: *mut libc::c_void, iosurface: *mut libc::c_void, width: u32, height: u32) {
    let obj = unsafe { &mut *(obj as *mut WgpuCanvas) };
    obj.set_offscreen_iosurface(iosurface, width, height);
}
