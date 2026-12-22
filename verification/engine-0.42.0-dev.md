# Engine change: libmpv 0.42.0-dev-gaf4a2cd74

Local checks for [ADR 0015](../docs/decisions/0015-engine-without-zvbi.md) on 2026-12-22, on the Windows 11
development machine. Program: 0.1.0-alpha.2 before packaging (`hushframe.exe` SHA-256 `0e5303a2…a85d3`,
engine DLL `1e001191…f633`, client API 2.7). The suites ran one after another.

| Check | Result |
| --- | --- |
| Lint, 131 automated tests | Pass; 2 internet tests not run |
| M1 playback, M2 interface, M3 tracks, M4 queue | Pass |
| Everyday controls, effects, extras | Pass |
| M5 privacy | Pass |
| M5 codec matrix, 34 sessions | Pass: every file played in Software and Auto, no dropped frames |
| GitHub build check | Pass, using the hosted engine archive |

## Found on the way

| Finding | Outcome |
| --- | --- |
| The app froze when the sound device refused surround passthrough: once in the effects suite, once in 8 repeats of that step, and in the second run of a denser stress test. Thread stacks showed the engine closing its SDL audio output while SDL's own thread waited for the lock it held. | Fixed by using only the WASAPI output. The stress test then ran 6 times (24 passthrough switches each) without a freeze. The 0.1.0-alpha.1 build did not freeze in 8 repeats of the single step; the stress test was not run on it. |
| The picture check failed once: a new aspect ratio was not visible 0.6 s after changing it while paused. | Not caused by this engine. 0.1.0-alpha.1 needs the same 0.6 to 0.8 s. The check now waits 0.9 s. |
| The M3 menu check failed once: a build without a subtitle key had one menu entry less, so the click landed on another row. | Developer checks now always see the entry. |

Another working copy ran its own test windows on this machine from 19:44 to 20:11, during the first runs of
these suites. The later full run, listed above, did not overlap with it.

## License review

`scripts/native_licenses.py` listed 95 components and 51 Rust crates (inside subrandr), each with its source
revision and license text. No component with GPL-2-only, AGPL or non-commercial terms was found. This was a
review of the license files at each revision, not of every source file, and it is not legal advice.

## Not verified

Sound was not listened to, no surround receiver was available, and only this machine was used.
