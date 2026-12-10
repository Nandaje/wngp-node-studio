# WNGP Node Studio

WNGP Node Studio is a native Rust and GPUI node editor for WanGP. Build typed workflows for image, video, 3D, and voice generation. Preview media on the canvas and route generated output into another node.

## Install on Windows

1. Run the Windows x64 setup executable from [GitHub Releases](https://github.com/Nandaje/wngp-node-studio/releases).
2. Open **WNGP Node Studio** from the Start menu.
3. Open **Settings → WanGP** and select the `wgp.py` file from your WanGP installation. If WanGP is already serving MCP over HTTP, paste its local endpoint (for example, `http://127.0.0.1:8000/mcp`) into **MCP endpoint or port**. Then click **Save and connect**.
4. Open the starter image-to-video workflow and run it with models available in your WanGP installation.

The installer contains the editor. The app requires the [Microsoft Visual C++ v14 Redistributable for x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/#latest-supported-redistributable-version). Generation requires a separate WanGP installation, its Python environment, and the weights for the selected models.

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
makensis /DAPP_VERSION=0.1.2 installer/windows.nsi
```

The setup executable is written to `release/`.

## Linux Flatpak

Build on Linux with `flatpak` and `flatpak-builder` installed. The build script uses the committed source and the Freedesktop SDK from Flathub. Run it with `bash installer/linux/build-flatpak.sh`. Install the resulting bundle with `flatpak install --user release/*.flatpak`.

The Flatpak starts WanGP and its Python environment on the host and reads local reference and output files. Choose the host's `wgp.py` from **Settings → WanGP**, or launch with `flatpak run io.github.Nandaje.WngpNodeStudio --wangp /absolute/path/to/wgp.py`. Studio reports newer GitHub releases in **About**. Install the updated Flatpak through Flatpak.
