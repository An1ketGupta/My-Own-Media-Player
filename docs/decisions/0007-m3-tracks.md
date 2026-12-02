# ADR 0007: M3 track and subtitle ownership

Date: 2026-12-02. Status: Accepted; local native checks are recorded in
[M3 evidence](../../verification/m3/README.md). PGS, attached-font and audible audio-track
confirmation remain pending.

## Context

M3 adds audio/subtitle selection, external subtitles, subtitle timing and session track
preferences. libmpv already parses tracks, selects defaults and renders text/bitmap subtitles
through libass. The application owns user intent, generation filtering and product policy.
The engine is configured with `autoload-files=no`, so libmpv discovers no external files itself.

## Decision

Keep track IDs opaque. The worker reads `track-list` after FILE_LOADED, after each track command
reply and when the sampled track count changes; the snapshot carries at most 512 confirmed tracks
of the active generation. Selection commands are admitted only for an observed ID of the same kind
in Ready, coalesce per generation and kind, and report a concise warning when an ID is unknown.

Before each load the worker sets `aid=auto`, `sid=auto|no` from the subtitle mode, validated
`alang`/`slang` lists and `sub-delay=0`. Language entries are short ASCII codes, so they cannot
inject list separators or option syntax. Always mode selects the best subtitle after load only
when the engine chose none and no explicit/sidecar subtitle was selected.

Same-basename sidecars are discovered on the worker from at most 200 directory entries of the
media directory, never recursively. Explicit subtitles and sidecars are retained with their
generation and attached with `sub-add` only after that generation's FILE_LOADED. A superseded load
therefore cannot receive them. Sidecars carry a display title and parsed language suffix;
selection follows [playback](../playback.md#track-and-subtitle-policy). Paths are passed as
command arguments, never through a shell or path-list option.

Subtitle delay is an absolute, clamped 0.1-second value requested by the UI and confirmed by
sampling `sub-delay`; it resets on open and stop. Track preferences are session state in M3;
persistence belongs to M4's settings contract.

## Alternatives and consequences

Setting `sub-files` before load was tried. libmpv loaded the files but titled them by suffix only,
dropped the language and selected none, so post-load `sub-add` with explicit metadata was kept.
Polling the full track list every progress sample was rejected; the count check plus
reply-triggered refresh keeps idle work bounded.

Engine-confirmed selection and app-owned framebuffer captures establish switching, rendering and
delay direction for generated fixtures. They do not certify every codec, font fallback or audible
output; those checks stay in [compatibility](../compatibility.md) and the M3 evidence record.
