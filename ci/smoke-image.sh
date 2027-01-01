#!/usr/bin/env bash
# image が、空の image の中で起き、/healthz に答え、外の Host と browser からの書き込みを断り、
# 前の画面の道が無く（404）、止める合図で自分から終わり、起こし直しても答えるかを見る。
# API は /api の下で、断る答えは restJson1 の形（X-Amzn-Errortype）。
# 登録して出来事を足し、読み返し、起こし直した後も同じ物が読めるかも見る。
# 使い方: ci/smoke-image.sh <image>
# container の名は smoke-castlist にする（castlist の設定の「PM だけ」の match（--name castlist など）に当てないため）。
# 手元で流す時は、名と port を SMOKE_NAME・SMOKE_PORT で替えられる（既定は smoke-castlist と 18802）。
set -euo pipefail

usage='使い方: ci/smoke-image.sh <image>'
image=${1:?$usage}
if [ $# -ne 1 ]; then
  echo "$usage" >&2
  exit 2
fi
here=$(cd "$(dirname "$0")" && pwd)
name=${SMOKE_NAME:-smoke-castlist}
port=${SMOKE_PORT:-18802}
url=http://127.0.0.1:$port
tmp=${RUNNER_TEMP:-/tmp}

up() {
  for _ in $(seq 1 40); do
    if curl -fsS "$url/healthz"; then return; fi
    sleep 0.5
  done
  return 1
}
# 後片付け: container と volume を消す（落ちた時は、消す前に log を出す）。$name-prev は、出したバージョンが書く段の物。
cleanup() {
  for c in "$name" "$name-prev"; do
    if docker inspect "$c" >/dev/null 2>&1; then docker logs "$c" || true; fi
    docker rm -f "$c" >/dev/null 2>&1 || true
    docker volume rm "$c-data" >/dev/null 2>&1 || true
  done
}
trap cleanup EXIT

docker run -d --name "$name" -p "127.0.0.1:$port:8080" -v "$name-data:/data" "$image"
up | tee "$tmp/healthz.json"
grep -q '"status":"ok"' "$tmp/healthz.json"
code() { curl -s -o /dev/null -w '%{http_code}' "$@"; }
test "$(code -H 'Host: evil.example' "$url/healthz")" = 403
test "$(code -X POST -H 'Origin: https://evil.example' --data '{}' "$url/api/sessions")" = 403
# 断る答えは、生成した層の誤りと同じ restJson1 の形（header に型の名・本文は JSON の message）。
for header in 'Host: evil.example' 'Origin: https://evil.example'; do
  curl -s -D "$tmp/forbidden-head.txt" -o "$tmp/forbidden.json" -X POST -H "$header" --data '{}' "$url/api/sessions"
  tr -d '\r' <"$tmp/forbidden-head.txt" | grep -qix 'x-amzn-errortype: forbidden'
  jq -e '.message | length > 0' "$tmp/forbidden.json" >/dev/null
done
# 画面は無い（2.0.0 で外した。画面は lightboard が出す）。前の画面の道は、どれも 404 で、HTML を返さない。
for path in / /actors/019a0000-0000-7000-8000-000000000001 /graph/timeline /graph/network /static/site.css /static/network.js; do
  test "$(curl -s -D "$tmp/gone-head.txt" -o /dev/null -w '%{http_code}' "$url$path")" = 404
  if tr -d '\r' <"$tmp/gone-head.txt" | grep -qiE '^content-type: text/html|^content-security-policy:'; then
    echo "NG: $path が HTML か CSP を返した" >&2
    exit 1
  fi
done
# 書いて読み返す。
# 登録（201）・出来事（201、同じ本文の送り直しは 200）・GetSession に出来事が付く。
json='Content-Type: application/json'
sent=2026-01-01T00:00:00Z
register="{\"issuer\":\"smoke\",\"kind\":\"ai\",\"namePrefix\":\"se\",\"bindings\":[{\"type\":\"claude.session\",\"value\":\"smoke-1\"}],\"sentAt\":\"$sent\"}"
test "$(curl -s -o "$tmp/session.json" -w '%{http_code}' -X POST -H "$json" --data "$register" "$url/api/sessions")" = 201
jq -e '.session.name == "se.1" and .created == true' "$tmp/session.json" >/dev/null
session=$(jq -r '.session.id' "$tmp/session.json")
event="{\"issuer\":\"smoke\",\"by\":\"claude.session:smoke-1\",\"type\":\"entered\",\"detail\":{\"source\":\"smoke\"},\"sentAt\":\"$sent\"}"
test "$(code -X PUT -H "$json" --data "$event" "$url/api/events/smoke-e-1")" = 201
test "$(code -X PUT -H "$json" --data "$event" "$url/api/events/smoke-e-1")" = 200
read_back() {
  curl -fsS -o "$tmp/read.json" "$url/api/sessions/$session"
  jq -e '.name == "se.1" and .state.present == true and [.events[].id] == ["smoke-e-1"] and .events[0].detail.source == "smoke"' \
    "$tmp/read.json" >/dev/null
}
read_back
# タイムラインを描く元の値（GetTimeline。1.1.0 から）: 点と、書いた出来事と、model と effort の並びが返る。
curl -fsS -o "$tmp/timeline.json" "$url/api/timeline"
jq -e --arg id "$session" '[.nodes[].id] == [$id] and .edges == [] and [.events[] | .sessionId + ":" + .type] == [$id + ":entered"] and .events[0].inferred == false and (.settings | type) == "array"' \
  "$tmp/timeline.json" >/dev/null
# トークンの使用量（PutUsage・ListUsage。2.1.0 から）: 1 行足して（201、同じ本文の送り直しは 200）、窓で読み返す。
usage="{\"issuer\":\"smoke\",\"by\":\"claude.session:smoke-1\",\"model\":\"claude-opus-5-5\",\"speed\":\"standard\",\"serviceTier\":\"standard\",\"fromAt\":\"2026-01-01T00:05:00Z\",\"toAt\":\"2026-01-01T00:40:00Z\",\"apiRequestCount\":2,\"inputTokens\":10,\"outputTokens\":20,\"cacheReadTokens\":30,\"cacheWrite5mTokens\":0,\"cacheWrite1hTokens\":40,\"webSearchRequests\":0,\"webFetchRequests\":0,\"costMicroUsd\":7,\"peakTotalInputTokens\":80,\"buckets\":[{\"bucket\":0,\"apiRequestCount\":2,\"costMicroUsd\":7}],\"sentAt\":\"$sent\"}"
test "$(code -X PUT -H "$json" --data "$usage" "$url/api/usage/smoke-u-1")" = 201
test "$(code -X PUT -H "$json" --data "$usage" "$url/api/usage/smoke-u-1")" = 200
curl -fsS -o "$tmp/usage.json" "$url/api/usage?from=2026-01-01T00:00:00Z&to=2026-01-01T01:00:00Z"
jq -e --arg id "$session" '[.usage[] | .id + ":" + .sessionId + ":" + (.apiRequestCount | tostring)] == ["smoke-u-1:" + $id + ":2"] and [.sessions[].id] == [$id]' \
  "$tmp/usage.json" >/dev/null
# 止める合図（SIGTERM）で、自分から終わるか（PID 1 は受け口が無いと合図を無視する）。
docker stop "$name"
test "$(docker inspect -f '{{.State.ExitCode}}' "$name")" = 0
docker start "$name"
up
# 終わり方の印（volume の logs/）: 止める合図で止めた後の起動は「きれいに止まった」と出す。
# （grep -q に pipe でつながない: grep が先に終わると、書く側が SIGPIPE で落ち、pipefail で全体が落ちる）
logs=$(mktemp)
docker logs "$name" >"$logs" 2>&1
grep -q 'previous: stopped cleanly (' "$logs"
# 合図なしで切った（SIGKILL）後の起動は「停止の印なし」と、最後に生きていた時刻を出す。
docker kill "$name"
docker start "$name"
up
docker logs "$name" >"$logs" 2>&1
grep -q 'previous: no stop mark (.*; last alive 20' "$logs"
# 残した記録は、止めずに読める。起こし直す前の問い合わせの行も、時刻つきで残っている。
curl -fsS -o "$logs" "$url/api/logs"
grep -q ' start version=' "$logs"
grep -q 'uri=/healthz' "$logs"
rm -f "$logs"
# 起こし直した後も、volume の DB に書いた物が読める。
read_back
# 出したバージョン（v1.0.0。release の本文の digest で固める）が書いた volume を、この image で開いて読めるか
# （バージョンを上げる時の形。移行の file を替えると、ここで断られる）。port は同じ物を使うので、先の container は止める。
docker stop "$name" >/dev/null
released=ghcr.io/uraitakahito/castlist@sha256:ae9ebbe8371f4f3abd5d4d8121c15aa43ce57d06e0466e61f9e8006c2a20b05d
docker run -d --name "$name-prev" -p "127.0.0.1:$port:8080" -v "$name-prev-data:/data" "$released"
up
# v1.0.0 には /api/sessions が無いので、そのバージョンの路（/api/actors）と欄（actor）で登録する（5.0.0 で消した前の名「アクター」の操作）。
test "$(curl -s -o "$tmp/session.json" -w '%{http_code}' -X POST -H "$json" --data "$register" "$url/api/actors")" = 201
session=$(jq -r '.actor.id' "$tmp/session.json")
test "$(code -X PUT -H "$json" --data "$event" "$url/api/events/smoke-e-1")" = 201
docker stop "$name-prev" >/dev/null
docker rm "$name-prev" >/dev/null
docker run -d --name "$name-prev" -p "127.0.0.1:$port:8080" -v "$name-prev-data:/data" "$image"
up
read_back
echo "image は動く: ${image}"
