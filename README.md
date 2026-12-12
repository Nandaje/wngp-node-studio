# WNGP Node Studio

WNGP Node Studio is a native Rust and GPUI node editor for WanGP. Build typed workflows for image, video, 3D, and voice generation. Preview media on the canvas and route generated output into another node.

## Install on Windows

1. Run the Windows x64 setup executable from [GitHub Releases](https://github.com/Nandaje/wngp-node-studio/releases).
2. Open **WNGP Node Studio** from the Start menu.
3. If WanGP is already serving HTTP MCP, open **Settings → WanGP**, enter `8000` or `http://127.0.0.1:8000/mcp`, and click **Save and connect**. To have Studio launch WanGP itself, leave the port blank and select `wgp.py`.
4. Open the starter image-to-video workflow and run it with models available in your WanGP installation.

The installer contains the editor. The app requires the [Microsoft Visual C++ v14 Redistributable for x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/#latest-supported-redistributable-version). WanGP supplies the generation environment and model weights. Over HTTP MCP, Studio shows checkpoint availability reported by WanGP in the model picker. Use **Refresh model status** after downloading files in WanGP. Choose the local installation to use the built-in Deepy and prompt enhancer.

### Download models over MCP

Install the Studio checkpoint plugin once on the machine running WanGP. From this repository, run the setup script with the path to the WanGP directory.

```powershell
python installer/wangp/install_model_download_plugin.py C:/Wan2GP
```

Restart WanGP's web app with its MCP v2.1 server enabled. Reconnect Studio using the port and click **Download** beside a missing model. WanGP installs the requested weights on the server and Studio marks the model **Local** after WanGP confirms the files. The plugin accepts registered model IDs and downloads weights independently of the generation queue.

## Android preview

The [Android preview](android/README.md) connects to WanGP over MCP on your LAN. Install the ARM64 APK from the Android prerelease on [GitHub Releases](https://github.com/Nandaje/wngp-node-studio/releases).

## Updates

Studio checks GitHub for a newer stable version at startup. You can also use **Settings → About → Check for updates**. On Windows, use **Download update** or enable **Automatically download Windows updates** and apply the setting. Studio verifies the installer's SHA-256 digest and runs it when you close an installed copy of the app.

## Build from source on Windows

Install Rust with the MSVC toolchain, Visual Studio's **Desktop development with C++** workload, and a Windows SDK. Build from an x64 Developer PowerShell. If GPUI cannot find `fxc.exe`, set `GPUI_FXC_PATH` to its full path under the Windows SDK.

```powershell
cargo test --locked
cargo build --release --locked
```

The executable is `target/release/wngp-node-studio.exe`. To build the installer, install Python 3 and NSIS 3, then pass the version in `Cargo.toml` to the compiler.

```powershell
cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc | python installer/third_party_notices.py
makensis /DAPP_VERSION=0.1.3 installer/windows.nsi
```

The setup executable is written to `release/`.

## Linux Flatpak

Build on Linux with `flatpak` and `flatpak-builder` installed. The build script uses the committed source and the Freedesktop SDK from Flathub. Run it with `bash installer/linux/build-flatpak.sh`. Install the resulting bundle with `flatpak install --user release/*.flatpak`.

The Flatpak starts WanGP and its Python environment on the host and reads local reference and output files. Choose the host's `wgp.py` from **Settings → WanGP**, or launch with `flatpak run io.github.Nandaje.WngpNodeStudio --wangp /absolute/path/to/wgp.py`. Studio reports newer GitHub releases in **About**. Install the updated Flatpak through Flatpak.

---

## 👥 Contributors & Credits

### Contributors

- Creator and lead maintainer. [@Nandaje](https://github.com/Nandaje)
- AI-assisted implementation and testing. [OpenAI Codex](https://openai.com/codex/)

### Special Credits & Upstream Inspiration

- Generation engine, model catalog, MCP API, and Deepy integration. [WanGP by DeepBeepMeep](https://github.com/deepbeepmeep/WanGP)
- Native interface framework and Android platform support. [GPUI](https://crates.io/crates/gpui) · [gpui-mobile](https://github.com/itsbalamurali/gpui-mobile)
- Inspiration for the canvas layout and node-based workflow. [Blender](https://www.blender.org/) · [NodeTool](https://github.com/nodetool-ai/nodetool)
- Interface icons. [Google Material Symbols Rounded](https://fonts.google.com/icons?icon.set=Material+Symbols&icon.style=Rounded)

---

## ☕ Support & Donation

If WNGP Node Studio is useful in your workflow, you can support ongoing development. [Buy Me a Coffee for @Nandaje](https://buymeacoffee.com/nandaje)

### Support the WanGP community

DeepBeepMeep encourages users to support WanGP by helping others on GitHub or Discord. [WanGP community](https://github.com/deepbeepmeep/WanGP) · [A note from DeepBeepMeep](https://github.com/deepbeepmeep/WanGP/issues/353)
