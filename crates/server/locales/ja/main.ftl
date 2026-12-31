# castlist が外に出す文（日本語）。鍵は `<所>-<中身>`。英語は ../en/main.ftl（同じ鍵と、同じ値の名を持つ。試験が見る）。
# 日本語の字は、roster とメンバーが読む。字を替える時は、CHANGELOG に書く（roster は、いつも日本語を頼む）。

## 守りの層（src/guard.rs）

guard-host = Host は 127.0.0.1 か localhost だけを受ける
guard-origin = browser の中のページからは書けない
guard-timeout-seconds = 時間がかかりすぎた（{ $n } 秒）。少し待ってから送り直す
guard-timeout-ms = 時間がかかりすぎた（{ $n } ms）。少し待ってから送り直す
guard-too-large = 本文は { $mib } MiB まで
guard-unreadable-body = 本文を読めない

## どの操作にも共通の誤り（src/errors.rs）

internal = castlist の中で失敗した（記録を見る）
busy = 混んでいる。少し待ってから送り直す

## セッション（src/session.rs・lineage.rs・session_settings.rs・register.rs）

session-not-found = セッション { $id } は無い
register-needs-binding = bindings に 1 つ以上（初めの物が鍵）
setting-time-range = time は 0001 年から 9999 年までの時刻

## 引数の時刻と絞り（src/lib.rs）

time-range = { $name } は 0000 年から 9999 年までの時刻
only-true = { $name } は true だけ（絞らないなら付けない）
query-name-removed = 引数 { $old } は 5.0.0 で消した（前の名）。{ $new } を使う
sent-at-out-of-range = sentAt が扱える時刻の外

## セッションの検索（src/list_sessions.rs）

sessions-need-filter = 絞る条件を 1 つ以上付ける（label・binding・activeFrom・activeTo・active=true・model・effort・launchedBy・skewed のどれか）
sessions-at-needs-binding = at は binding と一緒に付ける（稼働した期間で探すなら activeFrom・activeTo）
sessions-token-other-order = nextToken は、同じ sort と order の答えの物を渡す

## ページの印（src/token.rs）。検索の名は、言語で語順が違うので、検索ごとに文を分ける

token-broken = nextToken が読めない（前の答えの nextToken を、そのまま渡す）
token-other-sessions = nextToken が読めない（セッションの検索の nextToken ではない）
token-other-events = nextToken が読めない（出来事の検索の nextToken ではない）
token-other-settings = nextToken が読めない（model と effort の検索の nextToken ではない）
token-other-usage = nextToken が読めない（使用量の検索の nextToken ではない）
token-other-work = nextToken が読めない（仕事の出来事の検索の nextToken ではない）

## 出来事・線・model と effort・使用量・仕事の出来事を足す（src/event.rs・db.rs・usage.rs・list_usage.rs・work.rs・list_work.rs）

event-detail-object = detail は JSON の物（{"{"}…{"}"}）
ref-not-found = { $field } のセッション（{ $ref }）が、出し手 { $issuer } の鍵の付随する id に無い
conflict-event = 同じ id（{ $id }）の出来事が、違う中身で既にある
conflict-link = 同じ id（{ $id }）の線が、違う中身で既にある
conflict-setting = 同じ id（{ $id }）の model と effort が、違う中身で既にある
conflict-usage = 同じ id（{ $id }）のトークンの使用量が、違う中身で既にある
conflict-work = 同じ id（{ $id }）の仕事の出来事が、違う中身で既にある
link-same-session = from と to が同じセッション（{ $session }）
link-already-launched = { $session } は、もう別の線で起こされている
usage-span-too-long = from から to までは 31 日まで
usage-from-after-to = fromAt（{ $fromAt }）は、toAt（{ $toAt }）より後にしない
usage-not-same-hour = fromAt（{ $fromAt }）と toAt（{ $toAt }）は、同じ UTC の時（年月日と時が同じ）の内にする
usage-bucket-twice = buckets に、同じ bucket（{ $bucket }）が 2 つある
usage-bucket-sum = buckets の { $name } の和（{ $sum }）が、行の { $name }（{ $row }）と合わない
usage-cost-parts-partial = 額の内訳（inputCostMicroUsd・outputCostMicroUsd・cacheReadCostMicroUsd・cacheWrite5mCostMicroUsd・cacheWrite1hCostMicroUsd）は、5 つみな付けるか、みな付けない（無い物: { $missing }）
usage-cost-parts-sum = 額の内訳の和（{ $sum }）が、行の costMicroUsd（{ $row }）と合わない
usage-long-partial = 長い入力の割増（longRequestCount・longExtraCostMicroUsd）は、2 つとも付けるか、2 つとも付けない（無い物: { $missing }）
usage-long-threshold-alone = longThresholdTokens は、longRequestCount・longExtraCostMicroUsd と一緒にだけ付ける
usage-long-over-row = { $name }（{ $value }）が、行の { $rowName }（{ $row }）を越える
usage-long-extra-without-count = longRequestCount が 0 の行の longExtraCostMicroUsd（{ $extra }）は 0 にする
usage-long-threshold-missing = longRequestCount が 1 以上（{ $count }）の行には、longThresholdTokens が要る
work-span-too-long = from から to までは 31 日まで
work-field-required = kind が { $kind } の行には、{ $field } が要る
work-field-not-allowed = { $field } は、kind が { $allowed } の行にだけ付ける（この行の kind は { $kind }）
work-target-kind-without-target = targetKind は、target と一緒にだけ付ける
work-occurred-in-future = occurredAt（{ $occurredAt }）が、castlist の受けた時刻（{ $receivedAt }）より 5 分を越えて後（起きた時刻は、送り手の時計の今までの時刻にする）

## リクエストの間隔と cache（PutRequestInterval・GetRequestIntervalFrame）
conflict-request-interval = 同じ id（{ $id }）のリクエストの間隔と cache の行が、違う中身で既にある
conflict-wait = 同じ id（{ $id }）の待ちが、違う中身で既にある
conflict-wait-n = セッション { $by } の待ちの番号 { $n } は、別の id で既にある
request-interval-at-in-future = at（{ $at }）が、castlist の受けた時刻（{ $receivedAt }）より 5 分を越えて後（リクエストの時刻は、送り手の時計の今までの時刻にする）
request-interval-span-too-long = from から to までは 31 日まで

## 使用量・出来事・仕事の frame（GetUsageFrame）
usage-frame-table-unknown = table は usage・events・work のどれか
usage-frame-span-too-long = from から to までは 366 日まで
usage-frame-next-broken = next が読めない（前の答えの next を、そのまま渡す）
usage-frame-next-other = next が読めない（同じ table の答えの next ではない）

## 道具の呼び（POST /v1/logs・GetToolUseFrame）
logs-unsupported-type = OTLP/HTTP の JSON（Content-Type: application/json）だけを受ける（protobuf は受けない）
logs-unsupported-encoding = 圧縮した本文は受けない（Content-Encoding は identity だけ）
logs-unreadable-json = 本文を OTLP の JSON（ExportLogsServiceRequest）として読めない
logs-rejected = 形の読めない記録か、受けた時刻より 5 分を越えて後の記録を { $count } 件、足さなかった
tool-use-span-too-long = from から to までは 31 日まで
frame-next-broken = next が読めない（前の答えの next を、そのまま渡す）
frame-next-other = next が読めない（同じ frame・同じ from と to の答えの next ではない）
frame-next-changed = 読む間に窓の列か数（ラベルの鍵・unboundRows）が替わった。next を付けずに初めから読み直す
frame-too-wide = 列の記述と初めの 1 行だけで答えの上限（3.5 MiB）を越える。窓を狭める

## 手の道（src/hand.rs）

backup-from-page = browser の中のページからのバックアップの頼みは受けない

## 起こす binary（src/main.rs）。頼みが無いので、環境の言語（LC_ALL → LC_MESSAGES → LANG）で出す

usage = 使い方: castlist-server（環境変数 CASTLIST_DB・CASTLIST_LISTEN で起きる）
