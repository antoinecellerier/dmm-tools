//! Routes the native activity's answers about input events through
//! `src/hover.rs`, on Android alone.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo::rustc-link-arg-cdylib=-Wl,--wrap=AInputQueue_finishEvent");
    }
}
