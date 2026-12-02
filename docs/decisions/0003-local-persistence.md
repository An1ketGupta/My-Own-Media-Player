# ADR 0003: SQLite state and TOML preferences

Date: 2026-12-01. Status: Accepted; implemented in M4 ([ADR 0008](0008-m4-queue-persistence.md)). Old-version upgrade and write-contention tests begin with schema version 2.

## Context

Resume positions, repeated queue entries and saved playlists require transactional updates and reliable identity. Preferences should be compact and recoverable without starting a service. Playback must remain responsive when writes fail or storage is busy.

## Decision

Use SQLite through rusqlite for media references, recent history, resume, saved playlists and the queue draft. A dedicated worker owns the connection. Store preferences through Serde and TOML using validated structures and atomic replacement. Use per-user platform data directories.

Keep schema migrations embedded and versioned. Enable foreign keys explicitly. Use transaction/revision checks for saved/current queue updates. Preserve native file paths without using lossy display text as identity. Detailed SQL and retention rules live in [data model](../data-model.md).

## Alternatives considered

- One JSON/TOML state file for everything: initially simple, but whole-file rewrites and concurrency/recovery become awkward as queues and history grow.
- A database server: adds installation, lifecycle and privacy complexity without a local-player requirement.
- A generic settings store for both playlists and preferences: does not express the relational and migration requirements as clearly.

## Consequences

The project owns migrations, conflict handling, retention and recovery tests. A portable ZIP still writes user state into app-data directories. Multiple running processes can conflict; named-playlist and queue revisions must surface those conflicts. Playback continues with an in-memory queue if persistence is unavailable.

SQLite is not a filesystem watcher or a content identity service. Moving/replacing media requires explicit relink or conservative invalidation. Preferences are independently versioned from the database, and a failed write must not silently erase the previous file.

## Verification required

Test fresh schema creation, constraints, old-version upgrade, future-schema refusal, migration rollback, read-only/corrupt storage, write contention, playlist conflict, native-path round-trip, and history deletion without media deletion. Confirm normal writes do not block UI playback.

## References

[rusqlite](https://docs.rs/rusqlite/latest/rusqlite/), [SQLite foreign keys](https://www.sqlite.org/foreignkeys.html), [Serde](https://docs.rs/serde/latest/serde/), and [persistence specification](../data-model.md).
