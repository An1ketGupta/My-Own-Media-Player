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
  `Hushframe v<version>`. The [security document](../security-and-privacy.md#online-lookups) lists what
  each lookup sends.
- **Subtitles use one key for the app and work without an account.** *(Changed 2026-12-22, see below.)* The
  service allows a few downloads a day without signing in; an account raises the limit. Windows Credential
  Manager stores the account; developer checks never read or write that entry.
- **Downloads never touch media folders.** Covers and subtitles go to the app's data folder and are
  removed with the history, because they show what was played.
- **Checks use no internet.** `--online-test-server` sends every lookup to a port on this computer. It only
  works together with `--verify-interface`, which otherwise allows no lookup at all.

## Change on 2026-12-22: the app's own subtitle key

The first version asked each person for their own API key. The service's documentation says it bans apps that
do so and requires one key per app ([getting started](https://opensubtitles.stoplight.io/docs/opensubtitles-api/e3750fd63a100-getting-started),
[terms for integrators](https://opensubtitles.stoplight.io/docs/opensubtitles-api/f43c0749230b3-terms-of-use-for-integrators)).

- `build.rs` builds the key in from `packaging/opensubtitles-key.txt`, which is not committed. The key names
  the app and can be read from the program, so it is not treated as a secret. Never build in a user name or
  password.
- A free key allows 5 downloads per address in 24 hours without an account. After that the panel asks the
  person to sign in with their own free account, whose limit then applies.
- The panel shows the credit the service requires, with a link.
- Builds without a key, such as those made by other people, leave the menu entry out.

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
