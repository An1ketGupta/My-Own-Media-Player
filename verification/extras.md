# Extras evidence, 2026-12-22

Checks of the features added in [ADR 0011](../docs/decisions/0011-window-controls.md),
[ADR 0012](../docs/decisions/0012-online-lookups.md) and
[ADR 0013](../docs/decisions/0013-interface-languages.md), on the development machine (Windows 11 x64)
with generated fixtures and isolated data directories.

Reproduce with `python scripts/verify_extras.py`, about a minute and a half. It drives the release app and
answers online lookups from a server on the same computer, so it uses no internet and no real account.
Binary SHA-256: `f97be11a206462b535d8a0ddac5188a8b178a6a64de6da0779b9d77e8ca9411f`.

| Feature | What was checked | Result |
| --- | --- | --- |
| Queue search and sorting | Matches, no match, playing a match, sort orders | Pass |
| Close when the queue ends | The app exits by itself after the last item | Pass |
| Mini view | Size, controls and return to the full window | Pass |
| Icon next to the clock | Hiding, showing and menu messages through Windows; its appearance was not inspected | Pass |
| Visuals | Bars, waves and scope measured in captures; sound continues; video is unaffected; the choice is saved | Pass |
| Update checks | Newer version found, no repeat within a day, offline message | Pass |
| Cover art | Covers beside the file and from the lookup, saved for the next time | Pass |
| Online subtitles | Refused sign-in, search, download, download limit, reuse of a downloaded file | Pass |
| Languages | German, Spanish, French and Hindi applied while running and kept after restart; the control row fits at the smallest window size, 640 × 400 | Pass |

A unit test checks that every interface text exists in all four languages with the same placeholders.

## Other checks on the same binary

`verify_m1.py`, `verify_m2.py`, `verify_m3.py`, `verify_m4.py`, `verify_features.py` and
`verify_m5_privacy.py` passed, as did 124 unit tests. Two runs failed first and passed when repeated:

- M4, with M2 and M3 running beside it: the app stalled for over a second and a record came late.
- M2: six frames instead of at most three in three idle seconds. In five separate windows watched for
  14 seconds, four drew nothing between records and one drew six extra frames once. The cause of such a
  burst was not found.

The portable ZIP built from commit 0054e48 passed `verify_m6_package.py --skip-installer`. The installer was
not rebuilt or rerun with these features.

## Real services

Tests that use the internet are run by hand with `cargo test --lib --locked -- --ignored live_`:

| Service | Result |
| --- | --- |
| GitHub | Answers that no versions are published, which is correct |
| MusicBrainz and Cover Art Archive | A cover was found and downloaded. Earlier attempts got "busy" answers from MusicBrainz |
| OpenSubtitles.com | With the project's key and no account (2026-12-22): a search for "Night of the Living Dead 1968" gave 46 results and one download gave 934 timed lines, with 3 downloads left that day. This tests the app's search and download code, not the window. The owner signed in with an account in the app on 2026-12-23 and reported that it works |

## Not verified

- The translations were written by an AI assistant and need review by native speakers.
- The look of the icon next to the clock and of the taskbar preview buttons.
- Languages in the installer: it stays in English.
