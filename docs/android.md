# Android diorama smoke test

The Android APK opens the same 2.5HD diorama as the desktop example, directly
in Play mode. Drag a finger away from the initial touch point and hold to
walk. Lift the finger to stop. The gold marker is the exploration goal.

## Build

Use Rust 1.97.1 or later, JDK 17, Android SDK command-line tools, platform
tools, SDK Platform 35, Build Tools 35.0.0, NDK r28c, and `cargo-apk` 0.10.0.
The NativeActivity APK requires Android 8 (API 26) or later. It can contain
both `arm64-v8a` for devices and `x86_64` for emulators.

From the repository root, with `ANDROID_HOME` pointing to the SDK and its
command-line tools and `platform-tools` on your `PATH`:

```sh
sdkmanager "platform-tools" "platforms;android-35" "build-tools;35.0.0" "ndk;28.2.13676358"
export ANDROID_NDK_ROOT="$ANDROID_HOME/ndk/28.2.13676358"
rustup target add aarch64-linux-android x86_64-linux-android
cargo install --locked cargo-apk --version 0.10.0
cargo apk build --example diorama-android
```

Add `--target x86_64-linux-android` for an emulator-only APK, or
`--target aarch64-linux-android` for an ARM64-only APK. The output is
`target/debug/apk/examples/kamishibai-diorama.apk`.

The APK uses Bevy's NativeActivity integration and the
[`cargo-apk` example packaging command](https://docs.rs/crate/cargo-apk/0.10.0).

## Install and test

Connect an Android device with USB debugging enabled, or create an Android 15
(API 35) AVD with the Google APIs x86_64 system image. Start the AVD and wait
until it appears in `adb devices`. Use `adb -s SERIAL` if more than one device
is present.

To create and start the AVD from the command line:

```sh
sdkmanager "emulator" "system-images;android-35;google_apis;x86_64"
avdmanager create avd --name Kamishibai --package "system-images;android-35;google_apis;x86_64"
"$ANDROID_HOME/emulator/emulator" -avd Kamishibai -gpu auto
```

Wait for `adb shell getprop sys.boot_completed` to print `1` before installing.
The first boot can take several minutes when CPU acceleration is unavailable.

```sh
adb install -r target/debug/apk/examples/kamishibai-diorama.apk
adb shell am start -n io.github.nicholasricci.kamishibai/android.app.NativeActivity
```

1. At launch, check that the landscape view shows a sharp pixel-art hero and
   trees in a lit 3D scene, with shadows visible on the ground.
2. Drag and hold in each cardinal direction. Check that the character animates
   in the correct direction, the camera follows, and movement stops on release.
3. Approach a wooden or stone block head-on and keep dragging toward it.
   The hero should stop at the face. Drag sideways to go around the block.
4. Reach the gold marker and check that the completion message appears.

To record a failure, capture the device or AVD name, Android version, ABI, GPU
mode and log output. A screenshot can help distinguish a rendering issue from
an input issue.

```sh
adb shell getprop ro.build.version.release
adb shell getprop ro.product.cpu.abi
adb logcat -d -s RustStdoutStderr AndroidRuntime
adb exec-out screencap -p > diorama-android.png
```

## Validation environment

- Android Emulator 37.4.3.0, Google APIs Android 15 (API 35), x86_64,
  system image revision 9, build `AE3A.240806.043`.
- CPU emulation used TCG because the host had no KVM device. Vulkan ran on
  Mesa llvmpipe and Bevy fell back to CPU light clustering.
- The signed x86_64 APK installed and drew the diorama with sharp sprites,
  lit blocks, ground shadows, and the gold goal marker. An ADB swipe moved
  the character and the camera followed.
- Android System UI showed an ANR dialog during the first software-emulated
  boot. On retry, the emulator reported invalid graphics buffers, returned
  black frames, and disconnected during capture. The block-stop check on
  Android remains unverified. Run it on a hardware-accelerated AVD or device.
- A desktop regression test feeds Bevy touch events through the same movement
  system and checks the drag threshold, continued collision while holding,
  sideways movement, and stopping when the finger lifts.
