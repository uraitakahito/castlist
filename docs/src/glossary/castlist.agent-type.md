<!-- glossary: castlist.agent-type 版 1.2 sha256:05d135d60ac0（書き出した物。直すのは glossary-server の提案で） -->
## agent type {#agent-type}

Claude Code が subagent（Claude Code が自分の session の中で起こす子の agent。Agent tool や skill から起こす）の種類に付ける名。例: `Explore`・`general-purpose`・`fork`。Claude Code は hooks の入力の `agent_type` と、subagent の会話の記録の隣の `*.meta.json` の `agentType` にこの名を書く。英語の名のまま、日本語の文でも訳さずに agent type と書く（前の名は「手伝いの種類」）。

- **castlist の欄 `agent`**: トークンの使用量の行の `agent` は、その行の [API リクエスト](#api-request)を送った subagent の agent type。Claude Code の本体の会話（main）の行と、Codex CLI の会話の行には `agent` が無い（使用量の frame は `main` と出す。`main` は Claude Code の名でなく、castlist が使用量の frame（`GetUsageFrame`）で付ける名。heptascope はその値をそのまま出す）。
- **呼んだ名を添えた値**: roster は、agent type が `general-purpose` で、呼びに名がある subagent（`*.meta.json` の `name`）の行を、`general-purpose:` の後に名を続けた値で送る（名の末の `-2` などの番号は落とす。例 `general-purpose:code-review` は /code-review の助手）。castlist は、この形の値の解説を `:` の前の種類（`general-purpose`）から引く（castlist 6.3.0 から）。
- **種類ごとの意味**: roster の docs のページ [agent type](https://uraitakahito.github.io/roster/agents/) に、種類ごとの説明がある。
- **1 つずつの子は subagent**: agent type は種類の名。動いてリクエストを送る 1 つずつの子は subagent と呼ぶ（これも訳さない）。

| 語 | 英語 | 指す物 |
|---|---|---|
| agent type | agent type | subagent の種類の名（`Explore` など）。castlist の欄 `agent` |
| subagent | subagent | Claude Code が起こす子の agent 1 つ |
| main | main | Claude Code の本体の会話（subagent でない回）と、Codex CLI の会話 |

別名: agentType・agent_type・subagent type・手伝いの種類
