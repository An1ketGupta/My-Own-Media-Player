# ADR 0016: Capsule interface, own window frame and Windows thumbnails

Date: 2026-12-23. Status: Accepted. Replaces the native title bar and menu row chosen in
[ADR 0006](0006-m2-interface.md); the rest of that record still applies.

## Context

The owner did not like the look of the first interface and chose the "Capsule" concept from four proposals: the
picture fills the window, and the controls float over it in rounded bars. A native title bar and a menu row do
not fit that layout, and its home screen shows pictures of recent files.

## Decision

- Create the window without a Windows frame. The app draws minimize, maximize and close, moves the window when
  the picture or the top strip is dragged, and starts resizing within 6 points of an edge. Windows still does the
  moving and resizing itself, through the windowing library, and the window keeps the styles that snapping needs.
- Put the six menus and Settings behind one menu button. F10 and the Alt+letter shortcuts stay.
- Show volume, tracks and less used controls in popups, so the control row has no words and fits 640 points in
  every language.
- Read Segoe UI from the Windows installation at startup. Nothing is bundled; without it the built-in font is used.
- Ask Windows for thumbnails of recent and queued files (`IShellItemImageFactory`), on a thread of its own with a
  bounded request queue. Up to 200 pictures are kept in memory. Files on other computers are skipped, so showing
  a list never contacts one.

## Alternatives

- **Keep the native title bar:** simpler and fully native, but it breaks the chosen layout.
- **Extend the client area into the native frame:** keeps the snap menu of the maximize button, but needs more
  window-procedure code beside the windowing library's own.
- **Make thumbnails with the playback engine:** a second engine instance for each file, against the one-engine
  rule, and slower than the pictures Windows already has.

## Consequences

- Windows 11 does not show its snap layouts when pointing at the maximize button. Win+Z, Win+arrow keys and dragging
  to an edge do not use that button.
- The windowing library sizes a maximized frameless window to the screen without the taskbar, also in fullscreen, and
  a fullscreen one from the second row of pixels. The app's window hook corrects both: fullscreen covers the whole
  screen, and a maximized window leaves two rows free where a taskbar hides itself, as other frameless apps do.
- Windows runs its installed thumbnail handlers inside the app to make a picture, as every app that shows Explorer
  thumbnails does. Windows may add the result to its own thumbnail cache; the app stores nothing.
- A thumbnail request cannot be cancelled. Closing the app does not wait for it.

## Verification required

The interface, track, queue, feature, effect, extras and privacy checks, and window handling with a real mouse,
recorded in [capsule interface evidence](../../verification/capsule-interface.md).
