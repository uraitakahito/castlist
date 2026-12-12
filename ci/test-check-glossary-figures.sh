#!/usr/bin/env bash
# ci/check-glossary-figures.sh の試験。今の用語集で通り、ずれを入れた写しで、決まった NG: の行を出して落ちるかを見る
# （script が無い・python の誤りで落ちたのを、当たったと見ない）。
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
check="$root/ci/check-glossary-figures.sh"
doc="$root/docs/src/glossary.md"
mini="$root/docs/src/figures/call-mini.svg"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail=0

"$check" "$doc" "$mini" >/dev/null

# 名: 写しの glossary.md を python で書き替える式・出るはずの NG: の行の字
expect() {
  local name=$1 edit=$2 want=$3
  python3 - "$doc" "$tmp/$name.md" "$edit" <<'PY'
import sys
src, dst, edit = sys.argv[1], sys.argv[2], sys.argv[3]
s = open(src, encoding='utf-8').read()
a, b = edit.split('=>', 1)
assert s.count(a) >= 1, f'書き替える字が無い: {a}'
open(dst, 'w', encoding='utf-8').write(s.replace(a, b, 1))
PY
  if out=$("$check" "$tmp/$name.md" "$mini" 2>&1); then
    echo "NG: ${name} で落ちなかった" >&2; fail=1
  elif ! grep -qF "NG: " <<<"$out" || ! grep -qF "$want" <<<"$out"; then
    echo "NG: ${name} で「${want}」が出なかった:" >&2; echo "$out" >&2; fail=1
  fi
}

# fig-call の側にだけ分を足す（cache-write を 2 つに分けたつもり）
expect add-part '<text class="lbl lbl-input"=><rect class="seg seg-cache-write-1h" x="0" y="0" width="1" height="1"/><text class="lbl lbl-cache-write-1h">1 時間</text><text class="lbl lbl-input"' '分の鍵が違う'
# fig-call の名を替える
expect rename '>cache-read</text>=>>cache-raed</text>' '分 cache-read の名が違う'
# 青くする selector の打ち違い
expect selector '.hl-cache-read .seg-cache-read=>.hl-cache-read .seg-cache-raed' '`.hl-cache-read .seg-cache-read` が無い'
# 小さな図を違う項の下に置く
expect place '<figure class="hl-input"=><figure class="hl-output"' 'hl-output の figure が、項 output-tokens でなく input-tokens の後にある'
# include を抜く
expect no-include '<figure class="hl-cache-write" style="margin-left:0;margin-right:0">
{{#include figures/call-mini.svg}}=><figure class="hl-cache-write" style="margin-left:0;margin-right:0">' 'hl-cache-write の figure が、小さな図を include していない'

exit $fail
