# ADR 0019: Prepare playback before the window, and show the picture before the sound device is ready

Date: 2026-12-24. Status: Accepted; behaviour checks passed. Changes the start order of
[ADR 0005](0005-m1-playback-lifecycle.md).

## Context

Opening a video took about 1.2 s from starting the program to the first picture on the reference machine. A timeline
showed three waits that did not depend on each other but ran one after another:

- checking and starting the engine began only after the window existed;
- the saved place was looked up after the graphics were ready, and its answer was read one frame later;
- the engine shows no picture before its sound output is ready, and starting the Windows sound device takes about a third
  of a second.

## Decision

1. The engine worker and the storage worker start before the window is created. The engine file is still checked against its
   expected hash before it is loaded. Messages that arrive before the window exists are collected by the first frame.
2. The saved place of the first file named at launch is looked up at once. Only the first open may use that answer; every
   later open looks its place up again.
3. The first frame hands the file to the engine worker, which holds it back until the graphics are ready.
   The engine thread is at its busiest then, so an open that finds its state locked is tried again for up to a second
   instead of being dropped.
4. When no sound device is open yet, a file is opened with an output that plays nothing. The Windows output starts when the
   first picture is up, and playback begins, picture and sound together, once the device is ready. The next files keep the
   open device.

Limits: a picture that takes longer than 1 s, or a device that takes longer than 3 s, no longer holds playback back. Files
without a video start the device at once. Surround passthrough is agreed with the device itself, so it never uses the stand-in.
While a file waits for the device, only opening another file or stopping interrupts it; other requests follow right after.
The interface shows the file as playing, because the wait is not a pause the person asked for.

## Alternatives

- **Open without a sound track and add it later:** the track choice, effects and visuals would run twice.
- **Start playback with the picture and let the sound join:** the first part of the sound would be missing.
- **Skip the hash check of an unchanged engine file:** saves about 0.1 s, but weakens the check. Not done.

## Consequences

- The first picture stands still for a moment before it moves.
- A failure to start the engine worker now ends the start before a window appears.

## Verification

[verify_opening.py](../../scripts/verify_opening.py) pauses, mutes, seeks and opens another file at several moments of the wait,
plays files without a video or without sound, checks the saved place of a file named at launch, and starts the program with a
file 18 times. All 38 sessions passed on 2026-12-24 ([data](../../verification/opening-2026-12-24.json)). An earlier build
failed to open the file in 3 of 24 starts; that is why step 3 tries again.

Ten runs each, taking turns with VLC 3.0.24 on mains power, 1080p H.264: first picture on screen after 0.37 s (VLC 0.46 s),
closed after 0.13 s (VLC 0.15 s), medians. On battery, with the build before that fix: 0.75 s (0.86 s) and 0.16 s (0.28 s).
