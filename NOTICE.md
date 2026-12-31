# WinApril: notices

WinApril is a combined work distributed under **GPL-3.0** (see `LICENSE`).
It contains modified copies of the projects below. Their copyright and license
notices stay in their source files and license files.

| Part | Upstream project | Upstream commit | License | Folder |
|---|---|---|---|---|
| Shell (taskbar, Start, files) | WinRust | a7a8a2b8ad09aa1bf83f7fd03965ed3132892a4d | MIT OR Apache-2.0 | `winrust/` |
| Live wallpaper engine | frame-rust 3.8.0 | 0ac10edc6873ac75081d753391df24d8c05cacb0 | GPL-3.0-only | `engine/` |
| Screen capture and editor | Flameshot | 26f9fc3035328193629b3cd68f3dd899e3d10e0a | GPL-3.0-or-later | `flameshot/` |
| Host process | new code | none | GPL-3.0-or-later | `host/` |

Because `engine/` is GPL-3.0-only, the combined work is GPL-3.0-only.

## Changes to the upstream copies (2026-12)

- WinRust: managed mode (`WINAPRIL_MANAGED=1`), capture requests forwarded to the host,
  update row hidden, Vietnamese language added. Unused parts of the repository removed.
- frame-rust: the settings UI crate and `xtask` removed; bindgen for the gnullvm target.
- Flameshot: `WINAPRIL_MANAGED` build option (no tray, updater, hotkeys or own settings UI
  entry), icon resource fix, missing Vietnamese strings added, shared WinApril theme (also
  buttons, borders, inputs and tooltips); the host passes the toolbar buttons and their order,
  pen colour and thickness and the save folder for each capture.
- WinRust and host: shared WinApril theme (accent, light/dark, transparency, panel backdrop); new
  host control panel and tray window.

## Components shipped as binaries

- Qt 6 (LGPL-3.0), dynamically linked.
- libmpv, LGPL-2.1-or-later build from zhongfly/mpv-winbuild, tag 2026-12-19-af46702b05.
- Rust crates in the host, among them windows-sys, serde_json and sha2 (MIT OR Apache-2.0).
- KDSingleApplication (MIT), Qt-Color-Widgets (LGPL-3.0 with exception).
- Microsoft WebView2 Loader (cross build only; Microsoft WebView2 SDK license).
- LLVM libc++ and libunwind (cross build only; Apache-2.0 with LLVM exception).

See licenses/SOURCES.txt in the Windows package for the exact source revision,
upstream sources and build instructions. Qt and libmpv are replaceable shared
libraries. You may modify them and reverse engineer for debugging changes.
The Windows package includes LGPL texts, WebView2 SDK terms and notices, and
notices for Rust dependencies. Cargo.lock files identify the crate versions.
