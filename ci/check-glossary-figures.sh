#!/usr/bin/env bash
# 用語集（docs/src/glossary.md）の項ごとの小さな図（docs/src/figures/call-mini.svg を include し、その項の分を青くする）が、
# 1 回の内訳の図（<figure id="fig-call">）とずれていないかを見る（t-mhus）。
#   1. 分の鍵: 小さな図と fig-call の分（class が seg-<鍵> の rect）の鍵が、同じ並びで同じ（どちらの図に分を足す・分ける・替えても落ちる）
#   2. 分の名: どちらの図も、分ごとに名（class が lbl-<鍵> の text）が 1 つあり、小さな図の名は fig-call の名の頭と同じ
#   3. 青くする selector: 鍵ごとに、glossary.md の <style> に `.hl-<鍵> .seg-<鍵>` と `.hl-<鍵> .lbl-<鍵>` が在る
#   4. 青くする figure: 鍵ごとに hl-<鍵> の figure が 1 つずつ在り、小さな図を include し、その直前の語の include が、その鍵の項
#      （下の TERMS の表）である。hl-<鍵> の鍵は、みな小さな図に在る
# 1 つでも外れれば、NG: の行を出して exit 1。
# 使い方: ci/check-glossary-figures.sh [glossary.md の path] [小さな図の path]
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
doc=${1:-$root/docs/src/glossary.md}
mini=${2:-$root/docs/src/figures/call-mini.svg}

python3 - "$doc" "$mini" <<'PY'
import re, sys

# 分の鍵 → その分を青くする小さな図を置く項の断片の名（glossary/castlist.<名>.md）
TERMS = {
    'cache-read': 'cache-read',
    'cache-write': 'cache-write',
    'input': 'input-tokens',
    'output': 'output-tokens',
}
INCLUDE_MINI = '{{#include figures/call-mini.svg}}'

doc_path, mini_path = sys.argv[1], sys.argv[2]
doc = open(doc_path, encoding='utf-8').read()
mini = open(mini_path, encoding='utf-8').read()
errors = []

def parts(where, text):
    keys = re.findall(r'<rect class="seg seg-([a-z0-9-]+)"', text)
    names = {}
    for key, name in re.findall(r'<text class="lbl lbl-([a-z0-9-]+)"[^>]*>([^<]+)</text>', text):
        if key in names:
            errors.append(f'{where}: 分 {key} の名（lbl-{key}）が 2 つある')
        names[key] = name.strip()
    if not keys:
        errors.append(f'{where}: 分（class="seg seg-<鍵>" の rect）が 1 つも無い')
    for key in keys:
        if key not in names:
            errors.append(f'{where}: 分 seg-{key} の名（class="lbl lbl-{key}" の text）が無い')
    for key in names:
        if key not in keys:
            errors.append(f'{where}: 名 lbl-{key} の分（seg-{key}）が無い')
    return keys, names

mini_keys, mini_names = parts(mini_path, mini)
m = re.search(r'<figure id="fig-call">(.*?)</figure>', doc, re.S)
if not m:
    errors.append(f'{doc_path}: 1 回の内訳の図（<figure id="fig-call">）が無い')
else:
    call_keys, call_names = parts('1 回の内訳の図（fig-call）', m.group(1))
    if call_keys != mini_keys:
        errors.append(f'分の鍵が違う: 1 回の内訳の図は {call_keys}、小さな図は {mini_keys}')
    for key in mini_keys:
        a, b = mini_names.get(key), call_names.get(key)
        if a and b and not b.startswith(a):
            errors.append(f'分 {key} の名が違う: 小さな図は「{a}」、1 回の内訳の図は「{b}」')

style = ''.join(re.findall(r'<style>(.*?)</style>', doc, re.S))
for key in mini_keys:
    for kind in ('seg', 'lbl'):
        sel = f'.hl-{key} .{kind}-{key}'
        if sel not in style:
            errors.append(f'{doc_path}: <style> に `{sel}` が無い（分 {key} が青くならない）')

figs = list(re.finditer(r'<figure class="hl-([a-z0-9-]+)"[^>]*>(.*?)</figure>', doc, re.S))
used = [f.group(1) for f in figs]
for f in figs:
    key, body = f.group(1), f.group(2)
    if key not in mini_keys:
        errors.append(f'{doc_path}: hl-{key} は、小さな図に無い分')
    if INCLUDE_MINI not in body:
        errors.append(f'{doc_path}: hl-{key} の figure が、小さな図を include していない')
    before = re.findall(r'\{\{#include glossary/castlist\.([a-z0-9-]+)\.md\}\}', doc[:f.start()])
    want = TERMS.get(key)
    if want is None:
        errors.append(f'ci/check-glossary-figures.sh: 分 {key} を置く項が TERMS の表に無い')
    elif not before or before[-1] != want:
        got = before[-1] if before else '（無し）'
        errors.append(f'{doc_path}: hl-{key} の figure が、項 {want} でなく {got} の後にある')
for key in mini_keys:
    n = used.count(key)
    if n != 1:
        errors.append(f'{doc_path}: 分 {key} を青くする figure が {n} 個（1 個のはず）')

if errors:
    for e in errors:
        print('NG:', e, file=sys.stderr)
    sys.exit(1)
print(f'OK: 分 {len(mini_keys)} つ（{", ".join(mini_keys)}）が 2 つの図で合い、青くする selector と置いた項も合う')
PY
