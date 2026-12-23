# Capsule interface evidence, 2026-12-23

Checks of the interface in [ADR 0016](../docs/decisions/0016-capsule-interface.md) on the development machine
(Windows 11 x64, 125% display scale), with generated media and isolated data directories. Input is injected into
the app by its developer script unless stated otherwise.

The check suites on the release build are pending.

## Layout, looked at in app captures

| Screen | Sizes and states |
| --- | --- |
| Home | Empty, with recent files, 1100 x 700 and 640 x 400; English, German, Spanish, French and Hindi |
| Video | 1100 x 700, 640 x 400, fullscreen, with the queue beside and over it, menus and volume open |
| Music | With cover, with the queue, 640 x 400, maximized, mini view |
| Settings and a file that cannot be opened | 1100 x 700 |
| Interface scale | 150% and 200% through the app's own zoom |

The controls fit at 640 x 400 in all five languages.

## Window without a Windows frame

| Check | Result |
| --- | --- |
| Resize from the right edge, the top edge and the bottom right corner | Pass: Windows enters its own resize loop |
| Double-click on the top strip | Pass: maximizes |
| Drag on the top strip and on the picture | The app asks Windows to move the window, and does not for a drag on the controls. The move itself was **not** seen: Windows only starts it while the real mouse button is down, which these checks do not press |
| Maximize, restore | Pass: the earlier size comes back |
| Window styles that snapping depends on | Present; snapping itself was not tried |

## Thumbnails

Five copies of a ten-minute film that Windows had not seen before got their pictures one after another, about one
second each. Covers of MP3 files are shown too. Unit tests cover a missing file and
that files on other computers are not asked for.

## Not covered

- Moving, snapping and resizing with a real mouse or touch, and more than one monitor.
- Narrator with the new controls. Names are set for all of them, but were not listened to.
- Windows at 200% display scale.
