<!-- ci/check-glossary-figures.sh が落とすはずの用語集（1 回の内訳の図に「入力」が無い・hl-outputs は小さな図に無い分・hl-input が小さな図を include していない） -->
<figure id="fig-call">
<svg viewBox="0 0 760 100"><g>
<text x="230" y="56">cache 読み</text>
<text x="545" y="56">cache 書き</text>
<text x="545" y="88">出力（レスポンスで返る分）</text>
</g></svg>
</figure>

<figure class="hl-input">
<svg></svg>
</figure>

<figure class="hl-cache-read">
{{#include figures/call-mini.svg}}
</figure>

<figure class="hl-cache-write">
{{#include figures/call-mini.svg}}
</figure>

<figure class="hl-outputs">
{{#include figures/call-mini.svg}}
</figure>
