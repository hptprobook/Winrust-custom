# WinApril tools integration candidate

Integrated into 0.6.0. The microphone shortcut is row 6 (Win32 ID 6); ID 5 stays with clipboard history.
The Components button "Windows and icons" is on its own row. The notes below describe the 0.3.0 candidate.

The tools were developed on a 0.3.0 tree. No changes to OCR, translation, capture, browser bridges or the uninstaller.

## Merge with 0.6

- Keep the integrated Cargo graph and version. Merge the new host dependencies and features, then reconcile Cargo.lock. Keep shared source path from host/src/lib.rs to winrust/common/src/zones.rs. Keep the three new SVGs, their license, NOTICE.md text. (Dialog 310 in app.rc no longer exists: see below.)
- Combine the host settings read/write, hotkey arrays, reset and unregister logic, WM_HOTKEY, and shortcut rows. This isolated host uses shortcut index 4 and Win32 ID 5 for the microphone. Reserve a distinct unused ID and row if clipboard history also uses this slot. Keep the clipboard shortcut and its privacy controls.
- Retain all new Components actions from the integrated host. Place Cmd::Tools where it has room. Window Manager & Icons is now a page of the control panel (Windows → Window Manager & Icons, `host/src/ui/tools.rs` and `host/src/win/tools.rs`); the native dialog and `win/tools/view.rs` were removed. It follows the panel's colors, keyboard order and screen reader tree. The zone outline and icon previews inherit the host accent.
- Re-run the panel layout suite after combining the rows. Rebuild the three executables and collect notices from the merged dependency graph.

## Controls and limits

- The existing WinRust speaker flyout owns the mixer. Default changes target console and multimedia only. Private routing and endpoint interfaces can fail or partially apply. A failed query does not mean default. The footer opens Windows Sound settings. No background recording. The new microphone shortcut is disabled by default and controls the current default console capture endpoint.
- Components → Windows and icons. Save a named zone layout to enable it. Enter percentages as x,y,width,height separated by semicolons, up to 16 non-overlapping rectangles. The editor numbers the preview. Hold Shift while moving a resizable window on the WinApril taskbar. The automatic tiler keeps its own windows. Ordinary drag behavior and native hotkeys are unchanged.
- Saving positions stores executable paths, monitor device paths and relative window rectangles under %APPDATA%/WinApril/zones.json. No window titles. Assign an executable to a numbered saved zone on the dialog's monitor. Manual restore moves open matching windows only. Saved positions replace prior assignments for that layout. Missing screens, elevated processes, inaccessible and shared ApplicationFrameHost windows, maximized, minimized, cloaked and full-screen windows are skipped. Identical executables are matched by monitor and enumeration order. Restore counts are accepted move requests. A program may reject a move or impose a minimum size.
- Five icon styles cover folders, text documents and the Start button. Explicit local file targets can override application icons. Taskbar uses executable paths, Start uses the actual entry path, desktop uses item paths. Select the corresponding shortcut for a Start entry. No attempt to replace signed resources, Windows Start pins or special namespace icons. Reopen Start or refresh the desktop if cached. Display history stores up to 32 undo steps and up to 100 items per selection.
- Import accepts square PNG or ICO and simple vector SVG. Four MiB input, 2048 px bitmap limits, SVG up to 128 KiB with restricted geometry and no external references. Artwork is normalized to 256 px under %APPDATA%/WinApril/art. Preview writes cached assets. The original source is unchanged.
- Windows actions are separate. One user-owned .lnk or folder under the user profile per confirmation. Existing desktop.ini files, reparse paths, AppData, non-owned targets and hard-linked shortcuts are skipped. The local windows.json journal contains original shortcut bytes, which may include arguments. Protect it like the shortcuts. Up to 64 outstanding changes. Undo is last-in-first-out and refuses changed content. An intervening edit or interrupted operation may block earlier undos. Keep the journal and artwork until the affected shortcuts and folders have been restored. No Explorer restart.

## Validation

83 host library tests passed on Linux including bilingual layout, key conflicts, disabled microphone default, mixed-origin geometry, malformed inputs, all 15 style/role combinations, PNG and ICO and guarded display undo. Debug builds of WinApril, topbar and rust-explorer linked for x86_64-pc-windows-gnullvm. LLVM identified three x64 COFF files (and, in that build, the since removed dialog resource 310). No Windows execution or browser test.

On Windows 10 and 11, check audio hotplug and service restart, private API failure, independent communications role, Bluetooth and mute readback. Check mixed DPI, Shift release, cancellation, Snap, monitor removal, duplicate apps and privilege boundaries. Check the page's keyboard focus, high contrast, Vietnamese clipping and five accents. Use disposable shortcuts and folders to verify target/argument preservation, undo after restart, refusal after user edits, partial failure and icon refresh. Check an upgrade from the combined 0.6 state and hotkey collisions before release.
