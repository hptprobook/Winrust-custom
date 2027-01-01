# Canvas: widgets on the second display

Off by default. Control panel > Canvas > "Bật Canvas", then choose the display. The default is the
first display that is not primary. With one display nothing is shown.

**Status: not yet run on Windows.** It builds for Windows and the rules are tested on Linux.

## Behaviour

- Canvas is a layered window that is never topmost and never takes the focus. It stays just above
  the desktop window (Explorer's, or rust-explorer's), so every other window is over it. Where
  there is no widget, the mouse goes to what is under it.
- It covers the work area of one display. It never goes on the primary display.
- It is hidden while a maximized or full-screen window is on that display, and comes back after.
  A small window only lies over it. While hidden it does not draw or read values; it looks at the
  open windows twice a second.
- The live wallpaper keeps running under it. Desktop icons under a widget are covered.

## Scenes and widgets

Four scenes: Gaming, Developer, Music, Ambient. Widgets: clock, big clock with a month, computer
(CPU, RAM, system drive), batteries, volume (output, apps, microphone), now playing, large album,
to-do, pomodoro (25 minutes, no sound), notes, WinApril downloads, launcher.

Media comes from Windows' media controls, volume from Windows audio. Nothing is sent over the
network.

## Editing

"Sửa bố cục" on the display or on the Canvas page. Drag to move (16 px grid, centre guides), drag
the corner to resize. The Canvas page adds and removes widgets, orders and hides layers, sets size,
card opacity, corner and colour, undoes and redoes, resets a scene, and exports the layout to
`canvas-layout.json` in the downloads folder. Keys work on the Canvas page: Ctrl+arrows,
Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z, Delete.

## Files in `%APPDATA%\WinApril`

- `settings.ini`: `canvas`, `canvas_display`.
- `canvas.json`: scenes, widgets and launcher apps. A damaged file is renamed to
  `canvas.damaged.json`.
- `canvas-notes.txt`: the first 6 non-empty lines are shown. Open it from the panel or the widget.
- `canvas-todo.txt`: one item per line, `[ ] open` or `[x] done`; plain text is open.

## Not in this version

Frame rate, audio visualiser, play queue, Git, Docker and log widgets, weather; GPU load and
temperature; blurred cards; per-scene backgrounds and particles.

## Code

`host/src/canvas/` holds the rules, the editor and what is drawn (tested on Linux).
`host/src/win/canvas/` holds the window, the drawing and the media/volume thread.
`host/src/ui/canvas.rs` is the panel page.
