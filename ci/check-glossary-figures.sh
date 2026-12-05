#!/usr/bin/env bash
# 用語集（docs/src/glossary.md）の項ごとの小さな図（docs/src/figures/call-mini.svg を include し、その項の分を青くする）が、
# 1 回の内訳の図（<figure id="fig-call">）とずれていないかを見る（t-mhus）。
#   1. 小さな図の分（class が seg-<鍵> の物）ごとに、名（class が lbl-<鍵> の text）が 1 つある
#   2. 小さな図の名が、みな 1 回の内訳の図の text の頭に在り、並びも同じ（図の分け方を片方だけ替えると落ちる）
#   3. glossary.md の hl-<鍵>（青くする分）は、みな小さな図に在る鍵で、小さな図の鍵はみな 1 度ずつ使われる
#   4. hl-<鍵> の figure は、小さな図を include している
# 1 つでも外れれば、何が合わないかを出して exit 1。
# 使い方: ci/check-glossary-figures.sh [glossary.md の path] [小さな図の path]
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
doc=${1:-$root/docs/src/glossary.md}
mini=${2:-$root/docs/src/figures/call-mini.svg}

python3 - "$doc" "$mini" <<'PY'
import re, sys

doc_path, mini_path = sys.argv[1], sys.argv[2]
doc = open(doc_path, encoding='utf-8').read()
mini = open(mini_path, encoding='utf-8').read()
errors = []

segs = re.findall(r'class="seg seg-([a-z0-9-]+)"', mini)
labels = dict(re.findall(r'<text class="lbl lbl-([a-z0-9-]+)"[^>]*>([^<]+)</text>', mini))
if not segs:
    errors.append(f'{mini_path}: 分（class="seg seg-<鍵>"）が 1 つも無い')
for key in segs:
    if key not in labels:
        errors.append(f'{mini_path}: 分 seg-{key} の名（class="lbl lbl-{key}" の text）が無い')

m = re.search(r'<figure id="fig-call">(.*?)</figure>', doc, re.S)
if not m:
    errors.append(f'{doc_path}: 1 回の内訳の図（<figure id="fig-call">）が無い')
else:
    texts = [t.strip() for t in re.findall(r'<text[^>]*>([^<]*)</text>', m.group(1))]
    last = -1
    for key in segs:
        name = labels.get(key)
        if name is None:
            continue
        hit = next((i for i, t in enumerate(texts) if t.startswith(name)), None)
        if hit is None:
            errors.append(f'小さな図の分「{name}」（{key}）が、1 回の内訳の図の text に無い')
        elif hit < last:
            errors.append(f'小さな図の分「{name}」（{key}）の並びが、1 回の内訳の図と違う')
        else:
            last = hit

figs = re.findall(r'<figure class="hl-([a-z0-9-]+)"[^>]*>(.*?)</figure>', doc, re.S)
used = [k for k, _ in figs]
for key, body in figs:
    if key not in segs:
        errors.append(f'{doc_path}: hl-{key} は、小さな図に無い分')
    if '{{#include figures/call-mini.svg}}' not in body:
        errors.append(f'{doc_path}: hl-{key} の figure が、小さな図を include していない')
for key in segs:
    n = used.count(key)
    if n != 1:
        errors.append(f'{doc_path}: 小さな図の分 {key} を青くする figure が {n} 個（1 個のはず）')

if errors:
    for e in errors:
        print('NG:', e, file=sys.stderr)
    sys.exit(1)
print(f'OK: 小さな図の分 {len(segs)} つが、1 回の内訳の図と合い、項ごとに 1 度ずつ使われている')
PY
