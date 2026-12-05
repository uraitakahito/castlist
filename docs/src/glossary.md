# 用語集

castlist の API とデータに出る語の意味。

<a id="文脈の長さ"></a>
<a id="context-length"></a>

{{#include glossary/castlist.total-input-tokens.md}}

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

<a id="回"></a>
<a id="turn"></a>
<a id="api-リクエスト"></a>

{{#include glossary/castlist.api-request.md}}

<a id="prompt"></a>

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

{{#include glossary/castlist.context-window.md}}

<a id="入力"></a>

{{#include glossary/castlist.input-tokens.md}}

<a id="cache-読み"></a>

{{#include glossary/castlist.cache-read.md}}

<a id="cache-書き"></a>

{{#include glossary/castlist.cache-write.md}}

<a id="出力"></a>

{{#include glossary/castlist.output-tokens.md}}
