# WinApril Downloads (0.10.0)

## Use

- **Queue** (Downloads page): "Download copied links" adds every HTTP(S) link on the clipboard (up
  to 100). Up to three downloads run at once and share the speed limit. A notice appears when a
  download finishes. An existing file is never overwritten: the new one gets ` (1)`. Jobs made by
  0.6.0 stay in `%LOCALAPPDATA%\WinApril\Downloads\files` ("Older files").
- **Save folder** (Options): `Downloads\WinApril` unless another folder is chosen. Sorting into
  `Video`, `Nhạc`, `Ảnh`, `Tài liệu`, `Tệp nén`, `Chương trình` and `Khác` is on by default and can
  be switched off. Both apply to new files only; old files are not moved.
- **Details** (click a name): kind, size, source, link, location, times and the failure reason.
  "Open file" and "Show in folder" act only on the user's click. Saved files keep the Windows "from
  the Internet" mark, so Windows still asks before it runs a program. "Remove from list" keeps the
  file. "Delete the file" asks first, then moves it to the Recycle Bin. "Download again" and "Copy
  link" use the page address kept for the item until the item is removed.
- **Copied links** (Downloads > Browsers, off by default): when a single link to a known file type
  is copied, a notice appears. Only a click on it queues the link. What was copied before the switch
  was turned on, private clipboard content and excluded programs are not read.
- **Connect a browser** (Downloads > Browsers): Connect writes the per-user
  `NativeMessagingHosts\org.winapril.downloads` key for Chrome or Edge; Disconnect removes it
  (another copy's registration is left alone). "Check the bridge" runs `WinAprilNative.exe` and
  expects an answer. The line under each browser shows when its extension last reached the host.
  Edge can also use Chrome's registration. Nothing is registered without this button or the
  installer's box; a silent in-app update does not register again.
- **Install the extension**: `chrome://extensions` or `edge://extensions`, Developer mode, Load
  unpacked, the `extension` folder (the folder picker shows no files: press Select Folder). After a
  WinApril update, press reload on the extension card. ID `jmcapeanjndnhoahhcdgknkklhlgedoo`.
  Not published in a store. Extension and app must be the same version.
- A closed WinApril is started in the background when the extension sends an accepted link.
- **Right-click** a link, image, video or audio > "Tải bằng WinApril".
- **Popup**: connection state, takeover switch, video buttons for this site, find file links on the
  page, skip the next automatic download, and why Chrome kept the last file.
- **Settings page**: takeover, all or selected sites, excluded sites and file types, up to 100
  pasted links. The extension text is Vietnamese only.
- **Access**: downloads, requests, cookies and all sites are granted at install. Takeover is on by
  default; an update from before 0.9.0 turns it on once.
- **Video buttons**: on every site unless turned off for it in the popup, over a player with
  something to save. On a known video site, and for a `blob:` player, the button sends the page of
  the video and asks the quality. Otherwise it offers the direct MP4/WebM and finished HLS/DASH the
  page has loaded.

## Video

- A page on a known video site (YouTube, TikTok, Facebook, Instagram, X, Vimeo, Reddit and others,
  the list in `host/src/downloads/video.rs` and `browser/extension/rules.js`) goes to yt-dlp. So does
  a link the direct engine finds to be a web page. Paste it into the queue, right-click it, or use
  the button on the video. Quality: best, 1080p, 720p or MP3 only.
- The first video download fetches `yt-dlp.exe`, `deno.exe`, `ffmpeg.exe` and `ffprobe.exe` from
  their GitHub releases into `%LOCALAPPDATA%\WinApril\Downloads\tools` (about 190 MB download,
  340 MB on disk) and checks each against the SHA-256 that GitHub reports. They are not in the
  installer. yt-dlp is checked for an update at most once a day. Uninstall removes the folder.
- Cookies: the extension hands the page's cookies to WinApril with a video page, except for Google
  and YouTube, whose cookies are never taken. WinApril keeps them sealed with Windows DPAPI and gives
  them to yt-dlp, in a temporary file deleted right after, only when the site asks for a sign-in.
- No DRM, no live streams, no playlists. A site can refuse yt-dlp, and a video in a feed may have no
  address of its own: open it on its own page first.

## Automatic takeover

No size limit. Taken over only when all hold: switched on, not incognito, not started by an
extension, HTTP(S) without user name, not seen to be a form post (a request the worker did not see
needs a known size), not a page, not a script or playlist type, site and type filters pass, and
Chrome rates it safe. Installers (exe, msi, appx, msix) are taken while Chrome has not checked them
yet; one that Chrome warns about stays.

The app first fetches the link without cookies or headers and must get the same size. When that is
refused (sign-in, web page, other size, gone, server error) the extension asks once more with the
cookies, referrer and user agent of that download. The app keeps them sealed with Windows DPAPI in
the queue, sends the cookie only to the origin of the link, and drops them when the job is done or
cancelled. Otherwise the browser keeps the file.

Order: journal (no link) > pause > `prepare` (job held) > cancel in browser > verify cancelled >
`commit`. A held job never starts by itself. Refusal or no answer: abort and resume the browser.
A lost commit answer is retried and finished at the next worker start; a job WinApril no longer has
is downloaded again by the browser.

## Protocol

One JSON message per native process, at most 256 KiB. v2 operations: `ping`, `add`, `prepare`,
`commit`, `abort`, `status`, `probe`, `video`. The 0.6.0 form `{id,url}` is still accepted for media. Replies
carry `ok`, `id`, `version` and an error code, never a link.

## Limits

- POST, single-use links and downloads protected by other headers stay in the browser. A server that gives a different file of the same size without
  cookies cannot be told apart.
- Installers leave Chrome before its malware scan. The Windows "from the Internet" mark stays, so
  SmartScreen still checks them.
- No DRM, encrypted or live streams, MSE capture, cross-origin media segments, HLS byte ranges or
  discontinuities, or protected music.
- Up to five redirects; none from HTTPS to HTTP or from a public address to a local one (by literal
  address; a public name resolving to a private address is not detected). No proxy support.
- The browser's safety verdict can still change after the takeover decision. Script and shortcut
  types are refused by both sides.
- A cancel by the user in the instant between the last check and the extension's cancel cannot be
  told from the extension's own.
- Direct downloads resume with four ranges only with a strong ETag and known length.
- The queue keeps full links (with query strings) in clear text until a job completes or is
  cancelled. After that it keeps only an address without token-like parameters, until the item is
  removed, under `%LOCALAPPDATA%\WinApril\Downloads`.
- Uninstall removes registrations that point at the installed folder. Remove the unpacked
  extension in each browser yourself.

## Checks (0.10.0)

Rust library tests, including a fake yt-dlp; Node tests with fake browser APIs; Windows x64 cross
build; installer and upgrade under Wine. Real downloads with yt-dlp on Linux: YouTube (MP4 and
MP3) and a plain web page worked; TikTok, Vimeo and Facebook refused the test server. Not run on
Windows, in a real browser or with a signed-in account.

## Checks (0.9.0)

Rust library tests with synthetic loopback servers and fake registry; Node tests with fake browser
APIs; Windows x64 cross build. No browser, Windows, real registry or real clipboard test yet.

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
