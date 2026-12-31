# WinApril

One Windows desktop app: WinRust taskbar and Start menu, frame-rust live wallpapers and
Flameshot capture, run by one host with one tray icon. Vietnamese (default) and English.
Version 0.2.0. Status: compiles and passes a partial smoke test under Wine; **not yet run on Windows**. No release.

Run `WinApril.exe` from the assembled folder (see `BUILD.md`). Explorer stays the
Windows shell. Autostart is off.

- Settings: tray right-click > Control panel, or start the app a second time; file
  `%APPDATA%\WinApril\settings.ini`. Left-click on the tray icon captures a region.
- Theme: purple (default), blue, teal, orange, pink; light, dark or follow Windows; transparency
  slider; effects are reduced in battery saver. The host writes
  `%ProgramData%\WinRust\winapril-theme.txt`, read by WinRust and Flameshot.
- Wallpapers: two independent choices. "Windows" is the outer desktop. "WinRust" is a picture or
  video for the WinApril panels only and never changes the Windows wallpaper. A WinRust video is
  drawn behind the taskbar, Start and the other bar panels (640x360, silent). It stops on a full
  screen app and follows the battery rules. Settings saved by an earlier build that showed the
  WinApril panel wallpaper on the desktop keep that desktop: it becomes the "Windows" choice.
- Keys: also Ctrl+Shift+P (pause wallpaper) and Ctrl+Shift+D (open the panel). Configurable.
- Capture keys: Print Screen (region), Ctrl+Print Screen (full screen to clipboard). Configurable.
- Recovery: `WinApril.exe --restore` gives back the Windows taskbar and wallpaper;
  `--quit` stops the running app. A part that fails 3 times in 2 minutes is left off.

## Capture settings

Control panel > Capture: the two capture keys (with a warning when another program or Windows
holds one), pen colour and thickness, save folder. "Capture toolbar" hides, shows and reorders
the editor buttons. A colour or thickness picked inside the editor is kept for the next capture.

## Updates

The host looks at the GitHub Releases of the private `hptprobook/Winrust-custom` at start and
then every 24 hours, prereleases included. A newer version shows a tray balloon, a button in the
panel and the release notes, with "Cập nhật ngay" (Update now), "Để sau" (Later) and
"Bỏ qua phiên bản" (Skip this version). "Check for updates" also brings a skipped version back.

- Private access: sign in once from Control panel > Updates. The browser opens GitHub and the
  one-time code is on the clipboard. The token is stored for this Windows user only (DPAPI) in
  `%APPDATA%\WinApril\github.dat`; "Sign out" deletes it. The owner must register a GitHub App
  first, see `BUILD.md`.
- Install: only after a confirmation. The installer is downloaded, compared with
  `WinApril-Setup-x64.exe.sha256` from the same release and started only when it matches.
  The checksum detects a damaged or partial file. It does not prove who built it: the installer
  is not code signed.

## Known limits

- Explorer windows show the theme and a still picture, not the live video. Web page and scene
  wallpapers are not drawn behind WinRust panels.
- Frosted glass is layered translucency over a blurred picture, not a Windows (DWM) blur.
- The panel and tray window are custom drawn: keyboard works, screen readers do not.
- WinRust's own screenshot shortcut settings do nothing while the host owns the keys.
- Restoring a static wallpaper does not restore per-monitor images or a slideshow.
- With Explorer running, Win+Shift+S stays with Windows. Windows 11 can give Print Screen
  to the Snipping Tool; this behaviour is not verified.
- The editor's Save dialog follows the Windows language.
- Updates were tested with mocked GitHub answers only. No real sign-in or release download yet.
- Some WinRust developer and updater strings and a few date/number formats stay English.
- Vietnamese layout (length, overflow) is not checked on screen.

License: GPL-3.0, see `LICENSE` and `NOTICE.md`.
