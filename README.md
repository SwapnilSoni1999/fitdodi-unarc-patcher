# Unarc Helper

**[Download Unarc-Helper.exe for Windows (64-bit)](https://github.com/SwapnilSoni1999/fitdodi-unarc-patcher/releases/latest/download/Unarc-Helper.exe)**

Unarc Helper is **designed specifically for DODI and FitGirl repacks**. It can fix **unarc.dll error -11** when a compatible installer uses too many CPU threads to unpack files. It creates a separate copy and leaves your original files untouched.

## Watch the 26-second walkthrough

https://github.com/user-attachments/assets/8895cae9-4582-4f50-b4d5-81dd5a43cdcb

## How to use it

Use the PC where you plan to install the game.

1. Download **Unarc-Helper.exe** above and double-click it. No installation is needed.
2. Drag your original **Setup.exe** into the window or select it with **Browse files**.
3. If you see **Compatible installer found**, click **Create patched copy**.
4. Click **Show in folder**. If you trust the original installer, run **Setup_patched.exe** from the same folder to try the installation again.

The app works offline. It never runs your installer, uploads files or replaces system DLLs. The Windows app is unsigned, so Windows may show a warning.

## Will it work for my game?

Compatibility depends on how the installer was built. We tested one real DODI installer for *Assassin's Creed Unity*. FitGirl installers are unverified.

- **Cannot use this file** — Check that you selected the original `Setup.exe` on a local drive. If the installer is unsupported, the app leaves it alone.
- **Still getting an error?** Check free disk space and try **Check archives** → **Start check**. This needs a checksum list included with your download. The patch cannot repair missing or damaged files.
- **Missing WebView2?** Get the [WebView2 Evergreen Runtime from Microsoft](https://developer.microsoft.com/microsoft-edge/webview2/).

[Full user guide](README.txt) · [All releases](https://github.com/SwapnilSoni1999/fitdodi-unarc-patcher/releases)

## Having an issue?

[**Please create an issue**](https://github.com/SwapnilSoni1999/fitdodi-unarc-patcher/issues/new?template=bug_report.yml) and tell us where you got stuck. Include the exact error message if you saw one. Hide personal details in screenshots and avoid attaching installers or game files.

<details>
<summary>For developers · build, tests and source layout</summary>

A Tauri 2 desktop utility for x64 Windows. The frontend is local HTML, CSS and JavaScript. The Rust backend uses the [Inno reader](https://docs.rs/inno/latest/inno/) and liblzma to inspect a user-selected installer, update one compatible AFR worker setting and save a verified sibling file. It never runs the selected executable. See [README.txt](README.txt) for compatibility and user instructions.

## Build

Use a current stable Rust toolchain for x86_64-pc-windows-msvc with the Visual Studio C++ build tools, Windows SDK and [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/). From PowerShell in the source folder, run

```powershell
Set-Location -LiteralPath src-tauri
cargo build --locked --release
```

The output is target/release/afr-patcher.exe. The distribution names it Unarc-Helper.exe. No Node, Git, external xz utility or Tauri CLI is needed to run the executable. Keep the notices with the binary. The Windows resource compiler uses an isolated temporary icon path to support source directories containing an apostrophe.

## Developer checks

Run from src-tauri. The optional tests expect the original reference installer set in AFR_TEST_SOURCE. They use temporary directories and do not execute it.

```powershell
cargo fmt --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --locked --release
# Optional, only with the matching local test file
$env:AFR_TEST_SOURCE = 'C:\LocalFixture\Setup.exe'
cargo test --locked --release -- --include-ignored
```

## Code map

- ui/app.js handles the file dialog, drop events, UI state and verification progress.
- src-tauri/src/main.rs contains the desktop IPC handlers.
- src-tauri/src/patch.rs binds the preview to the input hash, checks conflicting outputs and saves a staged file without overwriting. The reference hashes are an extra regression check on one known installer. Other builds are evaluated by their contents.
- src-tauri/src/inno_patch.rs locates file records by name, checks helper capabilities, rewrites the configuration, updates chunk sizes, offsets and checksums and reopens the result. No original installer files are embedded.
- src-tauri/src/archives.rs checks adjacent archive files against an existing local checksum list. Only archive basenames are accepted.

</details>
