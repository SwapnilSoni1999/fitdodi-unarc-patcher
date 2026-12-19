# Working on Unarc Helper

Unarc Helper is a portable Windows x64 app for compatible DODI and FitGirl installers. It addresses one possible cause of unarc.dll error -11 by limiting AFR workers. Support depends on the installer contents. See README.txt for the tested scope.

## Project layout

- `ui/` contains the HTML, CSS, JavaScript and SVG assets. Tauri serves them locally without a frontend build step.
- `src-tauri/src/main.rs` exposes the desktop commands. Keep file operations and validation in Rust.
- `src-tauri/src/patch.rs` handles file selection checks, worker count, input hashes and saving a separate copy.
- `src-tauri/src/inno_patch.rs` checks compatibility, updates the AFR configuration and verifies the rebuilt installer.
- `src-tauri/src/archives.rs` verifies adjacent archives against local checksum lists.

## Build and test

Use Windows x64, stable Rust with the MSVC toolchain, Visual Studio C++ build tools, the Windows SDK and WebView2. Run these commands in PowerShell from the repository root.

```powershell
Set-Location -LiteralPath src-tauri
cargo fmt --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --release
```

The output is `src-tauri/target/release/afr-patcher.exe`. To test with the original reference installer, set `AFR_TEST_SOURCE` to its absolute local path and run `cargo test --locked --release -- --include-ignored` from `src-tauri`. Report which checks ran and whether the optional fixture was available.

For UI changes, preview the Windows build. Check file selection, drag and drop, an unsupported input, successful copy creation, and the existing-output message. Keep button names and instructions in sync with the README.

## Preserve installer safety

- Treat selected files and checksum lists as untrusted data. Keep processing offline. Never execute or upload the selected installer or its contents.
- Preserve the input and archives. Verify the selected file still matches the preview before writing. Save beside it as `Setup_patched.exe` and never overwrite a different file.
- Reject unsupported or ambiguous formats. Add regression coverage for new layouts and failed verification. Distinguish a simulated fixture from a tested real installer when describing compatibility.

## Publishing

- Keep source, lockfiles, required icons, documentation and third-party notices in Git. Keep local QA data, diagnostics, personal paths, game files, installers and builds out of commits. Review `git diff --staged` before committing.
- For releases, match the version in Cargo.toml, Cargo.lock and tauri.conf.json to the release tag. Attach the verified Windows build as `Unarc-Helper.exe` and include `THIRD-PARTY-NOTICES.txt`. The README download link depends on that exact executable name.
- Use generic sample paths in walkthroughs. Check that the public download matches the local SHA-256 and that README links and media work when signed out.
