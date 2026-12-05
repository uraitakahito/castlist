# 用語集

castlist の API とデータに出る語の意味。

<a id="文脈の長さ"></a>
<a id="context-length"></a>

## total input tokens {#total-input-tokens}

1 つの [API リクエスト](#api-request)で、席（Claude Code）が model に送った（model が読んだ）トークンの数。日本語の文でも訳さずに total input tokens と書く（Anthropic の語。prompt caching の文書の `total_input_tokens = cache_read_input_tokens + cache_creation_input_tokens + input_tokens` と、Claude Code の statusline の欄 `context_window.total_input_tokens` と同じ物）。前の名は「文脈の長さ」（英語 context length）。業界の context length はふつう model の上限（下の [context window](#context-window)）を指すので、名を替えた。

- **足す物**: [入力](#input-tokens) ＋ [cache 読み](#cache-read) ＋ [cache 書き](#cache-write)（5 分と 1 時間の両方）。下の図のとおり、3 つは 1 つのリクエストで送った会話の分かれ目で、3 つの和が送った物の全部になる。そのリクエストの[出力](#output-tokens)は入らない（出力は次のリクエストで会話に足され、次のリクエストの total input tokens に入る）。

<figure id="fig-call">
<svg viewBox="0 0 760 252" width="100%" role="img" aria-label="1 つの API リクエストで席が送る会話の内訳（cache 読み・cache 書き・入力）と、レスポンスで返る出力" style="max-width:760px">
<defs><marker id="fig-call-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0,0L10,5L0,10z" fill="var(--fg)"/></marker></defs>
<g font-size="13" fill="var(--fg)">
<text x="10" y="24">席（Claude Code）がリクエストで送る会話（送るたびに、頭からみな）</text>
<rect x="10" y="36" width="440" height="44" fill="none" stroke="var(--fg)" stroke-width="1.5"/>
<text x="230" y="56" text-anchor="middle">cache 読み</text>
<text x="230" y="73" text-anchor="middle" font-size="12">前のリクエストまでに送り、cache にある分</text>
<rect x="450" y="36" width="190" height="44" fill="none" stroke="var(--links)" stroke-width="2.5"/>
<text x="545" y="56" text-anchor="middle">cache 書き</text>
<text x="545" y="73" text-anchor="middle" font-size="12">新しく足した分</text>
<rect x="640" y="36" width="60" height="44" fill="none" stroke="var(--fg)" stroke-width="2"/>
<text x="670" y="63" text-anchor="middle">入力</text>
<text x="10" y="102" font-size="12">例: 73,000</text>
<text x="450" y="102" font-size="12">3,000</text>
<text x="640" y="102" font-size="12">2</text>
<path d="M10,112 L10,120 L700,120 L700,112" fill="none" stroke="var(--fg)" stroke-opacity="0.6" stroke-width="1.5"/>
<text x="355" y="140" text-anchor="middle">3 つの和 ＝ total input tokens（例: 76,002。幅は数に比べていない）</text>
<line x1="705" y1="58" x2="738" y2="58" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-call-arrow)"/>
<text x="745" y="50" text-anchor="end" font-size="12">model</text>
<rect x="450" y="168" width="190" height="44" fill="none" stroke="var(--fg)" stroke-width="2" stroke-dasharray="5 3"/>
<text x="545" y="188" text-anchor="middle">出力（レスポンスで返る分）</text>
<text x="545" y="205" text-anchor="middle" font-size="12">total input tokens には入らない</text>
<line x1="730" y1="66" x2="645" y2="182" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-call-arrow)"/>
<text x="10" y="186" font-size="12">次のリクエストでは、このリクエストの</text>
<text x="10" y="204" font-size="12">cache 読みと cache 書き（≒ 76,000）が</text>
<text x="10" y="222" font-size="12">cache 読みになり、出力は次の</text>
<text x="10" y="240" font-size="12">リクエストの cache 書きに入る</text>
</g>
</svg>
<figcaption>図: 1 つの API リクエストで送る物と返る物。席は会話をみな送り直す。model の側は、cache にある分を安く読み（cache 読み）、新しい分を cache に入れ（cache 書き）、残りのわずかな分をそのまま読む（入力）。レスポンスで返す分が出力</figcaption>
</figure>

- **1 つのリクエストの値**: model は前のリクエストの中身を覚えていないので、席（Claude Code）はリクエストを送るたびに、それまでの会話をみな添えて送る。だから会話が進むほど、1 つのリクエストの total input tokens は伸びていく（会話をまとめ直すと縮む）。total input tokens は、そのうちの 1 つのリクエストの量で、いくつかのリクエストの和ではない。
- **行では最大を取る**: トークンの使用量の 1 行（[`PutUsage`](api.md#putusage-トークンの使用量)）は、いくつかのリクエストのまとめ（castlist が受けるのは、同じ UTC の時の内のリクエスト。roster は、時計の 10 分の枠（UTC）ごとに 1 行にまとめる）。まとめる時、トークンの数・額・リクエストの数（`turns`）は足すが、total input tokens だけは足さず、いちばん大きかった 1 つのリクエストの値を取る（画面や表では「最大の total input tokens」と書く。英語 Max total input tokens）。同じアクター・同じ時・同じ種類の行が 2 つ以上ある時も、読む側は大きい方を取る。
- **金額とは、じかには比べられない**: 金額はリクエストごとの額の和で、リクエストの額は種類ごとのトークンの数 × 単価で決まる（cache 読みは安く、出力は高い）。最大の total input tokens は 1 つのリクエストの値でしかないので、リクエストの数や種類の割合が違えば、同じ最大の total input tokens でも金額は大きく違う。

| どこ | 名 |
|---|---|
| API（`PutUsage`・`ListUsage` の行） | `maxContext`（行の中の最大。欄の名は前のまま） |
| DB（表 `usage`） | `max_context` |
| API・DB の段ごとの数 | `buckets`（total input tokens を 25,000 トークンの幅で段に分け、段ごとの [API リクエスト](#api-request)の数と額を数えた物） |
| [hexascope](https://uraitakahito.github.io/hexascope/) の画面 | 欄「文脈の長さ」（英語 Context length。この値を出す。画面の字は別に「最大の total input tokens」へ直す） |

数えるのは送り手で、castlist は受けた値をそのまま残す（roster は、Claude Code の会話の記録から、1 つのリクエストごとに入力 ＋ cache 読み ＋ cache 書き（5 分・1 時間）を足して数える）。記録にメッセージとして残らないリクエストは数えない（下の「[API リクエスト](#api-request)」の「数えるのは、記録にメッセージとして残った物」）。

<a id="回"></a>
<a id="turn"></a>
<a id="api-リクエスト"></a>

## API リクエスト {#api-request}

席（Claude Code）が Anthropic の API（model を動かすサーバーの窓口）へリクエストを 1 つ送り、model からレスポンスを 1 つ受け取ること。英語は API request で、略して「リクエスト」と書く。前の名は「回」（「model の呼び出し 1 つ」「答え 1 つ」とも書いた）。castlist の数（トークン・額・total input tokens）は、みなリクエストごとに数えて、行にまとめる。API の `turns` は、行にまとめた API リクエストの数（名は前のまま）。

- **リクエストで送る物**: 決まり（system。Claude Code と skill の指示）・使える道具（命令）の一覧・それまでの会話のすべて（[プロンプト](#prompt)・前のレスポンス・命令の結果を、頭から）・設定（model の名・レスポンスの長さの上限・考える量など）。
- **レスポンスで返る物**: メッセージ 1 つ（考え・人への字・命令の頼みのどれか、またはいくつか）と、使ったトークンの数。命令を動かすのは席で、model は命令を頼むだけ。席は頼まれた命令を動かし、結果を会話に足して次のリクエストを送る。
- **プロンプト 1 つは、API リクエスト 1 つではない**: 席は、人の頼み（プロンプト）1 つを片付ける間に、リクエストを何度も送る。メッセージが「この file を読む」「この命令を動かす」なら、席はそれを動かし、結果を会話に足してまた送る。メッセージが命令の無い字だけになるまでくり返すので、プロンプト 1 つでリクエストが数十になることもある（下の図）。
- **手伝いのリクエストも数える**: 席が起こした手伝い（subagent）が送ったリクエストも、1 つずつ数える（行は手伝いの種類 `agent` で分かれる）。ふつうの手伝いは席の会話を受け継がず、任された仕事の字から自分の会話を始めるので、手伝いのリクエストの total input tokens は席のものより小さいことが多い（fork で起こした手伝い（種類 `fork`）は席の会話を受け継ぐので、初めから席と同じほど大きい）。
- **記録の行の数ではない**: メッセージ 1 つは、Claude Code の会話の記録の中で、考え・人への字・命令ごとに何行かに分かれる。roster はメッセージの id（`message.id`）で 1 つにして、1 つのリクエストと数える。命令の結果の行（`user` の行）や、そのほかの行は数えない。
- **数えるのは、記録にメッセージとして残った物**: roster が見るのは会話の記録だけなので、記録にメッセージとして残らないリクエストは数えない。Claude Code が裏で送るリクエスト（会話の題を付けるなど）はレスポンスが返っても記録に残らないので、その分のトークンと額は入らない。Claude Code が中で出し直した、落ちたリクエストも記録に残らず、数えない。
- **`turns` の名**: 英語の turn は、文書によって人の頼み 1 つ・API リクエスト 1 つ・会話の 1 発言のどれも指すので、castlist の字では使わない。API と DB の欄の名だけ、前のまま `turns` を残す。

| 語 | 英語 | 指す物 |
|---|---|---|
| API リクエスト（リクエスト） | API request | 送って受け取る 1 往復。castlist が数える単位 |
| リクエスト | request | 席が送る側（1 往復の名と同じ語） |
| レスポンス | response | model が返す側 |
| メッセージ | message | レスポンスの中身の物（考え・字・命令）。id は `message.id` |
| <a id="prompt"></a>プロンプト | prompt | 人の頼み 1 つ。片付ける間に、リクエストがいくつも送られる |

### 例: 「README の誤字を直して」と 1 度頼んだ時

<figure id="fig-request">
<svg viewBox="0 0 760 262" width="100%" role="img" aria-label="プロンプト 1 つの間に、席が API リクエストを 3 つ送る流れ" style="max-width:760px">
<defs><marker id="fig-request-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0,0L10,5L0,10z" fill="var(--fg)"/></marker></defs>
<g font-size="13" fill="var(--fg)">
<text x="10" y="44">人</text>
<text x="10" y="124">席</text>
<text x="10" y="196">model</text>
<line x1="60" y1="80" x2="750" y2="80" stroke="var(--fg)" stroke-opacity="0.4" stroke-dasharray="4 4"/>
<line x1="60" y1="158" x2="750" y2="158" stroke="var(--fg)" stroke-opacity="0.4" stroke-dasharray="4 4"/>
<rect x="70" y="22" width="150" height="36" rx="6" fill="none" stroke="var(--fg)" stroke-width="1.5"/>
<text x="145" y="45" text-anchor="middle">プロンプト 1 つ</text>
<rect x="610" y="22" width="140" height="36" rx="6" fill="none" stroke="var(--fg)" stroke-width="1.5"/>
<text x="680" y="45" text-anchor="middle">字を受ける</text>
<rect x="270" y="102" width="120" height="36" rx="6" fill="none" stroke="var(--fg)" stroke-width="1.5"/>
<text x="330" y="125" text-anchor="middle">README を読む</text>
<rect x="440" y="102" width="120" height="36" rx="6" fill="none" stroke="var(--fg)" stroke-width="1.5"/>
<text x="500" y="125" text-anchor="middle">1 行を書き換える</text>
<rect x="125" y="170" width="130" height="50" rx="6" fill="none" stroke="var(--links)" stroke-width="2.5"/>
<text x="190" y="190" text-anchor="middle" font-weight="bold">リクエスト 1</text>
<text x="190" y="210" text-anchor="middle">命令: 読む</text>
<rect x="305" y="170" width="130" height="50" rx="6" fill="none" stroke="var(--links)" stroke-width="2.5"/>
<text x="370" y="190" text-anchor="middle" font-weight="bold">リクエスト 2</text>
<text x="370" y="210" text-anchor="middle">命令: 書き換える</text>
<rect x="485" y="170" width="130" height="50" rx="6" fill="none" stroke="var(--links)" stroke-width="2.5"/>
<text x="550" y="190" text-anchor="middle" font-weight="bold">リクエスト 3</text>
<text x="550" y="210" text-anchor="middle">字: 直しました</text>
<line x1="160" y1="58" x2="182" y2="168" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-request-arrow)"/>
<line x1="255" y1="182" x2="298" y2="140" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-request-arrow)"/>
<line x1="350" y1="138" x2="364" y2="168" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-request-arrow)"/>
<line x1="435" y1="182" x2="468" y2="140" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-request-arrow)"/>
<line x1="520" y1="138" x2="540" y2="168" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-request-arrow)"/>
<line x1="615" y1="182" x2="672" y2="60" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-request-arrow)"/>
<text x="370" y="250" text-anchor="middle">プロンプトは 1 つ、API リクエストは 3。<tspan fill="var(--links)">turns = 3</tspan></text>
</g>
</svg>
<figcaption>図: プロンプト 1 つの流れ。各リクエストの下の字は、レスポンスのメッセージの中身。席はメッセージの命令のとおりに file を読み・書き換え、その結果を添えて次のリクエストを送る。送るたびに 1 つ。メッセージ 1 つが記録で何行かに分かれても、1 つと数える</figcaption>
</figure>

## context window {#context-window}

model が 1 つのリクエストで扱えるトークンの上限（例: Claude Opus 5.5 は 1,000,000）。送った量（total input tokens）と、そのリクエストで書く出力（考えを含む）を合わせて数える。日本語の文でも訳さずに context window と書く。[total input tokens](#total-input-tokens) が上限を超えるリクエストは、API が断る。cache 読み・cache 書きの分も上限に数える（Anthropic の [context windows の文書](https://platform.claude.com/docs/en/build-with-claude/context-windows): "Cached prompt prefixes still occupy the context window"）。castlist はこの上限を数えない（行に入るのは、送った量の total input tokens だけ）。業界の context length・maximum context length は、ふつうこの上限を指す。

<a id="入力"></a>

## 入力 {#input-tokens}

[図](#fig-call)のいちばん右の分。1 つの [API リクエスト](#api-request)で、席（Claude Code）が model（Anthropic の API）に送った会話のうち、cache を使わなかった分（cache から読まず、cache にも入れなかった分）のトークン。Claude Code では会話のいちばん後ろの数トークンで、送った量のほとんどは [cache 読み](#cache-read) と [cache 書き](#cache-write) になる。ふつうの言葉の「入力」（送った物の全部）より狭い。送った物の全部は [total input tokens](#total-input-tokens)（入力 ＋ cache 読み ＋ cache 書き）。API の `inputTokens`。

| 語 | 中身 | cache の分 | 同じ物 |
|---|---|---|---|
| 入力 | cache を使わない分（数トークン） | 含まない | Anthropic の usage の `input_tokens`・castlist の `inputTokens` |
| total input tokens | 入力 ＋ cache 読み ＋ cache 書き（送った物の全部） | 含む | Anthropic の `total_input_tokens`。OpenAI の `prompt_tokens`・`input_tokens` と OpenTelemetry の `gen_ai.usage.input_tokens` も cache を含むので、こちらに近い |

<a id="cache-読み"></a>

## cache 読み {#cache-read}

[図](#fig-call)の左の分。1 つの API リクエストで、席が model に送った会話のうち、前のリクエストまでに送って model の側の cache（取り置き）に入っていた分のトークン。席はリクエストを送るたびに会話を頭からみな送り直すが、cache にある分は model の側が取り置きから読むだけで済むので、単価は入力よりずっと安い。ふつうは、前のリクエストで送った分（前のリクエストの cache 読み ＋ cache 書き）とほぼ同じ。API の `cacheReadTokens`。

<a id="cache-書き"></a>

## cache 書き {#cache-write}

[図](#fig-call)の真ん中の分。1 つの API リクエストで、席が model に送った会話のうち、cache に無かった新しい分（ふつうは前のレスポンスのメッセージと、命令の結果）を、次のリクエストのために cache に入れた分のトークン。cache に置いておく長さが 5 分の物と 1 時間の物があり、単価が違う。API の `cacheWrite5mTokens`（5 分）・`cacheWrite1hTokens`（1 時間）。

<a id="出力"></a>

## 出力 {#output-tokens}

[図](#fig-call)の下の分。1 つの API リクエストで、model が書いてレスポンスで返したトークン（考え・人への字・席に頼む命令）。考えの分も入る（考えの字は、会話の記録に残らないことがある）。単価がいちばん高い。total input tokens には入らない（ふつうは次のリクエストで会話に足され、次のリクエストの cache 書きになる）。API の `outputTokens`。
