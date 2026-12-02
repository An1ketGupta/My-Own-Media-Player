# Implementation task prompt

This is a reusable task brief for a coding session. [AGENTS.md](AGENTS.md) contains persistent repository instructions; the linked specification documents remain the source of product and technical requirements. This prompt does not override them or grant publication authority.

## Project context

Build MediaPlayer, a Windows-first open-source desktop media player with future Linux/macOS support. Use Rust, egui/eframe, the glow OpenGL backend and libmpv. The first release includes local video/audio, subtitles, audio-track selection, editable/saved playlists, and resume playback. Use SQLite/rusqlite for state, Serde/TOML for settings, and local structured diagnostics.

M0 and M1 passed locally, including actual local video/audio, OpenGL rendering, transport/replacement, software/Auto evaluation and orderly shutdown. Read [M1 evidence](verification/m1/README.md) and the roadmap before assuming further product/release features have passed.

## Required reading

Read [product](docs/product.md), [architecture](docs/architecture.md), [roadmap](docs/roadmap.md), and [development](docs/development.md). Read [design](docs/design.md) for UI tasks, [playback](docs/playback.md) for engine/controller behavior, [data model](docs/data-model.md) for state, and [testing](docs/testing.md) for evidence requirements. Relevant decision records are indexed in [decisions](docs/decisions/README.md).

## Task brief to complete before implementation

Record these fields in the session or change description:

| Field | Content |
| --- | --- |
| Milestone and objective | One concrete outcome from the current roadmap milestone |
| Requirements | Relevant Pxx requirements and Txx checks |
| Scope | Modules and user-visible behavior covered |
| Acceptance criteria | Observable conditions that make this task complete |
| Constraints | Native versions, thread ownership, media fixtures and platform assumptions |
| Verification | Runnable automated checks and required desktop/hardware observations |

## Working rules

1. Inspect existing work and preserve unrelated changes.
2. Complete authorized local implementation and verification without repeatedly asking about routine engineering choices.
3. Keep unsafe native integration isolated; document callback, pointer, handle, library and GL-context lifetimes.
4. Keep painting responsive and avoid blocking native or storage calls on the UI thread.
5. Use generation-aware state and handle stale events, failures and shutdown as part of the feature.
6. Preserve source media and native path identity. Bound queues, parsing, caches and background work.
7. Follow the visual specification; keep technical implementation details out of ordinary product copy.
8. Update the authoritative documentation and roadmap when behavior or status changes.
9. Report actual results and limitations. Do not convert a missing native runtime or untested GPU path into a passing test.
10. Commit and push each coherent, checked increment before starting the next independent increment, following [incremental delivery](docs/development.md#repository-and-incremental-delivery) and the standing authorization in AGENTS.md. Report blockers and unpushed commits explicitly.
11. Publish releases, upload release artifacts, sign, send messages or change system-level associations only when that action is authorized.

## Suggested first task

Implement M2's core product interface using the existing M1 worker/render bridge. Follow the design specification, add file selection and complete transport/focus/fullscreen behavior, then verify keyboard and display scaling on the real desktop. Preserve M1's generation filtering, callback lifetimes and idle behavior. This prompt does not claim M2 is complete or authorize publication.

## Completion report

Explain what now works, which files/decisions changed, which commands and manual checks ran, what they establish, and what remains unverified. Include commit IDs, branch and push results. Keep any permission-dependent publication step separate from completed local work.
