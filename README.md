# WinApril

One Windows desktop app: WinRust taskbar and Start menu, frame-rust live wallpapers and
Flameshot capture, run by one host with one tray icon. Vietnamese (default) and English.
Status: compiles and passes a partial smoke test under Wine; **not yet run on Windows**. No release.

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

## Known limits

- Explorer windows show the theme and a still picture, not the live video. Web page and scene
  wallpapers are not drawn behind WinRust panels.
- Frosted glass is layered translucency over a blurred picture, not a Windows (DWM) blur.
- The panel and tray window are custom drawn: keyboard works, screen readers do not.
- WinRust's own screenshot shortcut settings do nothing while the host owns the keys.
- Restoring a static wallpaper does not restore per-monitor images or a slideshow.
- With Explorer running, Win+Shift+S stays with Windows. Windows 11 can give Print Screen
  to the Snipping Tool; this behaviour is not verified.
- Some WinRust developer and updater strings and a few date/number formats stay English.
- Vietnamese layout (length, overflow) is not checked on screen.

License: GPL-3.0, see `LICENSE` and `NOTICE.md`.
