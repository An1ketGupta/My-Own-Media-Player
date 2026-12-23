# ADR 0017: The product is called Velour

Date: 2026-12-24. Status: Accepted. Replaces the name and identity chosen in
[ADR 0009](0009-m6-release-identity.md); its license, packaging and installer policy still apply.

## Context

The owner did not find the name Hushframe convincing and chose Velour before recording a launch video. Velour is
a fabric used for cinema curtains. One preview, 0.1.0-alpha.1, was published as Hushframe; its files were withdrawn
the same day, but people who installed it, and testers of later builds, have data and an installation under that name.

Web searches and the winget catalog on 2026-12-24 showed no media player called Velour. A similar word, VELOR, has a
pending US software trademark application. This was not a legal trademark search, and web domains were not checked.

## Decision

- The product is **Velour** and the executable `velour.exe`. The window title, app ID, publisher text, installer,
  per-user folders, snapshot folder, saved OpenSubtitles account and client name use it. The library crate stays
  `media_player`, and the repository keeps its address.
- An ordinary start renames the `Hushframe` data folders to `Velour`, the local one first, when no `Velour` folder
  exists. Renaming a folder is one step, so data is never half moved and no second copy of the history stays behind.
- If Windows refuses, usually because Hushframe is open, Velour uses the `Hushframe` folder for that run and tries again
  at the next start. Developer runs never move it.
- The saved OpenSubtitles account is stored under the new name when it is first read, and the old entry is removed.
- Setup offers to remove an installed Hushframe, ticked by default and also in silent installs. It keeps saved data and
  leaves an open Hushframe untouched.
- Snapshots already in Pictures\Hushframe stay there. They are the person's own pictures.
- The icon is a curtain drawn aside from a play mark, in theatre red, chosen by the owner from five drawn options in three
  color sets. It is still application-owned geometry from [make_icon.py](../../scripts/make_icon.py). Sizes below 32 pixels
  have fewer folds and a larger play mark.
- The interface accent is rose, a light tone of the curtain, instead of blue. The curtain's own red is too dark to read on
  the panels (2.6:1; rose has 7.7:1). Errors are amber, because their earlier pale red would look like the accent. The
  dark backgrounds are unchanged. Values are in [design](../design.md#design-tokens).

## Alternatives

- **Copy the data:** leaves a second watch history on disk that clearing the history would not reach.
- **Keep the old folder names:** no move, but the uninstaller, the documentation and the folders would disagree with
  the product name for good.
- **Install over Hushframe in its own folder:** keeps one uninstall entry, but under the old name and folder.

## Consequences

- After the move, starting an old Hushframe build shows it empty. Velour ignores what it saves from then on.
- A file type set to open with `hushframe.exe` must be set again.
- Older evidence, checksums and changelog entries keep the name they were recorded with.

## Verification required

Unit tests for moving, a folder in use and a later start of the old app; the installer's removal step; and the silent
upgrade from a Hushframe installer to a Velour one. Results are in [M6 evidence](../../verification/m6/README.md#renamed-to-velour-2026-12-24).
