# WinApril

One Windows desktop app: WinRust taskbar and Start menu, frame-rust live wallpapers and
Flameshot capture, run by one host with one tray icon. Vietnamese (default) and English.
Version 0.10.0 (pre-release). Status: **0.10.0 is not yet checked on Windows or on any battery
device**.

Run `WinApril.exe` from the assembled folder (see `BUILD.md`). Explorer stays the
Windows shell. Autostart is off.

- Settings: tray right-click > Control panel, or start the app a second time; file
  `%APPDATA%\WinApril\settings.ini`. Left-click on the tray icon captures a region.
- Theme: purple (default), blue, teal, orange, pink; light, dark or follow Windows. The host writes
  `%ProgramData%\WinRust\winapril-theme.txt`, read by WinRust and Flameshot.
- Transparency (Wallpapers page, under its own heading): three sliders from 0 to 100% for the
  WinApril taskbar, Start and flyouts, and the control panel. They are kept per display, with
  "apply to all". A fresh install starts at 7%; an upgrade copies the old value to all three.
  The bar previews while you drag and saves on release; its settings chips and right-click menu
  change the same value. Only backgrounds turn clear: text, icons and clicks stay. Battery saver
  forces everything opaque and the page says so.
- Device battery (Devices page): the host reads once a minute and after a device is connected.
  RAWM Leviathan V4 (receiver 1915:2346, cable 1915:234A), Bluetooth devices that report a battery
  level to Windows (the only way for the ATTACK SHARK L30 Pro; its 2.4 GHz receiver is not
  supported), DualSense, Logitech HID++ and Arctis Nova 7. RAWM V4 GT is not supported. A value
  that can no longer be read shows grey with its time, or "—". Notices at 20%, 10% and 5%, once
  each per discharge. Each device can be hidden. Nothing on a device is changed.
- Wallpapers: two independent choices per display, each a picture or a video (MP4). "Windows
  background" is the desktop itself, also while WinApril draws the desktop icons. "WinApril
  background" is drawn behind the taskbar, Start and the other bar panels only (640x360, silent);
  it never changes the desktop. The page shows the real displays with resolution and refresh rate.
  Choose "Each display", "Same on all" or "Span", and pick from the menu under a preview, from the
  library, or drag a preview, a library card or a file onto a display. Choices follow a display
  when it is unplugged and connected again (`%APPDATA%\WinApril\wallpapers-displays.json`).
  Videos stop on a full screen app on their display and follow the battery rules.
  Volume and "pause while gaming" are set per display in "Each display"; "Same on all"
  and "Span" share one value, taken from the selected display, and every display gets its own back
  afterwards. Span is one picture, so a full screen or maximized window on any display holds all of
  it. The same video on several displays is heard once, at the loudest volume.
  When the desktop picture cannot be decoded, WinApril
  uses Windows' own copy, then the last good picture, then the system colour, and logs it. The
  wallpaper engine writes `%APPDATA%\WinApril\engine.log`.
- Canvas (Canvas page, off by default): 28 widgets on a display other than the primary one, in
  four scenes with an editor, five themes and automatic scene switching. It also shows the frame
  rate of the game in front. Hidden while a window there is maximized or full screen. Details and
  limits: `docs/canvas.md`.
- Clipboard history (Clipboard page, off by default): text, pictures and file paths, encrypted on
  this computer, opened with Alt+Shift+V. Details and limits: `docs/clipboard.md`.
- Downloads (Downloads page): a queue for HTTP(S) files and video, three at a time, with pause,
  resume, a speed limit, a notice when done and a pill on the WinApril taskbar. Video pages
  (YouTube, TikTok, Facebook and others) are downloaded with yt-dlp in best, 1080p, 720p or MP3;
  the tools (about 190 MB) are fetched from GitHub on first use. Files are sorted into folders by
  kind under `Downloads\WinApril` or a folder you choose; click a name for details, open or delete.
  The optional Chrome/Edge extension adds "Tải bằng WinApril" to the
  right-click menu, sends links from a page or a pasted list, puts a button on video players and
  takes over the browser's downloads, also files that need your sign-in. Connect each browser under
  Downloads > Browsers. Noticing copied file links is off by default. Details and limits:
  `docs/downloads-handoff.md`.
- Audio mixer (taskbar speaker flyout): device and per-app controls. The default device changes for
  apps and media only; the calls device stays as it is. A microphone mute shortcut is available and off by default.
- Window zones (Components, "Windows and icons"): off by default. Hold Shift while dragging a window;
  saved app positions are restored by hand. Elevated windows are skipped.
- Icon themes (same dialog): change icons inside WinApril only. Changing a Windows shortcut or folder
  asks for confirmation each time and can be undone.
- Manage apps (Components page or tray): removes desktop and current-user Store apps through
  their own uninstaller, in a separate window. Details and limits: `docs/rid-integration.md`.
- Keys: also Ctrl+Shift+P (pause wallpaper) and Ctrl+Shift+D (open the panel). Configurable.
- Capture keys: Print Screen (region), Ctrl+Print Screen (full screen to clipboard). Configurable.
- Recording a key: Print Screen, F1-F24, Insert, Home, End, Page Up, Page Down, Pause and Scroll
  Lock work alone. Every other key (letters, digits, arrows, Delete, numpad, punctuation) needs
  Ctrl, Alt, Shift or Win. Esc cancels. A refused or taken key is explained in the panel and the
  old key stays. Windows reports Print Screen only when it is released, so release PrtSc before
  Ctrl, Alt, Shift or Win; the other order changes nothing and says so.
- Recovery: `WinApril.exe --restore` gives back the Windows taskbar and wallpaper;
  `--quit` stops the running app. A part that fails 3 times in 2 minutes is left off.

## Upgrading from 0.2.x

Gaming Display and True Stretch are gone: WinApril no longer changes resolution. `gaming.json`
stays on disk unused. If a temporary resolution from 0.2.x is still on screen at the first start
(`display-session.json`), WinApril puts Windows' saved configuration back, only while every
display still shows that temporary mode, and removes the file.

## Wallpaper library

Open Library under either background. Add previews a local picture or video. Save to library
keeps a reference without applying it. Select a saved item and choose Windows or WinApril.
Removing it leaves the file and both backgrounds intact. Use Locate file to reconnect a
missing item. The existing picker still handles web and project backgrounds.

The host keeps `wallpapers-v1.json` under `%APPDATA%\WinApril`. The thumbnail cache is in memory.
Windows thumbnail providers determine which video previews have a still image.

## Capture settings

Control panel > Capture: the two capture keys (with a warning when another program or Windows
holds one), pen colour and thickness, save folder. "Capture toolbar" hides, shows and reorders
the editor buttons. A colour or thickness picked inside the editor is kept for the next capture.

## Updates

The host looks at the public releases of `hptprobook/Winrust-custom` at start and then every 24
hours, prereleases included, without signing in. A newer version shows a tray balloon, a button in
the panel and the release notes, with "Tải và cài đặt" (Download and install), "Để sau" (Later) and
"Bỏ qua phiên bản" (Skip this version). "Kiểm tra ngay" (Check now) also brings a skipped version
back. GitHub allows 60 anonymous requests an hour for one network address; past that the panel
says to try later.

One click on "Tải và cài đặt" downloads the installer, compares it with
`WinApril-Setup-x64.exe.sha256` from the same release and starts it only when it matches. The
installer shows its progress, closes WinApril and opens it again. No restart of Windows is asked
for.

- **From 0.2.0, update by hand once:** download `WinApril-Setup-x64.exe` from the release page and
  run it over the installed version. 0.2.0 asked for a GitHub sign-in that was never set up.
  Settings are kept; the old sign-in file `github.dat` is deleted without being read.
- The installer is not code signed. Windows SmartScreen can warn when you run a downloaded copy.
  The checksum detects a damaged or partial file. It does not prove who built it.

## Known limits

- Explorer windows show the theme and a still picture, not the live video. Web page and scene
  wallpapers are not drawn behind WinRust panels.
- Frosted glass is layered translucency over a blurred picture, not a Windows (DWM) blur.
- The panel and tray window are custom drawn: keyboard works, screen readers do not.
- WinRust's own screenshot shortcut settings do nothing while the host owns the keys.
- Restoring the Windows wallpaper does not restore a slideshow.
- With Explorer running, Win+Shift+S stays with Windows. Windows 11 can give Print Screen
  to the Snipping Tool; this behaviour is not verified.
- The editor's Save dialog follows the Windows language.
- The in-app update was tested with made-up GitHub answers, and the installer upgrade under Wine.
  No real in-app download on Windows yet.
- Some WinRust developer and updater strings and a few date/number formats stay English.
- Vietnamese layout (length, overflow) is not checked on screen.

License: GPL-3.0, see `LICENSE` and `NOTICE.md`.
