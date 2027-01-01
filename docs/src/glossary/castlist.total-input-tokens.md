<!-- glossary: castlist.total-input-tokens 版 2.8 sha256:524bc1bb93ea（書き出した物。直すのは glossary-server の提案で） -->
## total input tokens {#total-input-tokens}

1 つの [API リクエスト](#api-request)で、Claude Code が model に送った（model が読んだ）トークンの数。日本語の文でも訳さずに total input tokens と書く（Anthropic の語。prompt caching の文書の `total_input_tokens = cache_read_input_tokens + cache_creation_input_tokens + input_tokens` と、Claude Code の statusline の欄 `context_window.total_input_tokens` と同じ物）。前の名は「文脈の長さ」（英語 context length）。業界の context length はふつう model の上限（下の [context window](#context-window)）を指すので、名を替えた。

- **足す物**: [input-tokens](#input-tokens) ＋ [cache-read](#cache-read) ＋ [cache-write](#cache-write)（5 分と 1 時間の両方）。[下の図](#fig-call)のとおり、3 つは 1 つのリクエストで送った会話の分かれ目で、3 つの和が送った物の全部になる。そのリクエストの [output-tokens](#output-tokens) は入らない（output-tokens は次のリクエストで会話に足され、次のリクエストの total input tokens に入る）。

- **1 つのリクエストの値**: model は前のリクエストの中身を覚えていないので、Claude Code はリクエストを送るたびに、それまでの会話をみな添えて送る。だから会話が進むほど、1 つのリクエストの total input tokens は伸びていく（会話をまとめ直すと縮む）。total input tokens は、そのうちの 1 つのリクエストの量で、いくつかのリクエストの和ではない。
- **行では最大を取る**: トークンの使用量の 1 行（[`PutUsage`](api.md#putusage-トークンの使用量)）は、いくつかのリクエストのまとめ（castlist が受けるのは、同じ UTC の時の内のリクエスト。roster は、時計の 10 分の枠（UTC）ごとに 1 行にまとめる）。まとめる時、トークンの数・額・リクエストの数（`apiRequestCount`）は足すが、total input tokens だけは足さず、いちばん大きかった 1 つのリクエストの値を取る（画面や表では「最大の total input tokens」と書く。英語 Max total input tokens）。同じセッション・同じ時・同じ種類の行が 2 つ以上ある時も、読む側は大きい方を取る。
- **金額とは、じかには比べられない**: 金額はリクエストごとの額の和で、リクエストの額は種類ごとのトークンの数 × 単価で決まる（cache-read は安く、output-tokens は高い）。最大の total input tokens は 1 つのリクエストの値でしかないので、リクエストの数や種類の割合が違えば、同じ最大の total input tokens でも金額は大きく違う。

| どこ | 名 |
|---|---|
| API（`PutUsage`・`ListUsage` の行） | `peakTotalInputTokens`（行の中の最大。3.0.0 から。前の名は `maxContext`） |
| DB（表 `usage`） | `peak_total_input_tokens`（3.0.0 の移行 0004 から。前の名は `max_context`） |
| API・DB の段ごとの数 | `buckets`（total input tokens を 25,000 トークンの幅で段に分け、段ごとの [API リクエスト](#api-request)の数と額を数えた物） |
| [heptascope](https://uraitakahito.github.io/heptascope/) の画面 | 項目「最大の total input tokens」（英語 Max total input tokens。この値を出す） |

数えるのは送り手で、castlist は受けた値をそのまま残す（roster は、Claude Code の会話の記録から、1 つのリクエストごとに input-tokens ＋ cache-read ＋ cache-write（5 分・1 時間）を足して数える）。記録にメッセージとして残らないリクエストは数えない（下の「[API リクエスト](#api-request)」の「数えるのは、記録にメッセージとして残った物」）。

別名: context length・maxContext・文脈の長さ
