# 用語集

castlist の API とデータに出る語の意味。

<!-- 項ごとの小さな図（figures/call-mini.svg）の、その項の分を青くする。小さな図と 1 回の内訳の図（fig-call）がずれていないかは ci/check-glossary-figures.sh が見る -->
<style>
.hl-input .seg-input, .hl-cache-read .seg-cache-read, .hl-cache-write .seg-cache-write, .hl-output .seg-output { stroke: var(--links); stroke-width: 3; fill: var(--links); fill-opacity: 0.15; }
.hl-input .lbl-input, .hl-cache-read .lbl-cache-read, .hl-cache-write .lbl-cache-write, .hl-output .lbl-output { fill: var(--links); font-weight: bold; }
</style>

<a id="文脈の長さ"></a>
<a id="context-length"></a>

{{#include glossary/castlist.total-input-tokens.md}}

<figure id="fig-call">
<svg viewBox="0 0 760 252" width="100%" role="img" aria-label="1 つの API リクエストで Claude Code が送る会話の内訳（cache-read・cache-write・input-tokens）と、レスポンスで返る output-tokens" style="max-width:760px">
<defs><marker id="fig-call-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0,0L10,5L0,10z" fill="var(--fg)"/></marker></defs>
<g font-size="13" fill="var(--fg)">
<text x="10" y="24">Claude Code がリクエストで送る会話（送るたびに、頭からみな）</text>
<rect class="seg seg-cache-read" x="10" y="36" width="370" height="44" fill="none" stroke="var(--fg)" stroke-width="1.5"/>
<text class="lbl lbl-cache-read" x="195" y="56" text-anchor="middle">cache-read</text>
<text x="195" y="73" text-anchor="middle" font-size="12">前のリクエストまでに送り、cache にある分</text>
<rect class="seg seg-cache-write" x="380" y="36" width="190" height="44" fill="none" stroke="var(--links)" stroke-width="2.5"/>
<text class="lbl lbl-cache-write" x="475" y="56" text-anchor="middle">cache-write</text>
<text x="475" y="73" text-anchor="middle" font-size="12">新しく足した分</text>
<rect class="seg seg-input" x="570" y="36" width="130" height="44" fill="none" stroke="var(--fg)" stroke-width="2"/>
<text class="lbl lbl-input" x="635" y="63" text-anchor="middle">input-tokens</text>
<text x="10" y="102" font-size="12">例: 73,000</text>
<text x="380" y="102" font-size="12">3,000</text>
<text x="570" y="102" font-size="12">2</text>
<path d="M10,112 L10,120 L700,120 L700,112" fill="none" stroke="var(--fg)" stroke-opacity="0.6" stroke-width="1.5"/>
<text x="355" y="140" text-anchor="middle">3 つの和 ＝ total input tokens（例: 76,002。幅は数に比べていない）</text>
<line x1="705" y1="58" x2="738" y2="58" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-call-arrow)"/>
<text x="745" y="50" text-anchor="end" font-size="12">model</text>
<rect class="seg seg-output" x="340" y="168" width="250" height="44" fill="none" stroke="var(--fg)" stroke-width="2" stroke-dasharray="5 3"/>
<text class="lbl lbl-output" x="465" y="188" text-anchor="middle">output-tokens（レスポンスで返る分）</text>
<text x="465" y="205" text-anchor="middle" font-size="12">total input tokens には入らない</text>
<line x1="730" y1="66" x2="595" y2="182" stroke="var(--fg)" stroke-width="1.5" marker-end="url(#fig-call-arrow)"/>
<text x="10" y="186" font-size="12">次のリクエストでは、このリクエストの</text>
<text x="10" y="204" font-size="12">cache-read と cache-write（≒ 76,000）が</text>
<text x="10" y="222" font-size="12">cache-read になり、output-tokens は次の</text>
<text x="10" y="240" font-size="12">リクエストの cache-write に入る</text>
</g>
</svg>
<figcaption>図: 1 つの API リクエストで送る物と返る物。Claude Code は会話をみな送り直す。model の側は、cache にある分を安く読み（cache-read）、新しい分を cache に入れ（cache-write）、残りのわずかな分をそのまま読む（input-tokens）。レスポンスで返す分が output-tokens。青い枠は、このリクエストで新しく足した分（cache-write）</figcaption>
</figure>

<a id="回"></a>
<a id="turn"></a>
<a id="api-リクエスト"></a>

{{#include glossary/castlist.api-request.md}}

<a id="prompt"></a>

### 例: 「README の誤字を直して」と 1 度頼んだ時

<figure id="fig-request">
<svg viewBox="0 0 760 262" width="100%" role="img" aria-label="プロンプト 1 つの間に、Claude Code が API リクエストを 3 つ送る流れ" style="max-width:760px">
<defs><marker id="fig-request-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0,0L10,5L0,10z" fill="var(--fg)"/></marker></defs>
<g font-size="13" fill="var(--fg)">
<text x="10" y="44">人</text>
<text x="10" y="124">Claude Code</text>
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
<text x="370" y="250" text-anchor="middle">プロンプトは 1 つ、API リクエストは 3。<tspan fill="var(--links)">apiRequestCount = 3</tspan></text>
</g>
</svg>
<figcaption>図: プロンプト 1 つの流れ。各リクエストの下の字は、レスポンスのメッセージの中身。Claude Code はメッセージの命令のとおりに file を読み・書き換え、その結果を添えて次のリクエストを送る。送るたびに 1 つ。メッセージ 1 つが記録で何行かに分かれても、1 つと数える</figcaption>
</figure>

<a id="手伝いの種類"></a>

{{#include glossary/castlist.agent-type.md}}

{{#include glossary/castlist.session.md}}

{{#include glossary/castlist.context-window.md}}

<figure id="fig-window" style="margin-left:0;margin-right:0">
<svg viewBox="0 0 560 244" width="100%" role="img" aria-label="context window（上限）の枠の中に、1 つの API リクエストで送った cache-read・cache-write・input-tokens と、output-tokens と、空きを並べた図" style="max-width:560px">
<g font-size="14" fill="var(--fg)">
<text x="280" y="18" text-anchor="middle" fill="var(--links)">context window ＝ 上限</text>
<text x="280" y="36" text-anchor="middle" font-size="12" fill="var(--links)">（例: Claude Opus 5.5 は 1,000,000）</text>
<path d="M10,52 L10,44 L550,44 L550,52" fill="none" stroke="var(--links)" stroke-width="2"/>
<rect x="10" y="60" width="330" height="56" fill="var(--fg)" fill-opacity="0.08" stroke="none"/>
<rect x="10" y="60" width="120" height="56" fill="none" stroke="var(--fg)" stroke-width="1.5"/>
<text x="70" y="93" text-anchor="middle">cache-read</text>
<rect x="130" y="60" width="100" height="56" fill="none" stroke="var(--fg)" stroke-width="1.5"/>
<text x="180" y="93" text-anchor="middle">cache-write</text>
<rect x="230" y="60" width="110" height="56" fill="none" stroke="var(--fg)" stroke-width="1.5"/>
<text x="285" y="93" text-anchor="middle">input-tokens</text>
<rect x="340" y="60" width="120" height="56" fill="none" stroke="var(--fg)" stroke-width="1.5" stroke-dasharray="5 3"/>
<text x="400" y="84" text-anchor="middle">output-tokens</text>
<text x="400" y="102" text-anchor="middle" font-size="11">考えも入る</text>
<text x="505" y="93" text-anchor="middle" fill-opacity="0.7">空き</text>
<rect x="10" y="60" width="540" height="56" fill="none" stroke="var(--links)" stroke-width="3"/>
<path d="M10,124 L10,132 L340,132 L340,124" fill="none" stroke="var(--fg)" stroke-width="1.5"/>
<text x="175" y="152" text-anchor="middle">total input tokens（送った量）</text>
<text x="175" y="170" text-anchor="middle" font-size="12">output-tokens は入らない</text>
<path d="M340,124 L340,132 L550,132 L550,124" fill="none" stroke="var(--fg)" stroke-opacity="0.6" stroke-width="1.5"/>
<text x="445" y="152" text-anchor="middle">器の残り</text>
<text x="445" y="170" text-anchor="middle" font-size="12">castlist は数えない</text>
<text x="10" y="206" font-size="12">送った量だけで上限を超える → API が断る（400）</text>
<text x="10" y="228" font-size="12">（Claude 4.5 以降）書く途中で上限に届く → output-tokens はそこで止まる</text>
</g>
</svg>
<figcaption>図: 1 つの API リクエストの器。青い枠が context window（上限）で、送った量（cache-read・cache-write・input-tokens。1 回の内訳の図と同じ 3 つ）と、そのリクエストで書く output-tokens が、同じ器に入る。cache の分も場所を取る。castlist は上限と器の残りを数えない（器の量として行に残すのは total input tokens の最大。output-tokens は別の欄 <code>outputTokens</code> に数える）。上限に届いて output-tokens が止まると、レスポンスの <code>stop_reason</code> が <code>model_context_window_exceeded</code> になる（Claude 4.5 以降の model。それより前の model は、送った量 ＋ <code>max_tokens</code> が上限を超えると、書く前に断る）。器に残りがあっても、output-tokens は <code>max_tokens</code> でも止まる（1,000,000 の model でも 128,000 まで。Anthropic の <a href="https://platform.claude.com/docs/en/build-with-claude/context-windows">context windows の文書</a>）。幅は数に比べていない（例の 76,002 なら、器の 8% ほど）</figcaption>
</figure>

<a id="入力"></a>

{{#include glossary/castlist.input-tokens.md}}

<figure class="hl-input" style="margin-left:0;margin-right:0">
{{#include figures/call-mini.svg}}
<figcaption>図: 1 回の内訳（total input tokens の項の下の図）のうち、input-tokens の分（青）</figcaption>
</figure>

<a id="cache-読み"></a>

{{#include glossary/castlist.cache-read.md}}

<figure class="hl-cache-read" style="margin-left:0;margin-right:0">
{{#include figures/call-mini.svg}}
<figcaption>図: 1 回の内訳（total input tokens の項の下の図）のうち、cache-read の分（青）</figcaption>
</figure>

<a id="cache-書き"></a>

{{#include glossary/castlist.cache-write.md}}

<figure class="hl-cache-write" style="margin-left:0;margin-right:0">
{{#include figures/call-mini.svg}}
<figcaption>図: 1 回の内訳（total input tokens の項の下の図）のうち、cache-write の分（青）</figcaption>
</figure>

<a id="出力"></a>

{{#include glossary/castlist.output-tokens.md}}

<figure class="hl-output" style="margin-left:0;margin-right:0">
{{#include figures/call-mini.svg}}
<figcaption>図: 1 回の内訳（total input tokens の項の下の図）のうち、output-tokens の分（青）</figcaption>
</figure>
