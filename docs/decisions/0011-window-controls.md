# ADR 0011: Mini view, icon next to the clock and taskbar buttons

Date: 2026-12-22. Status: Accepted; checked natively by `scripts/verify_extras.py`.

## Context

The owner asked for the window controls VLC has: a small view, a notification-area icon and buttons
under the taskbar preview. The last two need Windows interfaces that the windowing library does not
offer.

## Decision

- **Mini view** is the same window with other size limits and one row of controls. A second window
  would need its own graphics context or a way to share the video renderer.
- **The icon** has its own thread with a hidden window, because its menu runs a message loop that would
  otherwise stop the player. The thread gets text and enabled states, and sends typed events through a
  bounded queue. Nothing is hidden unless Windows confirmed the icon, and the icon returns when Explorer
  restarts. It is off by default.
- **Taskbar buttons** belong to the player window and Windows reports clicks to it, so that window's
  procedure is extended on its own thread. It only queues the click and asks for a repaint. The COM
  interface is called through its method table, like the folder dialog.
- `raw-window-handle` becomes a direct dependency at the version the windowing library already uses. It
  only supplies the window handle.

## Alternatives

- **A tray crate:** adds dependencies and a second menu system for one icon with five entries.
- **Minimizing or closing to the icon:** surprising by default; clicking the icon is explicit.

## Consequences

- Playback continues without a visible window, so the queue must keep advancing without drawing.
- Linux and macOS need their own implementations; the current stubs show nothing.
- The taskbar preview's appearance is Windows' own and is not captured by the checks.
