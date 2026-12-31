//! Makes AccessKit's adapter, which describes the window to screen readers.
//!
//! The adapter's Java class is in the APK, built from the crate's source
//! (`android/app/build.gradle`). The copy the crate can load by itself does
//! not load on Android 8 and 9, and took the application down with it as it
//! started. But the adapter looks its class up by JNI's `FindClass`, which
//! sees the APK's classes only under a call from one of them, and the window's
//! thread is a native one. So the way there is through the activity:
//! `MainActivity.attachScreenReader` calls `makeAdapter` back.

use accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
use accesskit_android::InjectingAdapter;
use dmm_gui::ScreenReaderLink;
use jni::errors::Error;
use jni::objects::JObject;
use jni::{Env, NativeMethod, jni_sig, jni_str, native_method};
use std::cell::RefCell;

thread_local! {
    /// What the adapter is to be made with, and the adapter: both calls are
    /// on the window's thread, one inside the other.
    static LINK: RefCell<Option<ScreenReaderLink>> = const { RefCell::new(None) };
    static MADE: RefCell<Option<InjectingAdapter>> = const { RefCell::new(None) };
}

const MAKE_ADAPTER: NativeMethod = native_method! {
    fn make_adapter(window: android.view.View),
};

/// The adapter on the window of `activity`, a `MainActivity`.
#[expect(
    unsafe_code,
    reason = "giving a Java method its native half, which the macro checked against its signature"
)]
pub fn make(
    env: &mut Env<'_>,
    activity: &JObject<'_>,
    link: ScreenReaderLink,
) -> Result<InjectingAdapter, Error> {
    let class = env.get_object_class(activity)?;
    // SAFETY: `native_method!` checks the function against its signature.
    unsafe { env.register_native_methods(&class, &[MAKE_ADAPTER]) }?;
    LINK.set(Some(link));
    env.call_method(
        activity,
        jni_str!("attachScreenReader"),
        jni_sig!("()V"),
        &[],
    )?;
    MADE.take().ok_or(Error::NullPtr("the adapter"))
}

/// `MainActivity.makeAdapter`. A panic in here reaches [`make`] as a Java
/// exception: the window then runs without a screen reader.
fn make_adapter<'local>(
    env: &mut Env<'local>,
    _activity: JObject<'local>,
    window: JObject<'local>,
) -> Result<(), Error> {
    if let Some(link) = LINK.take() {
        let adapter = InjectingAdapter::new(env, &window, Window(link.clone()), Window(link));
        MADE.set(Some(adapter));
    }
    Ok(())
}

/// What the adapter asks of the window, on Android's UI thread.
struct Window(ScreenReaderLink);

impl ActivationHandler for Window {
    /// None yet: the window draws on a thread of its own, and its next
    /// frame brings the tree.
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.0.activate();
        None
    }
}

impl ActionHandler for Window {
    fn do_action(&mut self, request: ActionRequest) {
        self.0.act(request);
    }
}
