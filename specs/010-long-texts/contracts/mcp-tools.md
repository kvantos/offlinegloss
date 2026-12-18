# Contract: MCP tools (additions)

Adds to [008's tools](../../008-writing-assistant/contracts/mcp-tools.md). `structuredContent` is the
HTTP response ([http-api.md](http-api.md)); errors as in 003.

| Tool | Input | Result |
|---|---|---|
| `check_text` | gains `only?: string[]`, `sections?: (number \| string)[]`; `text` up to 30,000 characters with `ai: true` | `/v1/write/check`; text: findings, the summary line and the `not run` / `not read` lines |
| `list_sections` (new) | `{ text }` | `/v1/write/sections`; text: one line per section, `N  heading  chars` |

- `list_sections`: `readOnlyHint: true`, `openWorldHint: false`, instant.
- `check_text` reports progress with MCP progress notifications from the `plan` and `progress`
  events (`progress` = requests done, `total` = requests), as `explain` does with its stages.
  Cancelling stops the check before its next model request.
- The description of `check_text` gains: "Long texts take minutes with `ai: true`; use `only` (for
  example `["spelling", "grammar"]`) or `sections` from `list_sections` to make it shorter."
