<!-- glossary: castlist.input-tokens 版 0.6 sha256:09307f2fd5e2（書き出した物。直すのは OpenMetadata で） -->
## 入力 {#input-tokens}

[図](#fig-call)のいちばん右の分。1 つの [API リクエスト](#api-request)で、席（Claude Code）が model（Anthropic の API）に送った会話のうち、cache を使わなかった分（cache から読まず、cache にも入れなかった分）のトークン。Claude Code では会話のいちばん後ろの数トークンで、送った量のほとんどは [cache 読み](#cache-read) と [cache 書き](#cache-write) になる。ふつうの言葉の「入力」（送った物の全部）より狭い。送った物の全部は [total input tokens](#total-input-tokens)（入力 ＋ cache 読み ＋ cache 書き）。API の `inputTokens`。

| 語 | 中身 | cache の分 | 同じ物 |
|---|---|---|---|
| 入力 | cache を使わない分（数トークン） | 含まない | Anthropic の usage の `input_tokens`・castlist の `inputTokens` |
| total input tokens | 入力 ＋ cache 読み ＋ cache 書き（送った物の全部） | 含む | Anthropic の `total_input_tokens`。OpenAI の `prompt_tokens`・`input_tokens` と OpenTelemetry の `gen_ai.usage.input_tokens` も cache を含むので、こちらに近い |

別名: inputTokens
