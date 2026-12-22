# ADR 0013: Interface languages

Date: 2026-12-22. Status: Accepted; checked by unit tests and `scripts/verify_extras.py`. The translations
were written by an AI assistant and have not been reviewed by native speakers.

## Context

The owner asked for interface translations. All text was English and written directly in the code.

## Decision

- **English text is the key.** `tr("Open file")` looks up the text; `tr!("Added {} items", count)` also
  inserts values. Text without a translation stays English, so a gap never hides information.
- **One JSON file for each language** in `locales/`, built into the app and read on first use. Translations
  may reorder values with `{0}` and `{1}`.
- **First languages:** German, Spanish, French and Hindi. The Windows interface language is the default;
  `[ui] language` in the settings file overrides it.
- **Fixed messages are translated where they are shown.** Errors from the engine, storage and lookups stay
  English in code, logs and developer reports.
- **A test keeps the files complete.** It collects marked text, whole sentences and named lists from the
  source and compares them, with their placeholders, to every language file.
- **Developer checks use English** unless they choose a language, whatever Windows uses.

## Alternatives

- **Fluent or gettext:** handle complex plural rules, but add packages and a build step for about 550 short
  texts. Counts use separate texts for one and many, which is enough for these languages.
- **Numbered or symbolic keys:** make the code harder to read and a missing text meaningless.

## Consequences

- Changing an English text also changes its key, and the test then asks for the new text in every file.
- Languages with more plural forms, or written right to left, need more work first.
- The Windows folder and file dialogs use Windows' own language except for their title and filter names.

See [design](../design.md#languages) for behavior.
