# Canvas: widgets on the second display

Off by default. Control panel > Canvas > "Bật Canvas", then choose the display. The default is the
first display that is not primary. With one display nothing is shown.

**Status: not yet run on Windows.** It builds for Windows and the rules are tested on Linux.

## Behaviour

- Canvas is a layered window that is never topmost and never takes the keyboard.
- The second display has no editing controls. Only the daily ones: music, volume, launcher,
  switches, to-do, pomodoro and the like. Everything else is on the Canvas page.
- It changes size only after the work area of the display has stayed the same for 3 seconds, so a
  taskbar that restarts does not make the widgets jump.
- It stays just above the desktop window (Explorer's, or rust-explorer's), so every other window is
  over it. Where there is no widget, the mouse goes to what is under it.
- It covers the work area of one display. It never goes on the primary display.
- It is hidden while a maximized or full-screen window is on that display, and comes back after.
  While hidden it does not draw or read values; it looks at the open windows twice a second.
- It reads only what the widgets on the board need.

## Themes and scenes

Five themes: Tokyo Night (default), Catppuccin, Dracula, Nord, Gruvbox. A theme colours Canvas
only. Choose it on the Canvas page.

Four scenes: Gaming, Developer, Music, Ambient. "Tự đổi cảnh" (on by default) follows the window in
front after 3 seconds: a game gives Gaming, an editor or terminal Developer, a music player Music,
5 minutes without mouse or keyboard Ambient (Music if something plays). A scene you choose yourself
stays until something else comes to the front. A game is a known program, or a full-screen program
that is not a browser, player, editor or other known program (`host/src/canvas/detect.rs`). A game
pad does not count as input, which is why a game is checked first.

## Widgets (28)

- Time: clock, big clock, calendar, world clock (Hà Nội, Tokyo, London, New York), countdown,
  stopwatch, time progress.
- Computer: computer (CPU, RAM, GPU load), CPU/RAM chart, network, disks, top processes (view
  only), this computer, batteries, game FPS.
- Work: to-do, pomodoro (25 minutes, no sound), notes, clipboard.
- Media: now playing, sound wave, large album, volume, photo frame.
- Tools: quick switches (microphone, sound, pause wallpaper, screenshot), launcher, downloads,
  recycle bin (Windows asks before it is emptied).

The clipboard widget shows something only while the clipboard history is on. Texts that look like a
password or a key are left out. It is in no default layout: what it shows is visible to anyone who
sees the display.

Media comes from Windows' media controls, volume from Windows audio. Nothing is sent over the
network.

## Tiles

The board is a grid of 12 columns and 8 rows. Every widget is a tile with a few fixed sizes, and
tiles never overlap. One thing per tile: a large number with a small label. Each scene starts with
6 or 7 tiles.

## Your own tiles

Library > "Của bạn". At most 10, no code:

- "+ Mở app": opens an app, a file or a `.lnk`.
- "+ Web": opens a web address in the browser.
- "+ Chữ": shows the words you type.
- "+ Ảnh": shows a picture.
- "+ Số từ tệp": shows the first line of a text file, large.

Tiles cannot run commands or show web pages inside Canvas.

## Game FPS

Average, highest and lowest frame rate of the game in front, since it started or since the reset
button. It is read from Windows' event tracing; nothing is injected into the game.

- Windows only lets an administrator, or an account that was given the right, start a trace. Press
  "Cấp quyền đo FPS" (on the selected tile of the Canvas page, or on the widget) and agree to
  Windows' administrator prompt. WinApril runs itself that once (`--allow-fps <SID>`, the prompt
  names an unknown publisher because the app is not signed) and:
  - gives the account the right on the `WinApril-Fps` session and on the DXGI and Direct3D 9 event
    sources (`HKLM\SYSTEM\CurrentControlSet\Control\WMI\Security`), keeping who could use them
    before. This should count at once. **Not yet seen on Windows.**
  - adds the account to "Performance Log Users", which counts from the next sign in.
- If Windows still refuses, the widget asks to sign out and in.
- Both rights stay after WinApril is removed.
- The widget and the Canvas page say why there is no number: no full screen game, no permission,
  sign in needed, or Windows would not start the meter.
- DirectX 9 to 12 games are counted. OpenGL and Vulkan games are not.
- The trace runs only while the widget is on the screen and a game is running.

## Editing

On the Canvas page of the control panel. The window grows to about 1280x800 there and the preview is
the same picture as the second display, which changes at once.

- Drag a tile to move it; the tiles in the way take its old place or the nearest free one.
- Drag the round handle of the selected tile, or press a size, to resize.
- The selected tile also has: six colours, opacity, remove, and rename (your own tiles).
- The library on the right adds widgets. "hết chỗ" means the scene is full for that widget.
- Above the preview: scenes, undo, redo, "Tự xếp", "Đặt lại" (this scene) and "Xuất JSON", which
  writes `canvas-layout.json` to the downloads folder.
- Keys: Ctrl+arrows, Delete, Ctrl+Z, Ctrl+Y.

A layout saved before the grid keeps the theme, launcher apps and photo folder and takes the new
default places. The old file is copied to `canvas.v2.json`. Notes and to-do files do not change.

## Files in `%APPDATA%\WinApril`

- `settings.ini`: `canvas`, `canvas_display`.
- `canvas.json`: theme, scenes, tiles, your own tiles, launcher apps and the photo folder. A damaged
  file is renamed to `canvas.damaged.json`.
- `canvas.v2.json`: the layout from before the grid, if there was one.
- `canvas-notes.txt`: the first 6 non-empty lines are shown.
- `canvas-todo.txt`: one item per line, `[ ] open` or `[x] done`; plain text is open.
- `canvas-countdown.txt`: one date per line, `2027-02-06 Tết`. The first date not passed is shown;
  without one, the next New Year.

## Not in this version

Weather, GPU temperature, play queue, Git, Docker and log widgets, blurred cards, per-scene
backgrounds and particles. There is no grid over the whole display while locked: it would take the
clicks meant for the desktop.

## Code

`host/src/canvas/` holds the rules, the editor and what is drawn (tested on Linux).
`host/src/win/canvas/` holds the window, the drawing, the media and volume thread, the machine
readings, the frame counter and the foreground program.
`host/src/ui/canvas.rs` is the panel page with the editor.
