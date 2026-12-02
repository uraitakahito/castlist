#!/usr/bin/env bash
# 出した版を書き写した所（README.md・本の index.md・run.md）の版が、Cargo.toml の版と同じかを見る。
# release の手順（docs/src/release.md）の 1 で、版を上げる PR に書き写すのを忘れると、ここで落ちる（2.2.2 を出した後も
# run.md・index.md が 2.2.1 のまま残った。t-7k6h）。
#   見る形: image の名 `castlist:v<版>`（版は数字で始まる物。`v<version>` のような置き字は見ない）と、行の頭の `v<版> を出した`
#   1. 当たった版が、みな Cargo.toml の初めの `version = "…"` の行の値と同じ
#   2. 見る file のどれにも、当たる物が 1 つはある（書き写す所を消して、確かめが空振りするのを止める）
# Cargo.toml の版が pre-release（`-` の付く物。rc など）の時は見ない（docs は、Product Manager が起こす、出した版を指したままにする）。
# 1 つでも外れれば、file と行を出して exit 1。
# 使い方: ci/check-docs-version.sh [Cargo.toml の path] [file…]（既定は repo の Cargo.toml と README.md・docs/src/index.md・docs/src/run.md）
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cargo=${1:-$root/Cargo.toml}
[ "$#" -gt 0 ] && shift
if [ "$#" -eq 0 ]; then
  set -- "$root/README.md" "$root/docs/src/index.md" "$root/docs/src/run.md"
fi

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$cargo" | head -1)
if [ -z "$version" ]; then
  echo "NG: $cargo に \`version = \"…\"\` の行が無い" >&2
  exit 1
fi
case $version in
*-*)
  echo "ok: Cargo.toml の版 ${version} は pre-release なので、書き写した版は見ない"
  exit 0
  ;;
esac

python3 - "$version" "$@" <<'PY'
import re, sys

version, files = sys.argv[1], sys.argv[2:]
pattern = re.compile(r'castlist:v(\d[0-9A-Za-z.-]*)|^v(\d[0-9A-Za-z.-]*) を出した')
bad = []
for path in files:
    found = 0
    for n, line in enumerate(open(path, encoding='utf-8'), 1):
        for m in pattern.finditer(line):
            found += 1
            got = m.group(1) or m.group(2)
            if got != version:
                bad.append(f'{path}:{n}: 版が {got}（Cargo.toml は {version}）: {line.strip()[:120]}')
    if found == 0:
        bad.append(f'{path}: 出した版を書いた所（castlist:v<版> か、行の頭の v<版> を出した）が無い')
for b in bad:
    print(b, file=sys.stderr)
if bad:
    print(f'NG: 書き写した版が Cargo.toml の版 {version} と合わない（上の行）。release の手順（docs/src/release.md）の 1 で、版を上げる PR に一緒に直す', file=sys.stderr)
    sys.exit(1)
print(f'ok: 書き写した版は、みな Cargo.toml の版 {version} と同じ')
PY
