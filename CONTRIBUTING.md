# Contributing

Velour is a working Windows media player in public preview. Published builds are on the [releases page](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases), and the [roadmap](docs/roadmap.md) shows what is verified and what is still open. Start with the [README](README.md) and [product scope](docs/product.md).

## Project direction

Use Rust, egui/eframe with the OpenGL glow backend, and libmpv. The first release targets Windows local playback, subtitles, playlists and resume. Design follows [design.md](docs/design.md). Propose scope or architecture changes with their effect on user behavior, dependencies, performance, tests and distribution.

## License and external contributions

Velour is licensed under the [GNU General Public License v3.0 or later](LICENSE), as decided in [ADR 0009](docs/decisions/0009-m6-release-identity.md). Contribute only work that you have the right to share under that license, and name the source and license of anything you did not write. New dependencies must be compatible with it; see [third-party](docs/third-party.md).

## Implementation workflow

1. Select a scoped task from the current milestone and identify its product requirements/test IDs.
2. Read the authoritative behavior and architecture documents; keep assumptions explicit.
3. Implement the smallest complete behavior, including meaningful failure handling and native lifecycle safety.
4. Run checks appropriate to the change. Include manual media/GPU/UI checks when automated tests cannot establish the result.
5. Update behavior docs, implementation status and changelog where necessary. Add a decision record for significant architecture changes.
6. Commit the coherent, checked change and push it immediately, before the next independent increment. Follow [incremental delivery](docs/development.md#repository-and-incremental-delivery) for remote setup, staging, push verification and blocked delivery. Describe the user-visible result and actual verification for review.

The [development guide](docs/development.md) owns prerequisites, dependency bootstrap and actual command definitions. Existing evidence is local to one development machine; report additional fixtures/platforms as unverified until their own checks pass.

## Code conventions

- Follow rustfmt, Clippy and idiomatic Rust naming. Prefer clear module boundaries over a large framework.
- Keep UI, pure state logic, engine FFI, rendering and persistence separate.
- Put unsafe operations in the smallest engine boundary and explain safety invariants.
- Preserve native file paths and return typed errors for recoverable conditions.
- Keep blocking work outside UI painting and native notification callbacks.
- Add tests for meaningful state, parsing, persistence or lifecycle behavior; avoid tests that merely repeat a widget implementation.
- Keep dependencies purposeful and pinned. Record native runtime provenance separately from Cargo dependencies.

## Reviews and defect reports

A review description should explain the concrete behavior changed, relevant requirement IDs, checks actually run, and material limitations. Do not list a proposed test as passed. Include screenshots for visible changes and the environment for graphics or playback issues.

A useful defect report contains the app/engine versions, OS and GPU/driver, reproduction steps, requested versus active decoder, expected/observed result, and a redistributable fixture or its technical metadata. Review diagnostic logs before sharing; do not post private media or personal paths. The project repository is identified in the [development guide](docs/development.md#repository-and-incremental-delivery); report defects with the [issue forms](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/issues/new/choose) and security problems privately as described in [SECURITY.md](SECURITY.md).

## Documentation changes

Use relative links to repository files and direct links to primary technical sources. Keep proposal, implementation and verification statuses distinct. Validate links and code fences; execute self-contained SQL examples against an isolated temporary database when changing schema specifications.

Do not upload releases, change file associations or contact third parties as an incidental part of a contribution. Publication follows the authorized workflow in [releasing](docs/releasing.md).
