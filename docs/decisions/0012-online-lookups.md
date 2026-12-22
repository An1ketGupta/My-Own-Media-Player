# ADR 0012: Online lookups

Date: 2026-12-22. Status: Accepted; checked natively by `scripts/verify_extras.py` against a local
stand-in for the services.

## Context

The owner asked for update checks, album art lookup and online subtitle search. Until now the player had
no network code, and privacy requirement P11 ruled such features out. These need a few small HTTPS
requests, while ordinary playback must stay offline.

## Decision

- **Nothing runs unless asked.** Each lookup starts from a button or a menu entry, or from a setting that
  is off by default. The lookup thread does not exist before the first one.
- **Windows' own HTTP client** (WinHTTP) sends the requests. It uses the system's certificates and proxy
  settings and adds no package. All calls live in `src/engine/ffi/web.rs`.
- **Bounds:** HTTPS only, a size limit for every answer, timeouts, no cookies, no Windows sign-in, and no
  redirect to an unencrypted address. Requests that carry a sign-in follow no redirects.
- **One thread, one bounded queue.** `src/online.rs` turns answers into typed replies; the interface polls
  them. The thread is not joined at exit, so a slow service cannot hold the window open.
- **What services learn:** the request itself, the computer's address and the client name
  `media-player v<version>`. The [security document](../security-and-privacy.md#online-lookups) lists what
  each lookup sends.
- **Subtitles use the person's own account.** OpenSubtitles.com needs an API key for each app and a sign-in
  for downloads. A key inside an open-source app would be public, so people enter their own. Windows
  Credential Manager stores it; developer checks never read or write that entry.
- **Downloads never touch media folders.** Covers and subtitles go to the app's data folder and are
  removed with the history, because they show what was played.
- **Checks use no internet.** `--online-test-server` sends every lookup to a port on this computer. It only
  works together with `--verify-interface`, which otherwise allows no lookup at all.

## Alternatives

- **An HTTP crate:** adds a TLS stack and many packages for a handful of requests.
- **libmpv's own network access:** stays disabled; it would blur the line between playback and lookups.
- **Automatic installation of updates:** needs signed releases and an update service. The app only opens
  the download page.

## Consequences

- P11 now reads "no automatic network access unless a setting turns it on" and is still tested.
- The subtitle requests follow the service's public interface but were only exercised against a local
  stand-in; no real account was used.
- The services can change or refuse requests; every failure is a message, never a playback error.
- Linux and macOS need their own request adapter; the stub reports that the service cannot be reached.
