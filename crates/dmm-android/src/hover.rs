//! Lets a finger explore the screen for a screen reader.
//!
//! Exploring by touch arrives as hover events. Android offers one to the
//! views, where the accessibility adapter listens, only once the native side
//! says it did nothing with it. winit 0.30 does nothing with hover events and
//! says it handled them. So the linker sends that answer here (`build.rs`),
//! to be put right on its way. To go once a winit release does it.

use std::ffi::{c_int, c_void};

const EVENT_TYPE_MOTION: i32 = 2;
const ACTION_MASK: i32 = 0xff;
const ACTION_HOVER_MOVE: i32 = 7;
const ACTION_HOVER_ENTER: i32 = 9;
const ACTION_HOVER_EXIT: i32 = 10;

#[expect(unsafe_code, reason = "functions of the NDK's libandroid")]
#[link(name = "android")]
unsafe extern "C" {
    fn AInputEvent_getType(event: *const c_void) -> i32;
    fn AMotionEvent_getAction(event: *const c_void) -> i32;
    /// The linker's name for the system's own `AInputQueue_finishEvent`.
    fn __real_AInputQueue_finishEvent(queue: *mut c_void, event: *mut c_void, handled: c_int);
}

/// What every call to `AInputQueue_finishEvent` in this library reaches: the
/// same, but a hover event is never reported as handled.
///
/// # Safety
///
/// As for `AInputQueue_finishEvent`: an event got from this queue and not
/// finished yet.
#[expect(
    unsafe_code,
    reason = "stands in for a C function, called with that function's own arguments"
)]
#[unsafe(no_mangle)]
unsafe extern "C" fn __wrap_AInputQueue_finishEvent(
    queue: *mut c_void,
    event: *mut c_void,
    handled: c_int,
) {
    // SAFETY: the caller's event is valid until it is finished, which is the
    // last call; its action is read only of a motion event.
    unsafe {
        let hover = AInputEvent_getType(event) == EVENT_TYPE_MOTION
            && matches!(
                AMotionEvent_getAction(event) & ACTION_MASK,
                ACTION_HOVER_MOVE | ACTION_HOVER_ENTER | ACTION_HOVER_EXIT
            );
        __real_AInputQueue_finishEvent(queue, event, if hover { 0 } else { handled });
    }
}
