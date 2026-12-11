# WNGP Node Studio for Android

The Android preview is a GPUI client for WanGP MCP over Streamable HTTP on a trusted LAN. It requires an ARM64 device running Android 8.0 or later.

Enable MCP in WanGP on your computer. Bind MCP to the computer’s private LAN address with `--mcp-host <LAN-IP>` and enable async jobs with `--mcp-async`. Enter that address and the MCP port in the app, then tap Connect. The default port is 8000. Your phone must be able to reach the address on the local network.

Edit the Text Prompt, select a model from the server catalog, and tap Run. Enable **Use image as start frame** to add the image-to-video step. The app shows generation progress and displays the generated image. The video stays on the WanGP server and its output path appears when the run finishes.

## Build the preview APK

Install Rust, cargo-ndk, Java 17 or later, Gradle 9.9.2, Android SDK platform 34, and Android NDK 26.1.10909125. Set `ANDROID_HOME` to the Android SDK. The commands below run from the `android` directory using Bash.

```sh
rustup target add aarch64-linux-android
cargo install cargo-ndk --locked
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/26.1.10909125"
cargo ndk --target arm64-v8a --platform 26 --output-dir app/build/rust build --locked --lib
gpui_root=$(cargo metadata --locked --format-version 1 --filter-platform aarch64-linux-android |
  python -c 'import json, pathlib, sys; print(next(pathlib.Path(p["manifest_path"]).parent for p in json.load(sys.stdin)["packages"] if p["name"] == "gpui-mobile"))')
gradle "-PgpuiMobileSource=$gpui_root" :app:assembleDebug
```

The debug APK is written to `app/build/outputs/apk/debug/app-debug.apk`.
