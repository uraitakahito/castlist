<!-- glossary: castlist.context-window 版 1.2 sha256:14b554651290（書き出した物。直すのは glossary-server の提案で） -->
## context window {#context-window}

model が 1 つのリクエストで扱えるトークンの上限（例: Claude Opus 5.5 は 1,000,000）。送った量（total input tokens）と、そのリクエストで書く output-tokens（考えを含む）を合わせて数える。日本語の文でも訳さずに context window と書く。[total input tokens](#total-input-tokens) が上限を超えるリクエストは、API が断る。cache-read・cache-write の分も上限に数える（Anthropic の [context windows の文書](https://platform.claude.com/docs/en/build-with-claude/context-windows): "Cached prompt prefixes still occupy the context window"）。castlist はこの上限を数えない（器の量として行に入るのは、送った量の total input tokens の最大だけ）。業界の context length・maximum context length は、ふつうこの上限を指す。

別名: maximum context length
