# ADR 0015: Playback engine without zvbi, with a full component list

Date: 2026-12-22. Status: Accepted. Replaces the engine build selected in
[ADR 0004](0004-m0-runtime-adapter.md); the adapter design there still applies.

## Context

A license review of the libmpv 0.42.0 archive found that its FFmpeg statically contains zvbi 0.2.46. Four
zvbi files (`packet-830.c`, `packet-830.h`, `pdc.c`, `pdc.h`) are GPL-2-only, which cannot be combined with
FFmpeg's LGPL-3.0 build or this app's GPL-3.0-or-later license. FFmpeg-Builds, which supplies the libraries,
stopped including zvbi in its LGPL and GPL variants on 2026-11-07 for this reason. Version 0.1.0-alpha.1
was published with the older engine.

## Decision

- Use mpv's own CI build `v0.42.0-dev-gaf4a2cd74` (run 50751117642, LGPL variant). Its FFmpeg is configured
  with `--disable-libzvbi`.
- Host the unchanged archive on this project's releases page under the tag `engine-libmpv-gaf4a2cd74`.
  Upstream replaces its development builds, so their addresses do not last. The update check ignores
  tags that are not versions.
- Ask the render API for the `gpu` renderer explicitly. This build would otherwise default to `gpu-next`,
  which the app has not been tested with.
- Use only the engine's WASAPI output (`ao=wasapi`). When a device refused surround passthrough, the engine
  went on to its SDL output. Closing that output can deadlock: `ao_sdl.c` takes SDL's audio lock and then
  waits for a thread that needs it. The whole app froze in tests with this engine. The same source is in
  0.42.0, but no freeze was seen there.
- Require client API 2.7, the version in this build's headers.
- Record every library in the engine, with source, revision and license, in
  [components.json](../../packaging/native/components.json), and ship the license texts in each package.
  [native_licenses.py](../../scripts/native_licenses.py) writes both. Packaging stops if they describe another
  engine version.

## Alternatives

- **Build libmpv in this project:** full control, but a cross-compilation of about 90 libraries to maintain.
- **Wait for the next mpv release:** no date is known, and the current one has the conflict.
- **Remove zvbi from the old DLL:** it is linked in, so this also means building the engine.

## Consequences

- Teletext subtitles in TV recordings are not available.
- The engine is a development build, not a numbered mpv release. Move to the next release that leaves zvbi out.
- The component list comes from the archive's build record and the recipe revision matched to it by its
  FFmpeg options, not from a list inside the DLL. A few entries are headers or tools that leave little or
  no code in the DLL; listing them does no harm.

## Verification required

The playback, subtitle, queue, feature, effect, extras, codec, privacy and package checks, recorded in
[engine change evidence](../../verification/engine-0.42.0-dev.md).
