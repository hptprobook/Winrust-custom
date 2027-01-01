# Canvas: widgets on the second display

Off by default. Control panel > Canvas > "Bật Canvas", then choose the display. The default is the
first display that is not primary. With one display nothing is shown.

**Status: not yet run on Windows.** It builds for Windows and the rules are tested on Linux.

## Behaviour

- Canvas is a layered window that is never topmost. While locked it never takes the keyboard. While
  you edit on the display it does (search box, arrows), and locking gives it back.
- It stays just above the desktop window (Explorer's, or rust-explorer's), so every other window is
  over it. Where there is no widget, the mouse goes to what is under it.
- It covers the work area of one display. It never goes on the primary display.
- It is hidden while a maximized or full-screen window is on that display, and comes back after.
  While hidden it does not draw or read values; it looks at the open windows twice a second.
- It reads only what the widgets on the board need.

## Themes and scenes

Five themes: Tokyo Night (default), Catppuccin, Dracula, Nord, Gruvbox. A theme colours Canvas
only. Change it with the dots on the display or on the Canvas page.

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

## Game FPS

Average, highest and lowest frame rate of the game in front, since it started or since the reset
button. It is read from Windows' event tracing; nothing is injected into the game.

- Windows only lets members of "Performance Log Users" (or an administrator) start a trace. The
  widget then says so and copies the command. Run it in PowerShell as administrator, then sign out
  and in:
  `Add-LocalGroupMember -SID S-1-5-32-559 -Member $env:USERNAME`
- DirectX 9 to 12 games are counted. OpenGL and Vulkan games are not.
- The trace runs only while the widget is on the screen and a game is running.

## Editing

"Sửa bố cục" on the display or on the Canvas page.

- On the display: drag to move (8 px grid, centre guides), drag the corner to resize. The selected
  widget has a toolbar: size S/M/L, six colours, card opacity, delete. The row at the top has undo,
  redo, the widget gallery (type to search), auto-arrange and done.
- Keys on the display: arrows, Delete, Esc, Ctrl+Z, Ctrl+Y.
- The Canvas page also orders and hides layers, sets size and corner freely, resets a scene and
  exports the layout to `canvas-layout.json` in the downloads folder.

A layout saved by an older version keeps its widgets and places; only the colours change. Reset a
scene to get its new default layout.

## Files in `%APPDATA%\WinApril`

- `settings.ini`: `canvas`, `canvas_display`.
- `canvas.json`: theme, scenes, widgets, launcher apps and the photo folder. A damaged file is
  renamed to `canvas.damaged.json`.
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
`host/src/ui/canvas.rs` is the panel page.
