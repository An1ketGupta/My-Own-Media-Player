# Security and privacy boundaries

Status: first-release implementation requirements. The local [privacy check](../verification/m5/README.md) passes; no broader application security test has run.

M1 implements app-owned config/script/input defaults, disables implicit file autoloading and
external references, validates local paths on the worker and uses typed native command arguments.
Unit/native playback checks cover this setup, not a complete security or offline-network audit.
No network-isolation or parser-sandbox claim follows from these defaults.

## Product data

The player works locally without an account, telemetry, advertising, cloud sync or automatic crash uploads. Preferences, paths, history and playlists remain in per-user application-data directories. There is no application HTTP server or plugin execution interface in the first release. The only inter-process endpoint is a local named pipe that receives file paths from later launches of the app: it rejects remote clients, grants other accounts no write access, limits message size, and treats the paths like dropped files ([ADR 0010](decisions/0010-everyday-controls.md)).

Global shortcuts are off by default. When on, Windows reports only the registered key combinations; the app does not observe other typing.

The program does not modify media or subtitle source files. Remove from queue, delete playlist and clear history operate on app state only. User-requested playlist export writes a new local file through an explicit save flow. Pictures of recent and queued files are made by Windows, which may keep them in its own thumbnail cache; the app keeps them in memory only and does not ask for files on other computers.

History and resume default to enabled. Provide clear history, disable history, clear queue, delete playlist and clear logs as distinct actions. Saved/current playlists and bookmarks still contain paths when history is disabled; explain this in settings. The [data model](data-model.md) owns exact retention and deletion semantics.

## Online lookups

Ordinary playback makes no network request. These lookups run only when the person asks for them, or when their setting is on; all such settings are off by default ([ADR 0012](decisions/0012-online-lookups.md)).

| Lookup | Service | What is sent |
|---|---|---|
| Update check | GitHub | A request for the project's list of releases |
| Subtitles | OpenSubtitles.com | Velour's API key; the title and languages typed in the panel and a fingerprint of the video (its size and a checksum of its first and last 64 KB); for a download also the chosen subtitle and, after signing in, the account's sign-in |
| Cover art | MusicBrainz, then the Cover Art Archive and the Internet Archive, which stores its pictures | Artist and album name, or the title without an album, then the matching album's identifier |

Every service also sees the computer's address and the client name `Velour v<version>`. Answers are untrusted: they are size-limited, parsed as data and shown as text. The app opens only its own fixed download page, never an address from an answer. Cover pictures must be JPEG or PNG of at most 8 MB; the playback engine decodes them like any other cover.

Subtitles need no account for a few downloads a day. After signing in, the OpenSubtitles user name and password are stored in Windows Credential Manager under "Velour: OpenSubtitles.com", never in settings, the database or logs. "Forget account" removes them, also from the entry used under the app's earlier name, Hushframe. The sign-in the service returns stays in memory. Download links come from the service: they must use HTTPS, are requested without the key or sign-in, and are limited to 5 MB.

## Trust boundaries

Treat media, subtitles, metadata, embedded fonts and playlist text as untrusted inputs to parsers and native libraries. Rust memory safety does not eliminate defects in libmpv, FFmpeg, libass or graphics drivers. The initial in-process architecture provides no OS sandbox or crash isolation.

Use audited, pinned engine builds and a tested update procedure. Bound application-controlled playlist parsing and sidecar discovery according to [playback](playback.md). Escape metadata as text, truncate unreasonable display strings, and do not interpret titles or subtitle content as executable markup or shell commands.

## Native loading and engine configuration

Resolve libmpv and its dependent DLLs from explicit, app-controlled locations. Do not search an arbitrary current directory or globally change PATH. Retain the native library until all handles and callbacks have ceased. Validate architecture/API compatibility before normal playback.

Use an application-owned engine configuration. Disable implicit user mpv configuration and script loading, internet extraction helpers, engine-owned default input bindings and unexpected external commands. Select exact supported options using the pinned engine version. User advanced-config import is deferred.

The first-release UI and playlist parser accept local paths, not network URLs. Reject unexpected protocols and nested playlists. An imported playlist cannot open paths on a network share other than its own ([playback](playback.md#queue-and-saved-playlists)). Review and constrain engine protocol/redirect/network behavior for local inputs using supported build/runtime controls; containers can reference external resources. Offline verification must inspect actual engine traffic. Do not advertise a network-isolated sandbox solely because the URL entry field is absent.

## Logs and diagnostics

Normal diagnostics exclude full paths, media/subtitle content and raw configuration dumps. Use basename or opaque media ID, error categories, versions and sanitized engine messages. Raw engine logging may expose user paths and must be filtered or opt-in. Keep bounded local rotation as specified in [development](development.md).

A diagnostics export is explicit and reviewable; it may include OS/GPU/driver/engine version information needed for debugging. No export sends data remotely by itself. Crash dumps can contain personal information and are not included in an ordinary diagnostic bundle by default.

## Persistence and recovery

Use parameterized SQL, validated configuration values and atomic settings replacement. A broken/future-schema database is preserved. Tests and recovery tools must operate only on explicitly resolved app data or isolated temporary directories. Never infer that clearing application data authorizes deleting media folders.

Protect release signing credentials outside the source tree and native bundles. Avoid requesting administrator rights for normal playback or per-user installation. If an installer gains an optional privileged operation later, document its exact purpose and keep it separate from playback.

## Reporting and response

Report problems privately through GitHub, as described in [SECURITY.md](../SECURITY.md). Private vulnerability reporting was turned on for the repository on 2026-12-22. Keep vulnerability details and private media out of public examples. Track affected app/native versions, reproduce on controlled fixtures, update dependencies or code, and verify the fix with the relevant tests.
