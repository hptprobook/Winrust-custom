# WinApril Downloads 0.5.0 and 0.5.1

Included in 0.6.0.

The 0.5.x notes below describe the feature. Test counts are from that work.

## Use

- Open **Tải xuống / Downloads** in WinApril. Copy an authorized HTTP(S) URL and select the first button. The second button cycles through unlimited, 256, 1024 and 4096 KiB/s. The third opens the output folder. The list shows six entries per page, newest first. The worker processes queued jobs in insertion order. Click the WinApril tray icon for progress and speed. Its hover text updates during transfers.
- Chrome and Edge integration is optional. Select the bridge task in the per-user installer. In the browser extensions page, enable developer mode and load the installed `extension` folder unpacked. Both browsers must show ID `jmcapeanjndnhoahhcdgknkklhlgedoo`. The public key pins this ID for unpacked use. No signing key or store identity is included. A store build needs its own verified exact ID and matching manifest, host and tests.
- Use the toolbar action to grant or revoke access for one site. For a supported video, click the in-player button and confirm permission. Acknowledgment means the local queue was saved. Start WinApril if closed. No automatic takeover. A missing or mismatched reply offers a manual link and retry with the same request ID. Check the queue before manual paste. The host retains the request ID for replay. It rejects reuse for another URL. No cookie, auth header, referrer or URL is returned in the acknowledgment.
- The unchecked installer task writes the Chrome and Edge HKCU NativeMessagingHosts keys for `org.winapril.downloads`. Both point to the installed `native.json`. Its executable path is relative to the manifest on Windows. Uninstall removes these registrations. Remove the unpacked extension in each browser. Downloads and local history stay on disk.
- Save user files under `%LOCALAPPDATA%\WinApril\Downloads\files`. The parent contains queue.json, locks and private transfer parts. Queue URLs, including query strings, are needed in clear text until completion or cancellation. Do not share this directory. Finished rows keep a URL digest. User files are never launched. Filenames use a numeric prefix, a short ASCII stem and a safe suffix. Other direct types use .bin. Publication requires hard links on the same volume.
- Four byte ranges require a strong ETag, a known length and byte-range support. The worker validates 206, ETag and exact Content-Range. A changed validator discards old pieces. Without a usable probe the worker performs one GET and restarts from zero after pause. It rejects redirects and does not use proxy settings. A pending socket read can delay cancellation. Interrupted jobs return to the queue on startup.
- The 0.5.1 path accepts same-origin, unencrypted VOD. HLS supports finite playlists, initialization maps, master variants and a separate audio playlist. DASH supports a single static period, BaseURL, SegmentList and bounded SegmentTemplate with explicit SegmentTimeline. Select a variant in WinApril when available. The first matching audio track is used. Media retries restart from the manifest. The extension recognizes top-level HTML video sources ending in .mp4, .webm, .m3u8 or .mpd. Blob/MSE extraction, protected players, live playback, cross-origin segments, HLS byte ranges and discontinuities, open repeats and DRM are outside this implementation.
- Supply a trusted optional `ffmpeg.exe` beside WinApril.exe for separate audio and video. The worker passes local tracks to FFmpeg with a file-only protocol list and copies streams to MKV. It can keep one recognized TS, MP4 or WebM track without FFmpeg. No FFmpeg executable is bundled for this feature.

## Taskbar widget

- When a job runs, waits or is paused, a bar the host started (`WINAPRIL_MANAGED`) shows one pill at the end of the built-in widgets. It shows percent (or bytes) and speed, or the paused or queued state. It covers the running job, else the first queued, else the first paused. The tooltip has the name and details.
- A click opens a popup with name, progress, speed, waiting count, Pause/Resume and Open Downloads. It follows the V3 theme colours and has Vietnamese, English and Russian text. Tab or the arrows move between the buttons, Enter or Space presses, Esc closes.
- Host to bar: `%LOCALAPPDATA%\WinApril\Downloads\bar.txt`, written atomically on change from the one-second tick (`host/src/downloads/bar.rs`). It has the job id and file name, never a URL. Bar to host: window message `WM_APP+46` to `WinAprilHost` (wp 0 opens Downloads, wp 1 toggles the job id in lp).
- The pill is hidden when the host is not running. The tray icon and its panel are unchanged and remain the fallback: a vertical bar has no pill, and the mac-style dock was not checked. Behaviour on secondary monitors was not checked. If elevation uses another Windows account, its `%LOCALAPPDATA%` differs and no pill appears.
- Verification of the widget: host library tests 86 passed, 1 ignored (includes the new `bar::status` test). `rustc --edition 2024 --test winrust/plugins/topbar/src/downloads/state.rs` passed 3 tests. Cross release builds of WinApril.exe, WinAprilNative.exe and topbar.exe passed, with no clippy finding in the new or changed topbar code. The topbar test binaries compiled but were not run (no Wine or Windows). The popup, pill layout, hit test and host messages have not run on Windows.
- Binaries: `build/host/x86_64-pc-windows-gnullvm/release/` and `build/winrust/x86_64-pc-windows-gnullvm/release/topbar.exe`. No installer or `dist/` bundle was built.

## Source and license review

Open Download Manager, MIT, copyright 2026 Open Download Manager contributors.
[Source at the pinned revision](https://github.com/imacncheese/open-download-manager/tree/5fd1d90bbd3e1bec62a24a1c6736958f5c1ad9b1/crates/odm-core).
The source tarball SHA-256 was `7a917dc8757bda6be7f2da5cf85ec5e2ff6a1122b96a08e3112feb5a414347ad`.
Only these source portions were adapted into `host/src/downloads/odm.rs`:

- `limiter.rs` SHA-256 `6eb8ce9f6be6243c97a9f409323d4ba81297b2d9aa73cba9c9c32bf76ef60604`. The shared token bucket uses blocking waits on worker threads.
- `util.rs` SHA-256 `aaf28545061f748b8e6a31e6550d222987898c130c0bd233f4118c5a61942988`. Only parse_content_range is used. The caller compares all three values against the requested interval and total.

The original MIT text is in `browser/ODM-LICENSE.txt`. Both build scripts copy it.
No upstream executables, IPC server, browser code, downloader UI, service, credentials, Python runtime or external media are included.
The host uses ureq 3.5.2 with only rustls enabled, ring and WebPKI roots, url 2.5.9, roxmltree 0.21.3, tempfile 3.27.0 and same-file 1.0.6. See the locked Windows graph in `browser/DEPENDENCIES.txt` (85 registry packages, normal edges including proc macros). The cross build also runs the existing Cargo notice collector. This was a source and dependency license review, not a vulnerability scan.

## Integration and verification

Resolve overlaps with other branches in host Cargo.toml/Cargo.lock, lib.rs, icons.rs, search.rs, ui.rs, ui/pages.rs, ui/shell.rs, win/mod.rs, NOTICE.md, both build scripts and installer/WinApril.iss. Preserve other branches' page order, icon mapping, startup and timer handlers. The tray popup reuses the host and Windows notification area. The WinRust taskbar widget is described below. No RID files were edited.

- Host on Linux, 86 library tests passed including synthetic local silent TS, MP4 and silent audio creation, HLS and DASH retrieval and decoding, missing muxer and cancellation. To include the media test set WINAPRIL_TEST_FFMPEG to a trusted local FFmpeg executable and run `cargo test --locked --lib -- --include-ignored` under host. Other tests cover replay, file locks, corrupt state, pause and resume, odd ranges, changed ETags, bad responses, unsafe names and populated panel geometry. Test HTTP listeners bind only to ephemeral loopback ports.
- `node --test browser/test.mjs` passed three tests with fake browser APIs. `cargo clippy --locked --lib --tests` completed with existing warnings in hotkey.rs, profiles.rs and update_tests.rs. `cargo build --locked --release --target x86_64-pc-windows-gnullvm` built WinApril.exe and WinAprilNative.exe using llvm-mingw. The container lacked cc, so an isolated Zig wrapper supplied the Linux build linker. The first offline attempt lacked winapi-util. Cargo fetched the locked dependency and the final build passed offline.
- No Windows execution, browser testing, real extension installation, system registration, installer build, full Qt/WinRust bundle, production traffic, commit or publication. Windows runtime, high DPI, actual Native Messaging and installer upgrade/uninstall remain unverified.
