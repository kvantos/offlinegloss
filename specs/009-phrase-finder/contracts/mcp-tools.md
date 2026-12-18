# Contract: MCP tool (addition)

One tool next to [003's](../../003-home-server/contracts/mcp-tools.md) and
[008's](../../008-writing-assistant/contracts/mcp-tools.md), over stdio and HTTP.
`structuredContent` is the HTTP response ([http-api.md](http-api.md)); errors as in 003.

| Tool | Input | Result |
|---|---|---|
| `find_phrases` | `{ query, sentence?, kinds?, register?, ai?: boolean = false, model? }` | `/v1/phrase`; text: one line per result, `text — register — meaning`, grouped by kind |

- `ai: true` adds the model part; without it the answer is instant and needs no model.
- Description: "Finds other ways to say a word or an idea in English: synonyms, phrases by purpose,
  and with ai=true phrasings, idioms, phrasal verbs and sayings. Offer the results to the user;
  do not rewrite their text with them without asking."
- `readOnlyHint: true`, `openWorldHint: false`; progress and cancelling as `explain`.
