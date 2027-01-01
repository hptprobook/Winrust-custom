# Clipboard history (0.6.0)

Code: `host/src/clipboard/` (plain Rust, tested on any OS) and `host/src/win/clipboard/` (Windows).
The history belongs to the host and does not need the WinRust taskbar.

## Behaviour

- Off until switched on (control panel > Clipboard). What is on the clipboard at that moment is not
  taken. Pause survives a restart, and nothing copied during it is collected later.
- Captured on `WM_CLIPBOARDUPDATE` only; there is no polling.
- Text up to 1 Mi UTF-16 units; pictures up to 24 MiB compressed (zlib) and 128 MiB raw; up to 512 file
  paths (never file contents). 500 entries, 30 days, 200 MB. Pins do not expire: at most 100 and
  50 MB of the total. A copy or paste of an entry starts its 30 days again.
- Not kept: anything marked for Windows to leave out of history, copies from the excluded programs
  (KeePass, KeePassXC, 1Password, Bitwarden by default; the list is editable) checked on both the
  clipboard owner and the foreground window, and text that looks like a secret key (can be turned
  off). The excluded-program check is by executable name: a renamed program or a browser extension
  is not recognised.
- Alt+Shift+V opens the list (configurable). Win+V is never taken.
- Enter pastes into the window you came from, Shift+Enter pastes plain text, Ctrl+Enter only
  copies, Esc returns. When the target is gone, elevated, or a modifier stays held, the entry is
  only copied.

## Storage and privacy

`%LOCALAPPDATA%\WinApril\Clipboard`. The index, every entry and every thumbnail are sealed with
Windows DPAPI for the current user. There is no plaintext fallback, network access, cloud sync or
logging of content, paths or window titles. Files that cannot be read are renamed and kept.

- Any program running as the same user can ask DPAPI to open the files, and can read the clipboard.
- Deleting removes files; it is not a secure erase of the disk.
- Set-aside damaged files stay until "clear everything".
- Search reads the first 4000 characters of an entry.
- Writes by WinApril are marked to stay out of Windows' own history and cloud clipboard. Windows'
  settings are not changed.
- The pinned texts of WinRust's history are imported once, on first opt-in. Its file stays.
- Under WinApril the WinRust history no longer listens, so with this history off nothing is kept.
- Plain-text paste of a file entry pastes the paths.

## Downloader handoff

The row menu of an entry that is exactly one HTTP(S) link has "Tải bằng WinApril". It asks first,
naming only the host, then queues the link in WinApril's download queue in the same process.
"Added" is reported only after the queue is saved. Capture, search and paste never call it.
Not yet tried on Windows.

## Still to check on a real Windows machine

Nothing below was run on Windows. The build is cross-compiled, its pure logic tested on Linux, and
these were tried under Wine with synthetic data: capture of text, pictures (up to 3840x2160) and
file lists; encrypted storage; restart; popup, thumbnails, search, filters, pin, delete, clear and
pause; copy (a picture comes back byte for byte) and paste into Notepad; a closed paste target;
the exclusion markers and an excluded program name; oversized and broken data; a damaged entry and a
damaged index; the old pin import.

Wine has limits: it does not move keyboard focus to the popup by itself (the test gave it focus),
and it has no elevated windows, no Windows history and other fonts.

- Capture of text, pictures (browser, Office, Paint) and files from Explorer; paste of each.
- DPAPI round trip, restart, pause, opt-in without taking the current clipboard, old pin import.
- Excluded password managers, Windows history markers, no self-capture loop.
- Vietnamese IME (Unikey, Windows Telex) in the search box; Enter while composing.
- DPI 100-200%, mixed-DPI and multiple monitors, small screens, light and dark, all five themes.
- Win+V still opens Windows' history; conflict message when Alt+Shift+V is taken.
- Paste into elevated applications (copy only expected), closed targets, terminals.
- Flameshot captures appear as pictures only while history is on.
- Popup under 100 ms with 500 entries; idle CPU near zero; quota behaviour with large pictures.
