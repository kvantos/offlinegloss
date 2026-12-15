# Contract: MCP tools (additions)

Two tools next to [003's](../../003-home-server/contracts/mcp-tools.md), over stdio and HTTP.
`structuredContent` is the HTTP response ([http-api.md](http-api.md)); errors as in 003.

| Tool | Input | Result |
|---|---|---|
| `check_text` | `{ text, intent?, audience?, profile?, indirect?, ai?: boolean = false, model? }` | `/v1/write/check`; text: the numbered findings and the summary line |
| `suggest_wordings` | `{ text, quote, problem?, audience?, model? }` | `/v1/write/wordings`; text: one wording per line |

- `suggest_wordings` takes the exact words (`quote`) instead of positions, because AI hosts count
  characters badly. Words not in the text: an `invalid_input` error. Several matches: the first.
- `ai: true` adds the model part; without it the answer is instant and needs no model.
- The description of `check_text` tells the host: "Checks the user's own English text and explains
  what could be better. It gives advice for the user to decide on; do not apply it without asking."
- Both `readOnlyHint: true`, `openWorldHint: false`; progress and cancelling as `explain`.
