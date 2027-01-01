<!-- glossary: castlist.input-tokens 版 1.5 sha256:b6f087a72dc0（書き出した物。直すのは glossary-server の提案で） -->
## input-tokens {#input-tokens}

[図](#fig-call)のいちばん右の分。1 つの [API リクエスト](#api-request)で、Claude Code が model（Anthropic の API）に送った会話のうち、cache を使わなかった分（cache から読まず、cache にも入れなかった分）のトークン。Claude Code では会話のいちばん後ろの数トークンで、送った量のほとんどは [cache-read](#cache-read) と [cache-write](#cache-write) になる。名に input とあるが、ふつうの言葉の「入力」（送った物の全部）より狭い。送った物の全部は [total input tokens](#total-input-tokens)（input-tokens ＋ cache-read ＋ cache-write）。API の `inputTokens`。

| 語 | 中身 | cache の分 | 同じ物 |
|---|---|---|---|
| input-tokens | cache を使わない分（数トークン） | 含まない | Anthropic の usage の `input_tokens`・castlist の `inputTokens` |
| total input tokens | input-tokens ＋ cache-read ＋ cache-write（送った物の全部） | 含む | Anthropic の `total_input_tokens`。OpenAI の `prompt_tokens`・`input_tokens` と OpenTelemetry の `gen_ai.usage.input_tokens` も cache を含むので、こちらに近い |

別名: inputTokens
