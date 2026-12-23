# Built-in font notices

On Windows, proportional text uses the computer's own Segoe UI (`segoeui.ttf`, `seguisb.ttf`), read at startup and
not redistributed. The built-in fonts below are the fallback, and remain embedded.

M2 uses the built-in fonts from the resolved `epaint_default_fonts` 0.38.0 crate:

- Ubuntu Light: proportional UI text; [Ubuntu Font Licence](UFL.txt).
- Hack Regular: monospace diagnostics; [Hack/Bitstream/DejaVu notices](Hack-Regular.txt).
- egui's small built-in private-use logo subset: [MIT notice](emoji-icon-font-mit-license.txt).

These texts were copied unchanged from the resolved crate's `fonts/` directory. The fonts are
embedded by egui's default-font feature; no additional font binary was copied into this repository.
The monochrome emoji font feature is not enabled. Eframe system-font fallback remains enabled;
system fonts are discovered on the user's machine and are not redistributed by this project.
All interface icons are application-authored vector geometry in
[ui.rs](../../src/ui.rs), with text tooltips and accessible names.

This records the selected UI assets. It does not complete the M6 dependency/redistribution review.
