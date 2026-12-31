# Building WinApril

Target: Windows 10/11, x64. Output: `dist\WinApril\` (portable folder). The installer is made from it.

## Native Windows build (MSVC). Not yet run.

Install:

1. Visual Studio 2022 Build Tools, "Desktop development with C++" (includes CMake and Ninja).
2. Rust stable through rustup (`rustup default stable-x86_64-pc-windows-msvc`); tested version 1.100.1.
3. LLVM (for `libclang`, used by the engine's JavaScript bindings if bindgen runs).
4. Qt 6.8.3, `msvc2022_64`, with the Qt SVG and Qt Tools components.
5. Git (CMake downloads Qt-Color-Widgets and KDSingleApplication; this needs network once).

Get the pinned libmpv:

- Archive: `https://github.com/zhongfly/mpv-winbuild/releases/download/2026-12-19-af46702b05/mpv-dev-lgpl-x86_64-20261219-git-af46702b05.7z`
- Archive SHA-256: `af91fbd64da407caa519c5df7ac045e7306bba08fe71e839b154d835d08012c3`
- Extract `libmpv-2.dll` (SHA-256 `cf0c240d16cb0c0761c700e9f1ba0a93f0722b77e2241b6521c1cd625665d069`).

In a "x64 Native Tools" PowerShell:

```powershell
.\scripts\build-windows.ps1 -QtDir C:\Qt\6.8.3\msvc2022_64 -LibMpvDll C:\path\libmpv-2.dll
```

## Linux cross build (llvm-mingw). Verified to compile and assemble.

Needs: llvm-mingw (clang 23.1.8 used), Rust 1.100.1 with
`rustup target add x86_64-pc-windows-gnullvm`, CMake, Ninja, libclang,
Qt 6.8.3 `llvm-mingw_64` (target) and `gcc_64` (host tools), the libmpv DLL above.

```bash
export LLVM_MINGW=/opt/llvm-mingw
export QT_TARGET=/opt/qt/6.8.3/llvm-mingw_64 QT_HOST=/opt/qt/6.8.3/gcc_64
export LIBMPV_DLL=/opt/mpv/libmpv-2.dll
export LIBCLANG_PATH=/opt/libclang   # folder that contains libclang.so
scripts/build-cross.sh
```

## Installer and release

```bash
(cd dist && zip -qr /some/dir/WinApril-portable.zip WinApril)
installer/build-installer.sh /some/dir/WinApril-portable.zip dist   # needs Docker
```

This writes `dist/WinApril-Setup-x64.exe` and `dist/WinApril-Setup-x64.exe.sha256`.
The version is in two places: `host/Cargo.toml` and `AppVersion` in `installer/WinApril.iss`.

The app updates itself from a GitHub release of `hptprobook/Winrust-custom` that has:

- a tag that is the version, for example `v0.3.0` (a draft is ignored, a prerelease is offered);
- both files above as assets, with exactly those names.

A release without both assets is not offered.

## GitHub sign-in setup (needed once, by the repository owner)

The repository is private, so the app needs the owner's GitHub App. No secret or token is built in.

1. GitHub > Settings > Developer settings > GitHub Apps > New GitHub App.
2. Any name and homepage URL. Turn **Webhook** off. Turn **Enable Device Flow** on.
3. Repository permissions: **Contents: Read-only**. Nothing else (Metadata is added by GitHub).
4. Install the app on `hptprobook` with "Only select repositories": `Winrust-custom`.
5. Copy the **Client ID** (not the App ID, no client secret is needed). Give it to the build:
   `export WINAPRIL_GITHUB_CLIENT_ID=<client id>` before the build script, or set
   `github_client_id=<client id>` in `%APPDATA%\WinApril\settings.ini`.

A user who signs in must already have access to the repository.

## Tests

```bash
cd host && cargo test      # platform-independent logic, runs on Linux and Windows
cd winrust && cargo test -p winrust-common -p topbar   # Windows
```

Under Wine 9, `winrust-common` and `topbar` fail the same tests as the unmodified WinRust
copy (missing Wine functions). `cargo test -p rust-explorer` does not compile, also in the
unmodified copy (`desk_sys.rs:190`).

## Layout

```
WinApril\
  WinApril.exe        the only program the user starts
  shell\   topbar.exe, rust-explorer.exe
  engine\  frame-tools.exe, libmpv-2.dll
  capture\ flameshot.exe, Qt DLLs and plugins, translations\
```
