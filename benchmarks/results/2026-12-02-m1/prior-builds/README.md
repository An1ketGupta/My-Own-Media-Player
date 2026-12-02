# Earlier M1 resource samples

All runs used the same machine, generated video and 12-second/250-ms sampling method as the
[final baseline](../README.md). Raw outputs are retained so slower observations are not discarded.
These are successive development builds, not repeated trials of one release binary.

| Directory | Executable SHA-256 | Difference from final build |
| --- | --- | --- |
| [29c1b2af](29c1b2af/summary.json) | 29c1b2af7daf7fe4c1787ecbec53b53116f505877072bcd74f51cffd59e0f576 | Before closure readability cleanup and final property-generation/unknown-position guard |
| [683846b1](683846b1/summary.json) | 683846b12182de2ed930768217a2017acd79c5c97a473bfc2475e8b6ea6a4bf8 | After readability cleanup, before final property-generation/unknown-position guard |

The final build's exact identity is in [context.json](../context.json). Earlier raw JSON is preserved
as emitted, including the first runner's UTF-8 BOM. No slow sample was excluded to claim a target pass.
