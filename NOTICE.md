# WinApril: notices

WinApril is a combined work distributed under **GPL-3.0** (see `LICENSE`).
It contains modified copies of the projects below. Their copyright and license
notices stay in their source files and license files.

| Part | Upstream project | Upstream commit | License | Folder |
|---|---|---|---|---|
| Shell (taskbar, Start, files) | WinRust | a7a8a2b8ad09aa1bf83f7fd03965ed3132892a4d | MIT OR Apache-2.0 | `winrust/` |
| Live wallpaper engine | frame-rust 3.8.0 | 0ac10edc6873ac75081d753391df24d8c05cacb0 | GPL-3.0-only | `engine/` |
| Screen capture and editor | Flameshot | 26f9fc3035328193629b3cd68f3dd899e3d10e0a | GPL-3.0-or-later | `flameshot/` |
| Application management | [RID Uninstaller 0.3.10](https://github.com/Buggo404/RID-Uninstaller) | ebde022641027b361b663dc601f31246c9ca803f | MIT © 2026 Buggo404 | `rid/` |
| HTTP range parser and limiter | [Open Download Manager](https://github.com/imacncheese/open-download-manager) | 5fd1d90bbd3e1bec62a24a1c6736958f5c1ad9b1 | MIT | `host/src/downloads/odm.rs`, `browser/ODM-LICENSE.txt` |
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

## Clipboard history (2027-01)

`host/src/clipboard/` and `host/src/win/clipboard/` keep the host's clipboard history. Parts of the
logic (reading text, pictures and file lists, the old pinned-text file) are adapted from the history of
WinRust in `winrust/plugins/topbar/src/hist/` (MIT OR Apache-2.0, see `winrust/LICENSE-MIT`). The
features of Smooth (fursonek/smooth, GPL-3.0-only, commit 0b93af734ee2cc3ff02f89d10e24eb874bd22107)
were a reference; none of its code is included.

## Components shipped as binaries

- Qt 6 (LGPL-3.0), dynamically linked.
- libmpv, LGPL-2.1-or-later build from zhongfly/mpv-winbuild, tag 2026-12-19-af46702b05.
- Rust crates in the host, among them windows-sys, serde_json and sha2 (MIT OR Apache-2.0).
- miniz_oxide 0.8 (MIT OR Zlib OR Apache-2.0) and adler2 (0BSD OR MIT OR Apache-2.0), in the host for
  the clipboard pictures.
- KDSingleApplication (MIT), Qt-Color-Widgets (LGPL-3.0 with exception).
- Microsoft WebView2 Loader (cross build only; Microsoft WebView2 SDK license).
- LLVM libc++ and libunwind (cross build only; Apache-2.0 with LLVM exception).

See licenses/SOURCES.txt in the Windows package for the exact source revision,
upstream sources and build instructions. Qt and libmpv are replaceable shared
libraries. You may modify them and reverse engineer for debugging changes.
The Windows package includes LGPL texts, WebView2 SDK terms and notices, and
notices for Rust dependencies. Cargo.lock files identify the crate versions.

## Device protocol references

`host/src/battery/rawm.rs` asks a RAWM mouse for its battery and charging state. The report layout
follows the public notes of rawmctl (MIT, NasirA1991, https://github.com/NasirA1991/rawmctl) and
Wireless-Device-Battery-Monitor (GPL-3.0, krisgfx9,
https://github.com/krisgfx9/Wireless-Device-Battery-Monitor). Product names belong to their owners;
WinApril is not affiliated with them.

## Fluent System Icons

The Folder, Document and Window 24 filled SVGs in host/assets/tools are from
[Microsoft Fluent System Icons](https://github.com/microsoft/fluentui-system-icons/tree/main/assets).
WinApril colors these three icons with the selected accent. The other four styles
use original artwork.

MIT License

Copyright (c) 2020 Microsoft Corporation

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
