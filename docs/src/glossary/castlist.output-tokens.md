<!-- glossary: castlist.output-tokens 版 1.2 sha256:8ba6e0a97a11（書き出した物。直すのは OpenMetadata で） -->
## 出力 {#output-tokens}

[図](#fig-call)の下の分。1 つの API リクエストで、model が書いてレスポンスで返したトークン（考え・人への字・Claude Code に頼む命令）。考えの分も入る（考えの字は、会話の記録に残らないことがある）。単価がいちばん高い。total input tokens には入らない（ふつうは次のリクエストで会話に足され、次のリクエストの cache 書きになる）。API の `outputTokens`。

別名: outputTokens
