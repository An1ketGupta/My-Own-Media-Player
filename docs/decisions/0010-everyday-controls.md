# ADR 0010: Everyday controls, one shared window and global shortcuts

Date: 2026-12-22. Status: Accepted; native checks are recorded in
[everyday features evidence](../../verification/everyday-features.md).

## Context

A comparison with VLC found 17 everyday controls missing, and the owner asked for all of them. Most
are engine settings with a control in the interface. Three needed a new kind of native code: opening
files in a window that is already open, shortcuts that work while another app is in front, and the
Windows folder dialog. The earlier scope deferred several of these.

## Decision

- **Engine settings:** aspect ratio, crop, zoom, audio delay and A–B loop belong to one opened file
  and return to normal for the next. Subtitle appearance and the output device are saved preferences.
  The engine worker compares both with the last value the engine accepted, and sends only
  differences before each file loads. The interface never writes to the engine directly.
- **Shuffle:** the queue keeps a separate play order in which every entry appears once. The visible
  list, the saved queue and the active entry never move.
- **One window:** the first window for a set of saved data owns a local named pipe whose name is a
  hash of the database path. A later launch with files sends their absolute paths and exits. Any
  failure opens a normal window instead. The pipe rejects remote clients, allows one owner, limits
  message size and carries only paths, which are treated like dropped files. A preference turns it off.
- **Global shortcuts:** a dedicated thread owns Windows hotkey registrations and only reports which
  command was pressed. It is off by default because it takes media keys from other players.
- **Shortcuts:** commands, defaults and key chords live in a UI-free module. Only differences from the
  defaults are saved. A chord belongs to one command, so assigning it moves it and says so.
- **Folder dialog:** the COM interface is called through its documented method table inside the engine
  FFI folder, on the existing dialog thread. Folder contents are read on a separate thread with limits
  on depth, entries and results; links are not followed.

## Alternatives

- **A COM binding crate:** adds a large dependency for one dialog.
- **A TCP port or a window message for the handoff:** a port can be reached by other accounts and
  firewalls ask about it; a window message needs a shared window lookup and has weaker access rules.
- **A low-level keyboard hook for global keys:** sees every key typed on the computer.

## Consequences

- The app now has one local inter-process endpoint; [security and privacy](../security-and-privacy.md)
  describes its limits. It still opens no network connection.
- Linux and macOS need their own handoff and global shortcut code; the current stubs do nothing.
- DVD and Blu-ray titles stay out of scope with disc playback. Chapters inside files are supported.
