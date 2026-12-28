# Contract: MCP tools (additions)

`structuredContent` is the HTTP answer ([http-api.md](http-api.md)); errors as before.

| Tool | Input | Text result |
|---|---|---|
| `text_structure` (new) | `{ text, format? }` | one line per paragraph, as in the CLI |
| `repair_text` (new) | `{ text, format?, refuse? }` | the repaired text, then the counts and the doubtful places |
| `suggest_breaks` (new) | `{ text, format?, paragraphs? }` | one entry per proposal with its reason |
| `check_text` | gains `format?`, `paragraphs?` | findings name their paragraph; the language line for ru and zh |

- All three new tools: `readOnlyHint: true`, `openWorldHint: false`, instant, no model.
- Their descriptions say that they return suggestions and never change a file, and that `format` is
  needed for Org text because a tool call has no file name.
- `list_sections` and `suggest_wordings` gain `format?`.
