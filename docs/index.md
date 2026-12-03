# Documentation index

Status: M0 and M1 complete locally, updated 2026-12-02. See [M1 evidence](../verification/m1/README.md). M2, M3 and M4 are implemented with local automated evidence ([M2](../verification/m2/README.md), [M3](../verification/m3/README.md), [M4](../verification/m4/README.md)); their manual gates and later product/release gates remain pending.

## How to read this set

| Document | Authority |
| --- | --- |
| [Product](product.md) | Goals, release scope, requirement IDs, acceptance criteria |
| [Design](design.md) | Visual tokens, screens, accessibility, user interactions |
| [Architecture](architecture.md) | Components, ownership, thread model, integration contracts |
| [Playback](playback.md) | Runtime behavior, transitions, track/seek/resume rules |
| [Compatibility](compatibility.md) | Platform/media targets and evidence of verified support |
| [Performance](performance.md) | Proposed budgets and measurement protocol |
| [Testing](testing.md) | Test coverage, fixtures, evidence, and release gates |
| [Roadmap](roadmap.md) | Milestones, dependencies, status, and completion gates |
| [Development](development.md) | Repository, incremental commit/push workflow, prerequisites, setup and commands |
| [Data model](data-model.md) | Persistence schema, preferences, identity and migration rules |
| [Releasing](releasing.md) | Packaging, provenance, versioning, upgrades, release checks |
| [Release notes draft](release-notes-draft.md) | Unpublished first-preview notes; filled in at release |
| [Third-party](third-party.md) | Dependencies, licensing decisions, notices and provenance |
| [Security and privacy](security-and-privacy.md) | Local data, untrusted media, loading and logging boundaries |
| [References](references.md) | Primary technical sources and version caveats |
| [Decision records](decisions/README.md) | Reasons for major architectural choices |

Repository-level guides: [README](../README.md), [contributing](../CONTRIBUTING.md), [agent instructions](../AGENTS.md), [task prompt](../prompt.md), and [changelog](../CHANGELOG.md).

## Status vocabulary

- **Agreed:** explicitly selected in the project discussion: Windows first, Rust, egui/eframe, libmpv, open-source distribution, local playback/subtitles/playlists/resume, and design delegated to implementation.
- **Implementation default:** a documented engineering choice that may change with evidence: SQLite, TOML, initial Windows x64 validation, UI dimensions, and queue limits.
- **Target:** desired behavior or measurable budget; not an achieved result.
- **Verified:** a claim backed by a recorded build, fixture, environment, and result. The M0/M1 evidence records define the current verified subset.
- **Deferred:** outside the first-release scope.

If two documents appear to disagree, use the authority table to locate the relevant requirement, then correct both references. A decision record explains why a decision exists; the current behavior specification defines its operational details.

## Decisions that remain open

| Decision | Current position | Resolve by |
| --- | --- | --- |
| Product name and release identity | Resolved: Hushframe, `hushframe.exe`, per-user `Hushframe` data directories ([ADR 0009](decisions/0009-m6-release-identity.md)) | Resolved M6 |
| Native libmpv source and exact versions | Upstream 0.42.0 x64 LGPL archive acquired, hashed and bundled with notices and the embedded FFmpeg configure line; a per-library native version list is still open | Before a public release |
| Rust binding implementation | Isolated dynamic adapter and worker/render protocol verified locally; ADRs 0004/0005 | Resolved M0/M1 |
| Exact Rust toolchain and minimum Rust version | Named 1.99.1 installed; locked direct/transitive build verified locally | Resolved M0 |
| Hardware reference machines | Initial Windows machine measured in M1; additional vendors/configurations remain M5 work | M1/M5 |
| Project license | Resolved: GPL-3.0-or-later selected by the owner ([LICENSE](../LICENSE), [ADR 0009](decisions/0009-m6-release-identity.md)) | Resolved M6 |
| Windows versions certified for release | Start validation on Windows 11 x64; expand only with evidence | M5 |
| Signing and publication identities | Unassigned; packages are unsigned and nothing is uploaded | Before a public release |

These items do not prevent implementation planning. Resolve them at the specified milestone without representing an unmade decision as completed.
