# WNGP Node Studio

WNGP Node Studio is a native Rust and GPUI node editor for WanGP. Build typed workflows for image, video, 3D, and voice generation. Preview media on the canvas and route generated output into another node.

## Install on Windows

1. Run the Windows x64 setup executable from [GitHub Releases](https://github.com/Nandaje/wngp-node-studio/releases).
2. Open **WNGP Node Studio** from the Start menu.
3. Open **Settings → WanGP** and select the `wgp.py` file from your WanGP installation. If WanGP is already serving MCP over HTTP, paste its local endpoint (for example, `http://127.0.0.1:8000/mcp`) into **MCP endpoint or port**. Then click **Save and connect**.
4. Open the starter image-to-video workflow and run it with models available in your WanGP installation.

The installer contains the editor. The app requires the [Microsoft Visual C++ v14 Redistributable for x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/#latest-supported-redistributable-version). Generation requires a separate WanGP installation, its Python environment, and the weights for the selected models.

## Build from source on Windows

Install Rust with the MSVC toolchain, Visual Studio's **Desktop development with C++** workload, and a Windows SDK. Build from an x64 Developer PowerShell. If GPUI cannot find `fxc.exe`, set `GPUI_FXC_PATH` to its full path under the Windows SDK.

```powershell
cargo test --locked
cargo build --release --locked
```

The executable is `target/release/wngp-node-studio.exe`. To build the installer, install Python 3 and NSIS 3, then pass the version in `Cargo.toml` to the compiler.

```powershell
cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc | python installer/third_party_notices.py
makensis /DAPP_VERSION=0.1.1 installer/windows.nsi
```

The setup executable is written to `release/`.
