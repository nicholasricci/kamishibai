//! NativeActivity entry point for the Android diorama APK.

#[cfg(all(target_os = "android", not(test)))]
#[path = "../diorama.rs"]
mod diorama;

#[cfg(all(target_os = "android", not(test)))]
#[bevy::prelude::bevy_main]
fn main() {
    diorama::run();
}
