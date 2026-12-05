# 用語集

castlist の API とデータに出る語の意味。

<a id="文脈の長さ"></a>

## 文脈の長さ {#context-length}

1 [回](#turn)（model の呼び出し 1 つ）で、席（Claude Code）が model に送った（model が読んだ）トークンの数。英語は context length。

- **足す物**: [入力](#input-tokens) ＋ [cache 読み](#cache-read) ＋ [cache 書き](#cache-write)（5 分と 1 時間の両方）。下の図のとおり、3 つは 1 回に送った会話の分かれ目で、3 つの和が送った物の全部になる。その回の[出力](#output-tokens)は入らない（出力は次の回で会話に足され、次の回の文脈に入る）。

<figure id="fig-call">
<svg viewBox="0 0 760 236" width="100%" role="img" aria-label="1 回の呼び出しで席が送る会話の内訳（cache 読み・cache 書き・入力）と、model が返す出力" style="max-width:760px">
<defs><marker id="fig-call-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0,0L10,5L0,10z" fill="var(--fg)"/></marker></defs>
<g font-size="13" fill="var(--fg)">
<text x="10" y="24">席（Claude Code）が model に送る会話（呼ぶたびに、頭からみな）</text>
<rect x="10" y="36" width="440" height="44" fill="none" stroke="var(--fg)" stroke-width="1.5"/>
<text x="230" y="56" text-anchor="middle">cache 読み</text>
<text x="230" y="73" text-anchor="middle" font-size="12">前の回までに送り、cache にある分</text>
<rect x="450" y="36" width="190" height="44" fill="none" stroke="var(--links)" stroke-width="2.5"/>
<text x="545" y="56" text-anchor="middle">cache 書き</text>
<text x="545" y="73" text-anchor="middle" font-size="12">新しく足した分</text>
<rect x="640" y="36" width="60" height="44" fill="none" stroke="var(--fg)" stroke-width="2"/>
<text x="670" y="63" text-anchor="middle">入力</text>
<text x="10" y="102" font-size="12">例: 73,000</text>
<text x="450" y="102" font-size="12">3,000</text>
<text x="640" y="102" font-size="12">2</text>
<path d="M10,112 L10,120 L700,120 L700,112" fill="none" stroke="var(--fg)" stroke-opacity="0.6" stroke-width="1.5"/>
<text x="355" y="140" text-anchor="middle">3 つの和 ＝ 文脈の長さ（例: 76,002。幅は数に比べていない）</text>
<line x1="705" y1="58" x2="738" y2="58" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-call-arrow)"/>
<text x="745" y="50" text-anchor="end" font-size="12">model</text>
<rect x="450" y="168" width="190" height="44" fill="none" stroke="var(--fg)" stroke-width="2" stroke-dasharray="5 3"/>
<text x="545" y="188" text-anchor="middle">出力（model が返す答え）</text>
<text x="545" y="205" text-anchor="middle" font-size="12">文脈には入らない</text>
<line x1="730" y1="66" x2="645" y2="182" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-call-arrow)"/>
<text x="10" y="186" font-size="12">次の回: この回の cache 読みと cache 書き</text>
<text x="10" y="204" font-size="12">（≒ 76,000）が cache 読みになり、出力は</text>
<text x="10" y="222" font-size="12">次の回の cache 書きに入る</text>
</g>
</svg>
<figcaption>図: 1 回の呼び出しで送る物と返る物。席は会話をみな送り直す。model の側は、cache にある分を安く読み（cache 読み）、新しい分を cache に入れ（cache 書き）、残りのわずかな分をそのまま読む（入力）。返す答えが出力</figcaption>
</figure>

- **1 回の値**: model は前の呼び出しの中身を覚えていないので、席（Claude Code）は呼ぶたびに、それまでの会話をみな添えて送る。だから会話が進むほど、1 回の文脈は伸びていく（会話をまとめ直すと縮む）。文脈の長さは、そのうちの 1 回の量で、何回かの和ではない。
- **行では最大を取る**: トークンの使用量の 1 行（[`PutUsage`](api.md#putusage-トークンの使用量)）は、何回かの呼び出しのまとめ（castlist が受けるのは、同じ UTC の時の内の回。roster は、時計の 10 分の枠（UTC）ごとに 1 行にまとめる）。まとめる時、トークンの数・額・回の数は足すが、文脈の長さだけは足さず、いちばん長かった 1 回の値を取る。同じアクター・同じ時・同じ種類の行が 2 つ以上ある時も、読む側は大きい方を取る。
- **金額とは、じかには比べられない**: 金額は回ごとの額の和で、回の額は種類ごとのトークンの数 × 単価で決まる（cache 読みは安く、出力は高い）。文脈の長さは 1 回の最大でしかないので、回の数や種類の割合が違えば、同じ文脈の長さでも金額は大きく違う。

| どこ | 名 |
|---|---|
| API（`PutUsage`・`ListUsage` の行） | `maxContext` |
| DB（表 `usage`） | `max_context` |
| API・DB の段ごとの数 | `buckets`（文脈の長さを 25,000 トークンの幅で段に分け、段ごとの[回](#turn)の数と額を数えた物） |
| [hexascope](https://uraitakahito.github.io/hexascope/) の画面 | 欄「文脈の長さ」（英語 Context length。この値を出す） |

数えるのは送り手で、castlist は受けた値をそのまま残す（roster は、Claude Code の会話の記録から、1 回ごとに入力 ＋ cache 読み ＋ cache 書き（5 分・1 時間）を足して数える）。

<a id="回"></a>

## 回 {#turn}

席（Claude Code）が model を 1 度呼んで、答えを 1 つ受け取ること。「呼び出し 1 つ」「答え 1 つ」と同じ物を指す。castlist の数（トークン・額・文脈の長さ）は、みな回ごとに数えて、行にまとめる。API の `turns` は、行にまとめた回の数。

- **人の頼み 1 つは、回 1 つではない**: 席は、人の頼み 1 つを片付ける間に model を何度も呼ぶ。答えが「この file を読む」「この命令を動かす」なら、席はそれを動かし、結果を会話に足してまた呼ぶ。答えが「済んだ」になるまでくり返すので、頼み 1 つで回が数十になることもある（下の図）。
- **手伝いの回も数える**: 席が起こした手伝い（subagent）が model を呼んだ分も、1 回ずつ数える（行は手伝いの種類 `agent` で分かれる）。
- **記録の行の数ではない**: 答え 1 つは、Claude Code の会話の記録の中で、考え・人への字・命令ごとに何行かに分かれる。roster は答えの id（`message.id`）で 1 つにして、1 回と数える。
- **`turns` の名**: 英語の turn（会話の番）から来た名だが、人と席のやりとりの数ではなく、この回の数。

### 例: 「README の誤字を直して」と 1 度頼んだ時

<figure id="fig-request">
<svg viewBox="0 0 760 262" width="100%" role="img" aria-label="人の頼み 1 つの間に、席が model を 3 回呼ぶ流れ" style="max-width:760px">
<defs><marker id="fig-request-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0,0L10,5L0,10z" fill="var(--fg)"/></marker></defs>
<g font-size="13" fill="var(--fg)">
<text x="10" y="44">人</text>
<text x="10" y="124">席</text>
<text x="10" y="196">model</text>
<line x1="60" y1="80" x2="750" y2="80" stroke="var(--fg)" stroke-opacity="0.4" stroke-dasharray="4 4"/>
<line x1="60" y1="158" x2="750" y2="158" stroke="var(--fg)" stroke-opacity="0.4" stroke-dasharray="4 4"/>
<rect x="70" y="22" width="150" height="36" rx="6" fill="none" stroke="var(--fg)" stroke-width="1.5"/>
<text x="145" y="45" text-anchor="middle">頼み 1 つ</text>
<rect x="610" y="22" width="140" height="36" rx="6" fill="none" stroke="var(--fg)" stroke-width="1.5"/>
<text x="680" y="45" text-anchor="middle">答えを受ける</text>
<rect x="270" y="102" width="120" height="36" rx="6" fill="none" stroke="var(--fg)" stroke-width="1.5"/>
<text x="330" y="125" text-anchor="middle">README を読む</text>
<rect x="440" y="102" width="120" height="36" rx="6" fill="none" stroke="var(--fg)" stroke-width="1.5"/>
<text x="500" y="125" text-anchor="middle">1 行を書き換える</text>
<rect x="130" y="170" width="120" height="50" rx="6" fill="none" stroke="var(--links)" stroke-width="2.5"/>
<text x="190" y="190" text-anchor="middle" font-weight="bold">回 1</text>
<text x="190" y="210" text-anchor="middle">答え: 読む</text>
<rect x="310" y="170" width="120" height="50" rx="6" fill="none" stroke="var(--links)" stroke-width="2.5"/>
<text x="370" y="190" text-anchor="middle" font-weight="bold">回 2</text>
<text x="370" y="210" text-anchor="middle">答え: 書き換える</text>
<rect x="490" y="170" width="120" height="50" rx="6" fill="none" stroke="var(--links)" stroke-width="2.5"/>
<text x="550" y="190" text-anchor="middle" font-weight="bold">回 3</text>
<text x="550" y="210" text-anchor="middle">答え: 直しました</text>
<line x1="160" y1="58" x2="182" y2="168" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-request-arrow)"/>
<line x1="250" y1="182" x2="298" y2="140" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-request-arrow)"/>
<line x1="350" y1="138" x2="364" y2="168" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-request-arrow)"/>
<line x1="430" y1="182" x2="468" y2="140" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-request-arrow)"/>
<line x1="520" y1="138" x2="540" y2="168" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-request-arrow)"/>
<line x1="610" y1="182" x2="672" y2="60" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-request-arrow)"/>
<text x="370" y="250" text-anchor="middle">人の頼みは 1 つ、回（model の呼び出し）は 3。<tspan fill="var(--links)">turns = 3</tspan></text>
</g>
</svg>
<figcaption>図: 頼み 1 つの流れ。席は答えのとおりに file を読み・書き換え、その結果を添えてまた model を呼ぶ。呼ぶたびに 1 回。答え 1 つが記録で何行かに分かれても、1 回と数える</figcaption>
</figure>

<a id="入力"></a>

## 入力 {#input-tokens}

[図](#fig-call)のいちばん右の分。1 回の呼び出しで、席（Claude Code）が model（Anthropic の API）に送った会話のうち、cache を使わなかった分（cache から読まず、cache にも入れなかった分）のトークン。Claude Code では会話のいちばん後ろの数トークンで、送った量のほとんどは [cache 読み](#cache-read) と [cache 書き](#cache-write) になる。ふつうの言葉の「入力」（送った物の全部）より狭い。送った物の全部は[文脈の長さ](#context-length)（入力 ＋ cache 読み ＋ cache 書き）。API の `inputTokens`。

<a id="cache-読み"></a>

## cache 読み {#cache-read}

[図](#fig-call)の左の分。1 回の呼び出しで、席が model に送った会話のうち、前の回までに送って model の側の cache（取り置き）に入っていた分のトークン。席は呼ぶたびに会話を頭からみな送り直すが、cache にある分は model の側が取り置きから読むだけで済むので、単価は入力よりずっと安い。ふつうは、前の回に送った分（前の回の cache 読み ＋ cache 書き）とほぼ同じ。API の `cacheReadTokens`。

<a id="cache-書き"></a>

## cache 書き {#cache-write}

[図](#fig-call)の真ん中の分。1 回の呼び出しで、席が model に送った会話のうち、cache に無かった新しい分（ふつうは前の回の答えと、命令の結果）を、次の回のために cache に入れた分のトークン。cache に置いておく長さが 5 分の物と 1 時間の物があり、単価が違う。API の `cacheWrite5mTokens`（5 分）・`cacheWrite1hTokens`（1 時間）。

<a id="出力"></a>

## 出力 {#output-tokens}

[図](#fig-call)の下の分。1 回の呼び出しで、model が書いて席に返したトークン（考え・答えの字・席に頼む命令）。単価がいちばん高い。文脈の長さには入らない（ふつうは次の回で会話に足され、次の回の cache 書きになる）。API の `outputTokens`。
