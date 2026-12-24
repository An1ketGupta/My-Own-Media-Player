# ADR 0018: End the process once everything is saved

Date: 2026-12-24. Status: Accepted; closing checks passed. Changes the closing steps of
[ADR 0005](0005-m1-playback-lifecycle.md) for ordinary runs.

## Context

Closing during playback took about half a second until the process was gone. A step-by-step timeline on the reference
machine showed about 0.22 s for freeing the engine's renderer and about 0.16 s for unloading libraries and drivers after
the program's own work was done. None of that keeps anything for the person: Windows reclaims it when a process ends.

## Decision

When the window closes in an ordinary run:

1. Capture progress, and queue the queue and preference saves, as before.
2. Remove the icon next to the clock, which Windows would otherwise keep showing.
3. Join the storage thread, so every queued save is on disk.
4. Write the last log lines and close the log.
5. End the process with `TerminateProcess` on itself. No library exit code runs, so no engine or driver thread can meet
   half-released state.

The engine writes snapshots to disk itself. While one may still be unwritten, closing waits for up to two seconds before
step 2. If a reply is still missing then, closing uses the step-by-step teardown of ADR 0005.

Developer checks (`--verify-session`, `--verify-interface`) always use the step-by-step teardown, so the ownership order
stays tested, and a new engine can still be restarted inside one process.

## Alternatives

- **Hide the window and tear down in the background:** looks as fast, but the process stays and can block a new start or an
  update.
- **`std::process::exit`:** still runs every library's exit code while engine threads are alive.

## Consequences

- Anything that must survive closing has to be saved before step 5. New writers need either the storage thread, a
  temporary file that is renamed when complete, or a check like the one for snapshots.
- A cover or subtitle download that is cut off leaves at most its temporary file, as before: the online thread was never
  waited for.
- Ordinary runs and developer checks close differently, so the package checks, which close the real program, must cover
  saved state.

## Verification

[verify_closing.py](../../scripts/verify_closing.py) closes the real program: during playback, right after snapshot requests,
and at moments from before the engine is ready to normal playback. On 2026-12-24 all 27 closes ended by themselves. The place
in the file was saved at the moment of closing, the queue was kept, the database was intact, and all eight snapshots asked for
within a quarter of a second of closing were saved whole. The slowest close took 0.18 s
([data](../../verification/closing-2026-12-24.json)).

The first version closed step by step while a snapshot was unwritten, which dropped requests the engine had not started on.
Waiting for them needs the engine worker, and somebody to take the engine's frames while nothing is painted.
