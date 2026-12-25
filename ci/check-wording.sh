#!/usr/bin/env bash
# 公開する字（README・CHANGELOG・本の docs/src）に、読む人の環境や、ある人の手元を前提にした言い方が無いかを見る。
# castlist はどの環境でも動かせる物として公開するので、「この Mac」のように 1 台を指す字や、ある人の home の path を書かない。
# 鍵と値の組（API の labels）は「ラベル」と呼ぶ。前の呼び方の「札」は書かない（Product Manager の答え）。
# 画面の字の決まり（稼働中・停止など）は、画面と一緒に callboard に移した（callboard の ci/check-wording.sh）。
# データの名は「トークンの使用量」。前の呼び方の「費え」は書かない（Product Manager の答え。t-5dhg）。
# 「費え」は、出した版の記録（CHANGELOG.md の前の節と、替えたことを書く節）に残るので、CHANGELOG.md では見ず、
# 言い替えの元の定義（model/model。コメントが SDK と、lightboard・roster・artifact-shelf・message-records の写しへ広がる）でも見る。
# 「札」も、定義（model/model）とコード（crates。定義から作る骨と試験を含む）の注釈で見る。注釈は SDK と生成した client に
# 広がるため。出した移行の file（crates/server/migrations）は替えると試験（migrations.rs）が落ちるので見ない。
# 用語集（glossary.md と断片の glossary/）では、API にリクエストを送る側を「Claude Code」と書く。roster の中の言葉の「席」は
# 外の読み手に通じないので書かない（Product Manager の答え。t-mhus）。断片は OpenMetadata から引く物なので、当たれば正本を直す。
# 「席」は、用語集の外でも書かない。roster は「席」を「担当」と「アクター」に言い替え（roster の t-mmen。この repo は t-m63k）、
# さらに「担当」を「メンバー」、「アクター」を「セッション」に言い替えた（t-2gjz。castlist 4.1.0。Claude Code の session 1 つは
# 「セッション」。Claude Code が付ける id は「Claude Code の session id」と書く）。CHANGELOG.md は出した版の記録に残りうるので見ず、
# 「札」と同じく model/model と crates の注釈も見る。
# 「アクター」「担当」も、「席」と同じ所（CHANGELOG.md を除く字・model/model・crates の *.rs・*.ftl）で書かない。ただし前の名を述べる
# 鉤括弧の形（「アクター」「担当」の 2 つの字だけ。例: 前の名は「アクター」）は通す。
# 英語の名（actor・ActorId など）は、5.0.0 で API から消したので、定義（*.smithy。model/model と引数の file）で見る。ただし 3.3.0 より
# 前の盤の path（`/actors/{id}`）は、callboard が送り直す前の道を述べる字なので通す。crates は見ない（ページの印の頭
# `actors` が残る）。
# prompt cache の前の呼び方「取り置き」は書かない（cache と書く。4.0.0 で操作の名も「リクエストの間隔と cache」に替えた。t-wbzy）。
# CHANGELOG.md・出した移行の file（crates/server/migrations）は「費え」「席」と同じ訳で見ない。用語集の断片（docs/src/glossary/）も見る
# （正本の OpenMetadata を直し、glossary v11 で引き直した。t-wbzy）。model/model と crates の注釈も見る。
# 用語集の枝を先に置き、用語集で当たった時だけ詳しい文を出す（callboard の ci/check-wording.sh と同じ形）。
# 見る形: 語の Mac（macOS は当てない）・/Users/<名>・札・費え（CHANGELOG.md を除き、model/model も）・席（用語集・CHANGELOG.md を除く字・model/model・crates）・
#   取り置き（CHANGELOG.md を除く字・model/model・crates の *.rs・*.ftl）・鉤括弧の外のアクター・担当（席と同じ所）・
#   定義（*.smithy）の英語の名 actor・コンピューターを指す「機械」（を動かす機械・この機械・同じ機械・機械の中・外・負荷。取り置きと同じ所）
# 1 つでも当たれば、file と行を出して exit 1。
# 使い方: ci/check-wording.sh [path…]（既定は README.md・CHANGELOG.md・docs/src。「費え」は model/model も、「札」は model/model と crates も、「席」「アクター」「担当」は model/model と crates（*.rs・*.ftl）も、英語の名 actor は *.smithy だけ）
set -euo pipefail

if [ "$#" -eq 0 ]; then
  root=$(cd "$(dirname "$0")/.." && pwd)
  set -- "$root/README.md" "$root/CHANGELOG.md" "$root/docs/src"
  model="$root/model/model"
  code="$root/crates"
fi

files=$(find "$@" -type f | LC_ALL=C sort)
if [ -z "$files" ]; then
  echo "NG: 見る file が無い: $*" >&2
  exit 1
fi

# shellcheck disable=SC2086
if grep -nE '(^|[^A-Za-z])Mac([^A-Za-z]|$)|/Users/[A-Za-z]|札' $files >&2; then
  echo "NG: 公開する字に、1 台の環境やある人の手元を指す言い方か、前の呼び方「札」がある（上の行）。「castlist を動かす環境」「host」のように、どの環境でも通じる言い方にし、鍵と値の組は「ラベル」と書く" >&2
  exit 1
fi
if [ -n "${code-}" ]; then
  if find "$model" "$code" -type f \( -name '*.smithy' -o -name '*.rs' -o -name '*.sql' \) -not -path "$code/server/migrations/*" -print0 \
    | LC_ALL=C sort -z | xargs -0 grep -Hn '札' >&2; then
    echo "NG: 定義かコードの注釈に、前の呼び方「札」がある（上の行）。鍵と値の組は「ラベル」と書く（定義を替えたら ci/gen.sh で骨も作り直す）" >&2
    exit 1
  fi
fi
glossary=$(printf '%s\n' "$files" | grep -E '(^|/)glossary(\.md$|/)' || true)
# shellcheck disable=SC2086
if [ -n "$glossary" ] && grep -Hn '席' $glossary >&2; then
  echo "NG: 用語集に「席」がある（上の行）。API にリクエストを送る側は「Claude Code」と書く（断片の字なら、正本の OpenMetadata を直して glossary の版を引き直す）" >&2
  exit 1
fi
rest=$(printf '%s\n' "$files" | grep -vE '(^|/)CHANGELOG\.md$' || true)
if [ -n "${model-}" ]; then
  rest=$(printf '%s\n%s\n' "$rest" "$(find "$model" -type f | LC_ALL=C sort)" | grep -v '^$')
fi
# shellcheck disable=SC2086
if [ -n "$rest" ] && grep -Hn '席' $rest >&2; then
  echo "NG: 公開する字に、前の呼び方「席」がある（上の行）。人・物は「メンバー」、Claude Code の session 1 つは「セッション」と書く（roster と同じ呼び名。t-2gjz）" >&2
  exit 1
fi
if [ -n "${code-}" ]; then
  if find "$code" -type f \( -name '*.rs' -o -name '*.ftl' \) -not -path "$code/server/migrations/*" -print0 \
    | LC_ALL=C sort -z | xargs -0 grep -Hn '席' >&2; then
    echo "NG: コードの注釈か server の字（*.ftl）に、前の呼び方「席」がある（上の行）。人・物は「メンバー」、Claude Code の session 1 つは「セッション」と書く" >&2
    exit 1
  fi
fi
# 「アクター」「担当」: 前の名を述べる鉤括弧の形（「アクター」「担当」）を除いてから見る。
old_names() {
  LC_ALL=C perl -ne 'my $t = $_; $t =~ s/「(?:アクター|担当)」//g; print "$ARGV:$.:$_" if $t =~ /アクター|担当/; close ARGV if eof' "$@"
}
# shellcheck disable=SC2086
if [ -n "$rest" ] && [ -n "$(old_names $rest)" ]; then
  # shellcheck disable=SC2086
  old_names $rest >&2
  echo "NG: 公開する字に、前の呼び方「アクター」か「担当」がある（上の行）。Claude Code の session 1 つは「セッション」、人・物は「メンバー」と書く（前の名を述べる時は「アクター」「担当」と鉤括弧で囲む。t-2gjz）" >&2
  exit 1
fi
if [ -n "${code-}" ]; then
  code_files=$(find "$code" -type f \( -name '*.rs' -o -name '*.ftl' \) -not -path "$code/server/migrations/*" | LC_ALL=C sort)
  # shellcheck disable=SC2086
  if [ -n "$code_files" ] && [ -n "$(old_names $code_files)" ]; then
    # shellcheck disable=SC2086
    old_names $code_files >&2
    echo "NG: コードの注釈か server の字（*.ftl）に、前の呼び方「アクター」か「担当」がある（上の行）。Claude Code の session 1 つは「セッション」、人・物は「メンバー」と書く（定義から作る骨は ci/gen.sh で作り直す）" >&2
    exit 1
  fi
fi
# 英語の名 actor: 定義（*.smithy）だけで、前の盤の path（`/actors/{id}`）を除いてから見る（extractor などの語の中は当てない）。
smithy=$(printf '%s\n' "$rest" | grep -E '\.smithy$' || true)
english_names() {
  LC_ALL=C perl -ne 'my $t = $_; $t =~ s{`/actors/\{id\}`}{}g; print "$ARGV:$.:$_" if $t =~ /(?<![A-Za-z])[Aa]ctor/; close ARGV if eof' "$@"
}
# shellcheck disable=SC2086
if [ -n "$smithy" ] && [ -n "$(english_names $smithy)" ]; then
  # shellcheck disable=SC2086
  english_names $smithy >&2
  echo "NG: 定義（*.smithy）に、前の名の英語 actor がある（上の行）。5.0.0 で消した名なので、session・sessionId・Session… と書く（定義を替えたら ci/gen.sh で骨も作り直す）" >&2
  exit 1
fi
# shellcheck disable=SC2086
if [ -n "$rest" ] && grep -Hn '費え' $rest >&2; then
  echo "NG: 公開する字に、前の呼び方「費え」がある（上の行）。「トークンの使用量」と書く" >&2
  exit 1
fi
# shellcheck disable=SC2086
if [ -n "$rest" ] && grep -Hn '取り置き' $rest >&2; then
  echo "NG: 公開する字に、前の呼び方「取り置き」がある（上の行）。prompt cache は「cache」と書く（定義を替えたら ci/gen.sh で骨も作り直す）" >&2
  exit 1
fi
if [ -n "${code-}" ]; then
  if find "$code" -type f \( -name '*.rs' -o -name '*.ftl' \) -not -path "$code/server/migrations/*" -print0 \
    | LC_ALL=C sort -z | xargs -0 grep -Hn '取り置き' >&2; then
    echo "NG: コードの注釈か server の字（*.ftl）に、前の呼び方「取り置き」がある（上の行）。prompt cache は「cache」と書く" >&2
    exit 1
  fi
fi
# コンピューターを指す「機械」: 「castlist を動かす環境」「host」と書く（t-3xtr）。機械的・機械で決まる などは当てない。
machine='を動かす機械|この機械|同じ機械|機械の(中|外|負荷)'
machine_msg="公開する字に、コンピューターを指す「機械」がある（上の行）。「castlist を動かす環境」「host」のように、どの環境でも通じる言い方にする（t-3xtr）"
# shellcheck disable=SC2086
if [ -n "$rest" ] && grep -HnE "$machine" $rest >&2; then
  echo "NG: $machine_msg" >&2
  exit 1
fi
if [ -n "${code-}" ]; then
  if find "$code" -type f \( -name '*.rs' -o -name '*.ftl' \) -not -path "$code/server/migrations/*" -print0 \
    | LC_ALL=C sort -z | xargs -0 grep -HnE "$machine" >&2; then
    echo "NG: コードの注釈か server の字（*.ftl）に、コンピューターを指す「機械」がある（上の行）。「castlist を動かす環境」「host」と書く（定義を替えたら ci/gen.sh で骨も作り直す）" >&2
    exit 1
  fi
fi
echo "ok: 公開する字に、1 台の環境やある人の手元を指す言い方と「札」「費え」「席」「取り置き」と、鉤括弧の外の「アクター」「担当」と、定義の英語の名 actor と、コンピューターを指す「機械」は無い"
