# API

API は Smithy の定義（`model/`）から作る。protocol は `aws.protocols#restJson1` で、本文はどれも JSON。道は `/api/` の下で、`/healthz` だけは外。host（castlist を動かす環境）の外からは届かない。`Host` が `127.0.0.1`・`localhost` でない要求と、`Origin` の付いた書く要求は 403（browser で開いたほかのページからの読み書きを断る物。同じ network の container は `Host: 127.0.0.1` で読み書きできる。[動かす](run.md) の「同じ network の container からは届く」）。

- セッションは、鍵の付随する id（`種類:値`。例 `claude.session:5f0c…`・`tpm.person:pm`）で指す。本当の id への引き当ては castlist がする。値には `:` があってよい（初めの `:` で分ける）。
- 定義の形の名は `ai.castlist`（castlist の操作）と `ai.common`（`model/model/common.smithy`。artifact-shelf・message-records（前の名 pagetray）と共に使う誤り・時刻・ページ送りの形）。

## 共通の決まり

| 決まり | 形 |
|---|---|
| 欄の名 | camelCase（`sentAt`・`receivedAt`・`clockSkew`・`asOf`・`sessionId`・`namePrefix`） |
| 時刻 | RFC 3339 の UTC（末尾 `Z`。`ai.common#DateTime`）。Smithy の `date-time` は時差の付いた時刻（`+09:00`）を受けず、400 `SerializationException` で断る。送り手の時刻（`sentAt`）は UTC に直して残す。castlist が受けた時刻（`receivedAt`）は UTC・ミリ秒まで。答えの時刻はマイクロ秒まで書ける形（Smithy の `date-time` の書き方。残す字は切らない） |
| 誤り | 誤りの種類は header `X-Amzn-Errortype`（定義の型の名）で、訳は本文の `message`。定義に書いた型だけ: 400 `ValidationException`（欄の path と訳）・404 `NotFound`・409 `Conflict`・500 `InternalError`（server の中の失敗。訳は記録に書き、答えは決まった字。送り直しても直らないので `@retryable` は付けない）・503 `Unavailable`（混んでいる・時間切れ。`@retryable`）。読めない本文と時刻は、生成した層が 400 `SerializationException`。知らない道は、生成した層が 404 `UnknownOperationException`（道は在るが method の違う物は 405）。守りの層が断る 403 `Forbidden`・413 `PayloadTooLarge`・503 `Unavailable`（時間切れ）は、service の `errors` に置き、どの操作の誤りにも入る（下の「守りの層」） |
| 誤りの文の言語 | 誤りの `message` は、頼みの `Accept-Language` の言語で返す（2.2.0 から）。言語は日本語（`ja`）と英語（`en`）。並びを前から見て、初めに当たった物を選ぶ（`ja-JP` は `ja`。重み `;q=` と `q=0` は見ない。header の行が 2 つあれば、初めの行だけを見る）。**header が無い・`*`・どちらでもない言語（`fr` など）は、英語。**日本語で受けるには `Accept-Language: ja` を付ける（roster と lightboard は、いつも言語を付ける）。誤りの種類（`X-Amzn-Errortype`）と状態の数は、言語で変わらない。呼ぶ側は、`message` の字で分けない（字は、言語とバージョンで変わる）。守りの層が断る文も、同じ決まりで返す。生成した層が自分で返す文（定義の形の検査の 400・生成した層が読めない本文・知らない道）は、いつも英語（同じ 400 `SerializationException` でも、守りの層が本文を読み切れない時の文は、頼みの言語）。文は `crates/server/locales/{en,ja}/main.ftl` に在る |
| 書いて足す操作 | 呼ぶ側が id を決める物は `PUT`（`PUT /api/events/{eventId}` など。`@idempotent`）。同じ id・同じ本文は 200、新しく足せば 201、同じ id で本文が違えば 409（前の行はそのまま）。状態の数は `@httpResponseCode` で返し、本文は足した行（同じなら前の行）を GetSession の中の物と同じ形で返す。同じ id かは、本文のセッションを引くより先に見る（引けないセッションでも、同じ id なら 409） |
| 引けないセッション | 本文の `by`・`from`・`to` が出し手の中の鍵で引けない時と、線の `from` と `to` が同じセッションの時は、400 `ValidationException`（訳は `message`） |
| ページ送り | `@paginated`。`maxResults`（1〜1000。既定 100）と、前の答えの `nextToken` をそのまま渡す（中は読まない）。終わりでは `nextToken` が無い |
| 探す答え | どれも `asOf`（読み始める前の castlist の時刻）を付ける |
| 無い値 | 値の無い欄は、欄ごと無い（null は書かない）。`GetRequestIntervalFrame`・`GetToolUseFrame` の `values` の中だけは、無い値を null で書く（列の長さを揃える、heptascope の受け渡しの形） |
| 決まった字の欄 | `kind` などの決まった字は、enum でなく `@pattern` の字で書く（codegen-server 0.1.40 の作る protocol の試験が、要る enum を空の字から作って panic するため。wire の形は同じ） |
| 知らない欄 | restJson1 は本文の知らない欄を読み飛ばす。id を外から紛れ込ませる道は、定義に欄が無いので無い |
| 問い合わせの引数 | 名は camelCase（`activeFrom`・`launchedBy`・`maxResults`・`nextToken`）。値の形（時刻・`鍵:値`・id・決まった字・数の範囲）は生成した層が 400 で断る。restJson1 は知らない引数を読み飛ばし（5.0.0 で消した前の名の引数だけは 400。下の「前の名の操作と欄」）、重ねられない引数を 2 度付ければ初めの物を使う。重ねられるのは list の引数（`label`・`type`）だけ。時刻の引数は DB に残す字（UTC・ミリ秒まで・24 字。ミリ秒より下は切る）に直して比べる |
| 時間 | 1 つの問い合わせは 5 秒まで。過ぎれば 503。書く接続を 2 秒・読む接続を 3 秒待っても空かなければ 503「混んでいる」。どちらも、少し待ってから送り直す |
| 前の名 | 4.1.0 で「アクター」の名を「セッション」（`session`）に替え、5.0.0 で前の名の操作・欄・引数を消した（下の「前の名の操作と欄（5.0.0 で消した）」） |

名の形: issuer・付随する id の種類・ラベルの鍵・model・effort は、英小文字・数字・`-`・`.` で 64 字まで（`Name`）。名の接頭辞は、英小文字・数字・`-` で 32 字まで。値は空でなく、制御文字の無い 256 字まで（`Text`）。送り手の id（出来事・線・model と effort・トークンの使用量・仕事の出来事・リクエストの間隔と cache・待ち）は、空白の無い ASCII の印字できる字で 128 字まで（`SenderId`）。セッションの id は小文字の UUID（`SessionId`）。

## 操作

| 操作 | 道 | 中身 |
|---|---|---|
| `GetHealth` | `GET /healthz` | 動いているかと、castlist の今の時刻 |
| `RegisterSession` | `POST /api/sessions` | セッションの登録 |
| `GetSession` | `GET /api/sessions/{sessionId}` | 1 つのセッションの全部 |
| `ListSessions` | `GET /api/sessions` | セッションを探す（監査の検索） |
| `GetSessionLineage` | `GET /api/sessions/{sessionId}/lineage` | 誰が起動したか・誰を起動したか |
| `ListSessionSettings` | `GET /api/sessions/{sessionId}/settings` | 1 つのセッションの model と effort の全部 |
| `GetSessionSettingAt` | `GET /api/sessions/{sessionId}/settings/at?time=…` | ある時刻に効いていた model と effort |
| `PutEvent` | `PUT /api/events/{eventId}` | 出来事を足す |
| `ListEvents` | `GET /api/events` | 出来事を、セッションをまたいで探す |
| `PutLink` | `PUT /api/links/{linkId}` | 線を足す |
| `PutSetting` | `PUT /api/settings/{settingId}` | model と effort を足す |
| `ListSettings` | `GET /api/settings` | model と effort の行を、セッションをまたいで探す |
| `ResolveSessions` | `POST /api/sessions/resolve` | 鍵の付随する id からセッションを引く |
| `GetGraph` | `GET /api/graph` | 図の点と線 |
| `GetTimeline` | `GET /api/timeline` | タイムラインを描く元の値（図の点と線と、その点の出来事と、model と effort の行の全部。1.1.0 から） |
| `PutUsage` | `PUT /api/usage/{usageId}` | セッションのトークンの使用量を 1 行足す（2.1.0 から） |
| `ListUsage` | `GET /api/usage` | トークンの使用量の行を、セッションをまたいで読む（2.1.0 から） |
| `PutWork` | `PUT /api/work/{workId}` | 仕事の出来事を 1 行足す（3.1.0 から） |
| `ListWork` | `GET /api/work` | 仕事の出来事の行を、セッションをまたいで読む（3.1.0 から） |
| `PutWait` | `PUT /api/waits/{waitId}` | メンバーの待ちを 1 行足す（6.2.0 から）。読むのは `ListSessions` の `include=wait` |
| `PutRequestInterval` | `PUT /api/request-intervals/{intervalId}` | リクエストの間隔と cache を 1 行足す（3.2.0 から） |
| `GetRequestIntervalFrame` | `GET /api/frames/request-intervals` | リクエストの間隔と cache を、heptascope の受け渡しの形（`heptascope/1` の frame）で読む（3.2.0 から） |
| `GetToolUseFrame` | `GET /api/frames/tool-use` | 道具の呼びを、セッションと 1 時間ごとに束ねて、heptascope の受け渡しの形（`heptascope/1` の frame）で読む（3.2.0 から） |
| `GetUsageFrame` | `GET /api/frames/usage` | 使用量・出来事・仕事の表を、heptascope の受け渡しの形（`heptascope/1` の frame）で読む（5.1.0 から） |

### 前の名の操作と欄（5.0.0 で消した）

4.1.0 で、セッションの前の名（「アクター」）を「セッション」（`session`）に替え、前の名の操作・欄・引数を非推奨にした。5.0.0 で、それらを消した。消した物の一覧は CHANGELOG.md の 5.0.0 の節に在る。

- 前の名の操作の道は 404（`UnknownOperationException`）。答えに、前の名の欄は無い。
- 前の名の引数（`ListEvents` の `actor`、`ListUsage`・`ListWork` の `actorId`）は、ほかの知らない引数と違い、400 `ValidationException` で断る（訳に新しい名 `session`・`sessionId` を書く）。読み飛ばすと、前の名で絞ったつもりの呼び手が、絞らない全件を誤りなく受け取るため。
- ページの印（`nextToken`）の中身は替えていない。4.1.x で受けた印も、そのまま使える。
- `GetRequestIntervalFrame`・`GetToolUseFrame` の列は、4.1.0 から `session`・`sessionId`（`entity` は `session`）。
- 一覧の 1 行の `url` の引数は、5.0.0 で `?session=` にした（下の「セッションの一覧の 1 行」の `url`）。
- DB の表と列の名も、5.0.0 の移行 0009 でセッションの名にした（[DB](db.md) の「表」）。

手の道（Smithy の外）: `GET /api/backup`（SQLite の file）・`GET /api/logs`（字）・`POST /v1/logs`（Claude Code の計測の出来事。3.2.0 から）。画面は castlist に無い（2.0.0 で外した。セッションの画面（時系列。セッションの盤も）は、この API を通して画面のサーバー [lightboard](https://github.com/uraitakahito/lightboard) が出す。前の画面の道 `/`・`/actors/{id}`・`/graph/…`・`/static/…` は 404）。

- `GET /api/backup`（`crates/server/src/hand.rs`）: 動かしたまま、揃ったバックアップを 1 つの SQLite の file で返す。DB の隣の一時の file（`<DB>.backup-<pid>-<番号>`）に `VACUUM INTO` で作り、開いてから名を消し、`application/vnd.sqlite3`（`Content-Disposition: attachment; filename="castlist.db"`）で読みながら送る。DB 全体を読むので、重い読みの接続で作る（軽い読みの接続を取らない）。誤りは restJson1 の形の 403 `Forbidden`（下の 1 つ目）・503 `Unavailable`・500 `InternalError`。`(umask 077 && curl -fsS -o ~/castlist-backups/castlist-backup-$(date +%Y%m%d-%H%M).db http://127.0.0.1:8802/api/backup)`（置き場と mode は [動かす](run.md) の「DB のバックアップを取る」）。
  - browser の中のページからの要求（`Origin` が付いた、か `Sec-Fetch-Site` が `none` でない値で付いた）は、バックアップを作る前に 403 `Forbidden` で断る（6.5.1 から。t-99v5。`same-origin`・`same-site` と知らない値も断るのは 6.5.2 から。t-w33t）。GET でも DB をまるごと写す重い仕事なので、ほかの site のページや、127.0.0.1 の別の口のページ（artifact-shelf の置いたページ・lightboard など。site は口を見ないので `same-site` になる）に `<img src="http://127.0.0.1:8802/api/backup">` を繰り返し読ませて、CPU と volume の書き込みを使わせない（中身はそのページから読めない）。browser はページから出した要求に `Sec-Fetch-Site` を必ず付け、ページはそれを替えられない。守りの層は `GET`・`HEAD` の `Origin` を通すので、この道が自分で見る。`curl`・roster は、どちらの header も付けない（今どおり返す）。browser から取れるのは、人が URL を打った時（`Sec-Fetch-Site: none`）だけ。
  - `HEAD` には、バックアップを作らずに状態 200 と header（`Content-Type`・`Content-Disposition`。`Content-Length` は `0`）だけを返す（6.5.1 から。前は GET と同じに作ってから本文を捨てていた）。上の断る形の `HEAD` は 403。
- `GET /api/logs`: 残した記録（終わり方の印と、時刻つきの行）を、古い順の字で返す（`text/plain; charset=utf-8`。多くて 4 MiB と 64 KiB）。`curl -s http://127.0.0.1:8802/api/logs`。castlist を止めずに、落ちた後の調べに使う。中身の file と行の読み方は [動かす](run.md) の「落ちた後に調べる」。行の形は、この API の決まりに入らない（人が読むための字）。記録の置き場を付けた時（binary）だけ在り、無い時（Router を直に呼ぶ試験）は生成した層の 404。
- `POST /v1/logs`（`crates/server/src/otlp.rs`。3.2.0 から）: Claude Code が OTLP/HTTP の JSON（`ExportLogsServiceRequest`）で送る計測の出来事（logs）の受け口。OTLP の形は Smithy の定義に書けないので、手の道にした。守りの層（Host・Origin・本文の上限 2 MiB・時間切れ）の中にある（`Host` が 127.0.0.1・localhost でないか、`Origin` が付けば 403。送り手は同じ host の中の `http://127.0.0.1:8802/v1/logs` に送る）。Claude Code は、roster が OTEL の環境変数を付けて起こした時に送る。
  - 受けるのは `Content-Type: application/json`（`; charset=…` は問わない）だけ。JSON でない型（protobuf など）・`Content-Type` が無い・`identity` でない `Content-Encoding`（gzip など）は 415 `UnsupportedMediaType`。JSON として読めない本文と、`ExportLogsServiceRequest` の形でない本文（`resourceLogs`・`scopeLogs`・`logRecords` が並びでない）は 400 `SerializationException`。どれも行を足さない。
  - 残すのは、`event.name` が `tool_result`（道具の呼び）と `api_request`（リクエスト）の出来事だけ（頭の `claude_code.` は在っても無くてもよい）。ほかの出来事は捨てるだけで、断ったには数えない。
  - 残す属性は決めた物だけで、決まった形に直す（列は [DB](db.md) の「`tool_events`」）。どちらにも `session.id`（会話の id。英数字と `-` の 1〜128 字。合わない記録は断る）・`event.timestamp`（RFC 3339）・`event.sequence`（0 以上）が要り、`duration_ms` は在れば残す。道具の呼びは `tool_name`・`success` が要り、`tool_input_size_bytes`・`tool_result_size_bytes` は在れば残す（在れば残す数は、小数なら丸め、読めないか負なら空にして、記録は残す）。道具の名は、`mcp__` で始まる物は `mcp`（server と道具の名は残さない）、英数字と `_` の 64 字までならそのまま、ほかは `other`。`tool_use_id` は、頭が `repl_` か `toolu_cc_` か（JavaScript の中の呼びか）だけを見て、id は残さない。リクエストは `model` が要る。model の名は、英数字と `.`・`_`・`-`・`[`・`]` の 64 字まで（`claude-opus-5-5[1m]` など）ならそのまま、ほかは `other`。`query_source` は `main`（`repl_main_thread…`・`claude -p` の `sdk` も）・`subagent`（`agent:…` も）・`compact`・`auxiliary` のほかを `other` に、`effort` は `low`・`medium`・`high`・`xhigh`・`max` のほかを `other` に、`speed` は `normal`・`fast` のほかを `other` にする。会話の中身・命令・path・アカウント・id は残さない。数は `intValue`（数か字）・字の数・小数の無い `doubleValue` を読み、真偽は `boolValue` か字の `true`・`false` を読む。
  - 要る属性が無いか、形の合わない属性（読めない時刻・負の数・`true`・`false` でない `success`・長すぎる会話の id など）の記録と、出来事の時刻が castlist の受けた時刻から 5 分より後の記録は、足さずに数える（ほかの記録は足す）。数えた物が無ければ 200 `{}`、在れば 200 `{"partialSuccess":{"rejectedLogRecords":"<数>","errorMessage":"…"}}`（OTLP の決まり。数は字。訳は頼みの言語）。
  - 同じ出来事（会話の id・時刻・`event.sequence`・種類）が 2 度来ても 1 行にする（`unique(session_id, at, event_seq, kind)` に当たれば足さない。2 度目も数えずに 200）。1 つの本文の記録は 1 つの書く transaction で足す。書く接続が空かなければ 503 `Unavailable`。
  - 例（手で確かめる時だけ。ふだんは Claude Code が送る）: `curl -s -H 'Content-Type: application/json' -d '{"resourceLogs":[]}' http://127.0.0.1:8802/v1/logs`（`{}` が返る）。

## 書く操作

### `RegisterSession` 登録

セッションを登録し、本当の id（UUID v7）と名（`<接頭辞>.<番号>`。番号は出し手と接頭辞ごとに 1 から）を返す。`bindings` の初めの物が鍵で、鍵は出し手の中で 1 つのセッションにだけ付く。外で決めた id で登録する道は無い。

```json
{
  "issuer": "tpm",
  "kind": "ai",
  "namePrefix": "se",
  "labels": { "project": "castlist", "role": "software-engineer" },
  "bindings": [
    { "type": "claude.session", "value": "5f0c2a8e-…" },
    { "type": "herdr.terminal.ref", "value": "herdr:t-23zs" }
  ],
  "sentAt": "2026-11-22T04:00:00Z",
  "settings": { "model": "claude-opus-5-5", "effort": "high" },
  "cli": "claude"
}
```

```json
{ "session": { "id": "019a…", "name": "se.1", "kind": "ai" }, "created": true }
```

- 201: 新しいセッション（`created: true`）。
- 200: 鍵が既にある（`created: false`。同じ id と名）。この時は `kind`・`namePrefix`・`labels` を見ず、鍵でない付随する id のうち、そのセッションの同じ種類の最新と違う物だけを足し、`settings` が最新と違えば `requested` の model と effort を足す。ラベルは登録の初めの時だけ書く。`labels` と `settings` は無くてよい。
- `cli`（6.1.0 から。AI-82）: セッションを動かす CLI の名（`Name`。例 `claude`・`codex`）。付けなくてよい。ラベルと同じく、新しく作った時だけ書く（鍵が既にあれば読まず、替えない）。送られなかったセッションの CLI は、読む時（`GetSession`・`ListSessions`・`ListUsage` のセッション）に、鍵の付随する id の種類から引く（`claude.session` は `claude`、`codex.session` は `codex`。ほかの種類なら欄ごと無い）。6.0.x までに登録したセッションも同じ。
- `externalKey`（7.3.0 から。t-ga44）: 外へ書く課題の名（`ExternalKey`。Jira の `ABC-12` か GitHub の `owner/repo#12`。100 字まで）。付けなくてよい。roster が git の branch の頭・PR の題に書く名で、名簿の Key（ラベル `tpm.key`。例 `local-12`）とは別に持つ（共有の課題の対の課題を受け持つメンバーは、名簿の Key が `local-12`、外へ書く名が `CAPTURE-607` などになる）。ラベルと同じく、新しく作った時だけ送られたまま書く（鍵が既にあれば読まず、替えない。大文字・小文字も替えない）。形だけを見て、課題が在るかは見ない。送られなかったセッションは、読む時（`GetSession`・`ListSessions` の行・`GetSessionLineage` の点）に欄ごと無い（ほかから引かない）。7.2.x までに登録したセッションも無い。
- 400: `kind` が `ai`・`human` でない、名の形が違う、`bindings` が空、`externalKey` が Jira・GitHub の Key の形でない、など。

### `PutEvent` 出来事

```json
{ "issuer": "tpm", "by": "claude.session:5f0c2a8e-…", "type": "entered", "detail": {}, "sentAt": "2026-11-22T04:00:01Z" }
```

```json
{ "id": "e-1", "sessionId": "019a…", "type": "entered", "detail": {}, "sentAt": "2026-11-22T04:00:01Z", "receivedAt": "2026-11-22T04:00:01.123Z", "clockSkew": false }
```

`type` は次の 10 のどれか: `entered`・`reentered`・`forked`・`compacted`・`cleared`・`exited`・`closed`・`reported_in`・`model_unreadable`・`retracted`。`detail` は JSON の物（`{…}`。無ければ `{}`）で、ほかの形は 400。答えの `detail` は送られた物と同じ中身（鍵の順は送られた物と同じとは限らない）。

推しの幕引き: 送り手が、終わりの出来事を送れずに落ちたと推して後から送る `closed` は、`detail` に `"inferred": true`（JSON の真偽の true）と訳（`reason`）を付ける。castlist は、これを状態の `inferred`（下の「1 つのセッション」と「セッションの一覧の 1 行」）と、画面（lightboard の時系列の画面）が、セッションの状態を推しと出すのに使う。roster が送る訳は `workspace_gone`（居場所が消えた）と `superseded`（居場所に後から別の session が入った）。`GET /api/events?type=closed&reason=workspace_gone` で探せる。

- 201: 新しく足した。200: 同じ id で同じ本文が既にある。409: 同じ id で本文が違う。400: `by` のセッションを引けない・`type` が決まりの外・`detail` が物でない。

### `PutLink` 線

誰が誰を起動したか（`launched`）・誰から引き継いだか（`continued`）。

```json
{ "issuer": "tpm", "type": "launched", "from": "tpm.person:pm", "to": "claude.session:5f0c2a8e-…", "sentAt": "2026-11-22T04:00:00Z" }
```

```json
{ "id": "l-1", "type": "launched", "from": "019a…（PM）", "to": "019a…（se.1）", "sentAt": "…", "receivedAt": "…", "clockSkew": false }
```

- 答えの `from`・`to` はセッションの id（要求の `from`・`to` は付随する id の参照で、castlist が引き当てた物）。
- 201・200・409・400 は出来事と同じ。ほかに、1 つのセッションが `launched` で起動されるのは 1 度だけで、2 度目は別の id でも 409。`from` と `to` が同じセッションなら 400。

### `PutSetting` model と effort

```json
{ "issuer": "tpm", "by": "claude.session:5f0c2a8e-…", "model": "claude-opus-5-5", "effort": "high", "source": "observed", "sentAt": "…" }
```

```json
{ "id": "t-1", "sessionId": "019a…", "model": "claude-opus-5-5", "effort": "high", "source": "observed", "sentAt": "…", "receivedAt": "…", "clockSkew": false }
```

- `source` は `requested`（指定）か `observed`（実際）。
- 知らない model・effort の名も断らず、初めて来た時に一覧に足す。断るのは、形の違う名だけ（400）。
- 201: 新しく足した。200: 同じ id で同じ本文が既にある、または新しい id でも、そのセッションの最新（seq で。`source` は比べない）と同じ model と effort（行を足さず、最新の行を返す。登録の時に頼んだ行なら `id` が無い）。その時の id は残らないので、同じ id を後で送り直すと、その時の最新と比べ直す。409: 同じ id で本文が違う。

### `PutUsage` トークンの使用量

セッション（Claude Code か Codex CLI の session 1 つ）ごとの、トークンの使用量を残す（2.1.0 から）。1 行は、**セッション 1 つの、時計の 1 時間（UTC の時）の内の区間の、同じ種類（`model`・`agent`・`speed`・`serviceTier`・`effort`）の API リクエストのまとめ**（区間の長さは送り手が決める。roster は 10 分ごとに区切り、roster #302 より前に送った行は 1 時間ごと）。

```json
{
  "issuer": "tpm", "by": "claude.session:5f0c2a8e-…",
  "model": "claude-opus-5-5", "agent": "Explore", "speed": "standard", "serviceTier": "standard",
  "fromAt": "2026-11-24T10:05:00Z", "toAt": "2026-11-24T10:55:00Z",
  "apiRequestCount": 3,
  "inputTokens": 30, "outputTokens": 1200, "cacheReadTokens": 90000, "cacheWrite5mTokens": 0, "cacheWrite1hTokens": 4000,
  "webSearchRequests": 2, "webFetchRequests": 5,
  "costMicroUsd": 250000, "peakTotalInputTokens": 61000,
  "inputCostMicroUsd": 150, "outputCostMicroUsd": 30000, "cacheReadCostMicroUsd": 45000, "cacheWrite5mCostMicroUsd": 0, "cacheWrite1hCostMicroUsd": 174850,
  "buckets": [{ "bucket": 1, "apiRequestCount": 1, "costMicroUsd": 50000 }, { "bucket": 2, "apiRequestCount": 2, "costMicroUsd": 200000 }],
  "sentAt": "2026-11-24T11:00:00Z"
}
```

```json
{ "id": "u-1", "sessionId": "019a…", "model": "claude-opus-5-5", "agent": "Explore", "…": "…", "sentAt": "…", "receivedAt": "…", "clockSkew": false }
```

| 欄 | 中身 |
|---|---|
| `issuer`・`by` | `PutSetting` と同じ（`by` は鍵の付随する id。セッションに引き当てる） |
| `model` | model の名（`Name`）。知らない名も断らず、初めて来た時に一覧（`models`）に足す |
| `agent` | subagent の agent type（`Text`）。main の API リクエストなら付けない（答えにも、欄ごと無い） |
| `effort` | その区間の effort の名（`Name`。6.1.0 から。AI-82）。付けなくてよい（付けない行は、答えにも欄ごと無い。6.0.x までに受けた行も無い）。知らない名も断らず、初めて来た時に一覧（`efforts`）に足す |
| `speed`・`serviceTier` | 速さの種類・service tier の名（`Text`。例 `standard`） |
| `fromAt`・`toAt` | 区間の初めの API リクエストと終わりの API リクエストの時刻（送り手の時計）。`fromAt` は `toAt` より後でなく、2 つは**同じ UTC の時（年月日と時が同じ）の内**。違えば 400。ミリ秒まで残す（それより下は切る） |
| `apiRequestCount` | API リクエストの数（1 以上）。3.0.0 から（前の名は `turns`。下の「前の名と新しい名」） |
| `inputTokens`・`outputTokens`・`cacheReadTokens`・`cacheWrite5mTokens`・`cacheWrite1hTokens` | トークンの数（0 以上の整数。64 bit） |
| `webSearchRequests`・`webFetchRequests` | web の検索と取得の回数（0 以上の整数。64 bit）。どちらも必ず要る（無ければ 400。無かった時は 0 を送る） |
| `costMicroUsd` | 額（100 万分の 1 ドルの整数。0 以上） |
| `inputCostMicroUsd`・`outputCostMicroUsd`・`cacheReadCostMicroUsd`・`cacheWrite5mCostMicroUsd`・`cacheWrite1hCostMicroUsd` | 額の内訳（`costMicroUsd` を、トークンの種類ごとに分けた物。100 万分の 1 ドルの整数。0 以上）。付けなくてよい。**5 つみな付けるか、みな付けない**（一部だけなら 400）。付ければ、和は行の `costMicroUsd` と合う（違えば 400）。付けない行は、答えにも欄ごと無い |
| `peakTotalInputTokens` | 区間で最大の total input tokens（0 以上）。1 つの API リクエストの input-tokens ＋ cache-read ＋ cache-write で、API リクエストをまとめる時は最大を取る（[用語集](glossary.md#total-input-tokens)）。3.0.0 から（前の名は `maxContext`）
| `buckets` | total input tokens の段ごとの数の並び（1〜41 個）。要素は `{bucket, apiRequestCount, costMicroUsd}`（3.0.0 から。前の名は段の `turns`）。`bucket` は 0〜40（n 段は n×25,000 以上 (n+1)×25,000 未満のトークン。40 は 1,000,000 以上）。同じ `bucket` は 1 度だけで、`apiRequestCount` の和は行の `apiRequestCount` と、`costMicroUsd` の和は行の `costMicroUsd` と合う。違えば 400。並びは問わない（答えは `bucket` の順） |
| `sentAt` | 送り手の時刻。答えには `receivedAt`・`clockSkew` が付く（ほかの行と同じ） |
| `longRequestCount`・`longExtraCostMicroUsd` | 長い入力の割増（6.4.0 から。t-6pqc）: その区間の API リクエストのうち割増の値段で数えた数と、割増で余分になった額（割増の額 − 同じリクエストを長い入力の割増でない値段で数えた額。速いリクエストの倍は両方に同じに掛けるので、長い入力の分だけ。100 万分の 1 ドル）。割増は、total input tokens が model の境を越えた API リクエストを、そのリクエストの全部の欄で高い値段にする物（Claude Haiku 5.5 は 100,000、gpt-6.3-astra は 272,000 を越えた物。境と値段は送り手の値段の表が持ち、castlist は持たない）。付けなくてよい。**2 つとも付けるか、2 つとも付けない**（一方だけなら 400）。数は行の `apiRequestCount` 以下、額は行の `costMicroUsd` 以下（越えれば 400）、数が 0 なら額も 0（違えば 400）。roster は、値段の表に在る model の行には、割増の無い model でも 0 と 0 を送る。読む側は、欄の在る行を「送り手が割増を数えた行」と読む。無い行は、前の行（6.4.0 より前の roster・castlist の行）か、送り手が割増を数えなかった行（roster では値段の表に無い model の行。額も 0）で、どちらも段から数える。前の行に後から足す道は無い |
| `longThresholdTokens` | その行の model の割増の境（1 以上の整数。6.4.0 から）。境の無い model の行には付けない。上の 2 つを付けた時だけ付けられ（2 つ無しに付ければ 400）、`longRequestCount` が 1 以上なら要る（無ければ 400） |

- **前の名と新しい名**（t-m4kv）: API リクエストの数は `turns` → `apiRequestCount`、区間で最大の total input tokens は `maxContext` → `peakTotalInputTokens`、段の数は段の `turns` → 段の `apiRequestCount`。2.5.0 は 2 つを並べ（前の名が要り、新しい名は任意。答えには両方）、**3.0.0 で前の名を外した**（新しい名が要る欄。前の名だけの本文は、要る欄が無いので 400。前の名を一緒に送っても、知らない欄として読み飛ばす）。画面の字（「API リクエスト」「Max total input tokens」）と名の対応は、`peakTotalInputTokens` が「Max total input tokens」に当たる（名は peak、字は Max）。
- **答えの行には `totalInputTokens` が付く**（2.4.0 から。送り手は送らない）: 区間の total input tokens の和（[用語集](glossary.md#total-input-tokens)）。castlist が `inputTokens` ＋ `cacheReadTokens` ＋ `cacheWrite5mTokens` ＋ `cacheWrite1hTokens` を出す（前に足した行にも付く）。`peakTotalInputTokens` は 1 つの API リクエストの最大、こちらは区間のリクエストの和なので、`apiRequestCount` で割れば 1 リクエストあたりの total input tokens になる。読む側は、同じ時の行をまとめる時に足す。

- **同じセッション・同じ時・同じ種類の行は、2 つ以上在りうる**（送り手が、増えた分を新しい id の行で送る）。**読む側は、数（`apiRequestCount`・トークンの数（`totalInputTokens` も）・`webSearchRequests`・`webFetchRequests`・`costMicroUsd`・`buckets` の段ごとの `apiRequestCount` と `costMicroUsd`）を足し、`peakTotalInputTokens` は大きい方を取る。** 額の内訳は、内訳の在る行だけを足す（内訳の無い行の額は、内訳に分けられない）。長い入力の割増（`longRequestCount`・`longExtraCostMicroUsd`）も、欄の在る行だけを足す（欄の無い行の割増は、段（`buckets`）から見積もるしかない。段は 25,000 刻みなので、境が段の途中にある model（272,000 は段 10 の 250,000〜275,000 の内）は、段だけでは越えたかを決められない）。
- 201: 新しく足した。200: 同じ id で同じ本文が既にある。409: 同じ id で本文が違う。`PutSetting` の「最新と同じなら 200」は無い（数は、同じ中身でも別の行でありうる。同じかは、id と本文の写しだけで決める）。
- 400: `by` のセッションを引けない・区間が同じ時の内でない・段の決まりを破る・額の内訳が一部だけ（訳に、無い欄の名）・額の内訳の和が `costMicroUsd` と合わない・長い入力の割増の決まりを破る（数と額の一方だけ・境だけ・数が `apiRequestCount` を越える・額が `costMicroUsd` を越える・数が 0 で額が 0 でない・数が 1 以上で境が無い。訳に欄の名）（どれも `ValidationException` で、訳は `message`）。負の数・`apiRequestCount` が 0・`longThresholdTokens` が 0・`bucket` が 0〜40 の外・要る欄が無い、は生成した層の 400（欄の path と訳）。区間と段と額の内訳と長い入力の割増の決まりは、同じ id かを見るより先に見る（決まりを破る本文は、id が在っても 400）。

### `PutWork` 仕事の出来事

セッションの仕事の出来事を残す（3.1.0 から）。1 行は、**セッション 1 つの、課題（`key`）の上の出来事 1 つ**。種類（`kind`）は `review`（レビューを返した）・`done`（仕事を終えた）・`merged`（merge した）・`incident`（台帳の件を起こした）の 4 つ。

```json
{
  "issuer": "tpm", "by": "claude.session:5f0c2a8e-…",
  "kind": "review", "occurredAt": "2026-11-24T10:05:00Z", "key": "t-ytmq",
  "verdict": "concerns", "round": 2, "light": true,
  "target": "https://github.com/…/pull/1", "targetKind": "pr",
  "sentAt": "2026-11-24T10:05:01Z"
}
```

```json
{ "id": "w-1", "sessionId": "019a…", "issuer": "tpm", "kind": "review", "occurredAt": "…", "key": "t-ytmq", "verdict": "concerns", "…": "…", "sentAt": "…", "receivedAt": "…", "clockSkew": false }
```

| 欄 | 中身 |
|---|---|
| `issuer`・`by` | `PutUsage` と同じ（`by` は鍵の付随する id。セッションに引き当てる） |
| `kind` | `review`・`done`・`merged`・`incident` のどれか |
| `occurredAt` | 出来事の起きた時刻（送り手の時計）。ミリ秒まで残す（それより下は切る）。**castlist の受けた時刻から 5 分より後なら 400**（送り手の時計のずれは 5 分まで受ける。前の時刻は、どれだけ前でも受ける） |
| `key` | 課題の Key（`Text`。例 `t-ytmq`） |
| `verdict` | レビューの答え（`approve`・`concerns`・`reject`・`not-assessed`）。`review` に要り、ほかでは付けない |
| `round` | 何回目のレビューか（1 以上）。`review` だけ（付けなくてよい） |
| `light` | 軽いレビューか（真偽）。`review` だけ（付けなくてよい） |
| `target` | 出来事の先の URL（`Text`。レビューしたページ・PR など。形は見ない）。`review`・`merged` だけ（付けなくてよい） |
| `targetKind` | `target` の種類（`page`・`pr`）。`target` と一緒にだけ（付けなくてよい） |
| `incidentType` | 件の種類（`reliability`・`safety`・`efficiency`）。`incident` に要り、ほかでは付けない |
| `tags` | 件の印（`Text` の並び。1〜32 個）。`incident` だけ（付けなくてよい）。並びは送られたまま残す |
| `sentAt` | 送り手の時刻。答えには `receivedAt`・`clockSkew` が付く（ほかの行と同じ） |

- 種類ごとの欄の決まり（まとめ）:

  | `kind` | 要る欄 | 付けてよい欄 |
  |---|---|---|
  | `review` | `verdict` | `round`・`light`・`target`・`targetKind` |
  | `done` | なし | なし |
  | `merged` | なし | `target`・`targetKind` |
  | `incident` | `incidentType` | `tags` |

- 付けなかった欄は、答えにも欄ごと無い。
- 201: 新しく足した。200: 同じ id で同じ本文が既にある。409: 同じ id で本文が違う。`PutUsage` と同じく、同じかは id と本文の写しだけで決める。
- 400: `by` のセッションを引けない・要る欄が無い・付けない欄が在る（訳に欄の名）・`targetKind` だけで `target` が無い・`occurredAt` が受けた時刻から 5 分より後（どれも `ValidationException` で、訳は `message`）。決まった字の外・`round` が 0・`tags` が空・要る欄（`kind`・`occurredAt`・`key` など）が無い、は生成した層の 400（欄の path と訳）。種類ごとの欄の決まりは、同じ id かを見るより先に見る（決まりを破る本文は、id が在っても 400）。`occurredAt` が先すぎるかは、受けた時刻を決めてから見るので、同じ id かと `by` を見た後（同じ id で同じ本文の送り直しは、後で送っても 200）。

### `PutWait` メンバーの待ち

メンバーの待ちを残す（6.2.0 から。t-5f7p）。待ちは、セッションが今何をしているか・何を待っているかの短い字で、roster の `roster wait` などが替えるたびに送る。1 行は、**セッション 1 つの、待ちの 1 つの替わり**。読むのは `ListSessions` に `include=wait` を付けた時だけ（下の「セッションの一覧の 1 行」）。

```json
{
  "issuer": "tpm", "by": "claude.session:5f0c2a8e-…",
  "n": 42, "kind": "work", "text": "作業中: 計画を書く", "hand": false,
  "changedAt": "2026-11-24T10:05:00Z", "sentAt": "2026-11-24T10:05:01Z"
}
```

```json
{ "id": "a-1", "sessionId": "019a…", "issuer": "tpm", "n": 42, "kind": "work", "text": "作業中: 計画を書く", "hand": false, "changedAt": "…", "sentAt": "…", "receivedAt": "…", "clockSkew": false }
```

| 欄 | 中身 |
|---|---|
| `issuer`・`by` | `PutUsage` と同じ（`by` は鍵の付随する id。セッションに引き当てる） |
| `n` | セッションごとの待ちの通し番号（1 以上。送り手が採る）。セッションの最後の待ちは `n` のいちばん大きい行で、受けた順ではない（送り直しで古い待ちが後から届いても、前に戻らない） |
| `kind` | 待ちの種類。`work`（作業中）・`ceo`（HUMAN の答え待ち。6.5.0 から）・`pm`（`ceo` の前の名。同じ意味で受け続ける）・`tpm`（TPM メンバーの答え待ち）・`review`（レビュー待ち）・`lead`（Tech Lead メンバーの答え待ち）・`other`（ほか）。送られた字をそのまま残して返す（`pm` を `ceo` に読み替えない） |
| `text` | 待ちの字（`Text`。1〜256 字・制御文字なし）。種類だけの待ちは付けない（空の字は 400） |
| `hand` | HUMAN の手を待っているか（真偽） |
| `changedAt` | 送り手が待ちを替えた時刻（送り手の時計）。ミリ秒まで残す（それより下は切る）。**先の時刻でも断らない**（送り直しは長く遅れて届く）。受けた時刻から 5 分より後なら、読む時に `wait.skewed` を立てる |
| `sentAt` | 送り手の時刻。答えには `receivedAt`・`clockSkew` が付く（ほかの行と同じ。送り直しの遅れも `clockSkew` に入る） |

- `text` を付けなかった待ちは、答えにも欄ごと無い。
- 201: 新しく足した。200: 同じ id で同じ本文が既にある（`sentAt` も本文に入るので、送り直しは控えた本文をそのまま送る）。409: 同じ id で本文が違う・同じセッションの同じ `n` が別の id で既にある（前の行はそのまま）。同じ id かは、`by` を引くより先に見る。
- 400: `by` のセッションを引けない（`ValidationException`）。決まった字の外・`n` が 0・`text` が空か 256 字を越える・要る欄が無い、は生成した層の 400（欄の path と訳）。
- 待ちの字は、castlist を読める者がみな読める（[動かす](run.md) の守り）。送り手の roster が、秘密の形を走査して伏せてから送る。台帳は足すだけなので、入れた字は消せない。

### `PutRequestInterval` リクエストの間隔と cache

セッションのリクエストの間隔と、prompt cache を読めたかを残す（3.2.0 から。4.0.0 で名を `PutCacheGap`・`PUT /api/cache-gaps/{gapId}`・欄 `gapMs` から替えた。前の道は 404）。1 行は、**セッション 1 つの、リクエスト 1 つ**: 前のリクエストからの間隔（`intervalMs`）と、cache を読めたか（`result`）。送り手は、前のリクエストから 1 分以上空いたリクエストと、外れたリクエストだけを送る（1 分未満の当たりは送らない）。

```json
{
  "issuer": "tpm", "by": "claude.session:5f0c2a8e-…",
  "at": "2026-11-24T10:05:00Z", "model": "claude-opus-5-5", "agent": "Explore",
  "intervalMs": 3900000, "contextTokens": 150000,
  "cacheReadTokens": 0, "cacheWrite5mTokens": 0, "cacheWrite1hTokens": 150000,
  "result": "miss", "afterCompaction": false, "writeCostMicroUsd": 1875000,
  "sentAt": "2026-11-24T10:05:01Z"
}
```

```json
{ "id": "r-1", "sessionId": "019a…", "issuer": "tpm", "at": "2026-11-24T10:05:00Z", "model": "claude-opus-5-5", "agent": "Explore", "…": "…", "sentAt": "…", "receivedAt": "…", "clockSkew": false }
```

| 欄 | 中身 |
|---|---|
| `issuer`・`by` | `PutUsage` と同じ（`by` は鍵の付随する id。セッションに引き当てる） |
| `at` | リクエストの時刻（送り手の時計）。ミリ秒まで残す（それより下は切る）。**castlist の受けた時刻から 5 分より後なら 400**（前の時刻は、どれだけ前でも受ける） |
| `model` | リクエストの model の名（`Name`。models の表は引かない） |
| `agent` | subagent の種類の名（`Text`。例 `Explore`）。本会話のリクエストには付けない |
| `intervalMs` | 前のリクエストからの間隔（ミリ秒。0 以上） |
| `contextTokens` | 文脈の大きさ: 同じ model の 1 つ前のリクエストが cache から読んだ token と書いた token（5 分・1 時間）の和（0 以上） |
| `cacheReadTokens`・`cacheWrite5mTokens`・`cacheWrite1hTokens` | cache から読んだ・5 分の cache に書いた・1 時間の cache に書いた token の数（0 以上） |
| `result` | `hit`（cache を読めた）か `miss`（書き直した） |
| `afterCompaction` | 圧縮（compaction）の直後のリクエストか（真偽） |
| `writeCostMicroUsd` | cache を書いた額（100 万分の 1 USD。0 以上） |
| `sentAt` | 送り手の時刻。答えには `receivedAt`・`clockSkew` が付く（ほかの行と同じ） |

- `agent` を付けなかった行は、答えにも `agent` が無い。
- 201・200・409 は `PutWork` と同じ（同じかは id と本文の写しだけで決める）。
- 400: `by` のセッションを引けない・`at` が受けた時刻から 5 分より後（どちらも `ValidationException` で、訳は `message`）。`result` が `hit`・`miss` でない・数が負・`model` が `Name` の形でない・`agent` が空・要る欄が無い、は生成した層の 400（欄の path と訳）。読めない時刻は生成した層の 400 `SerializationException`。`at` が先すぎるかは、同じ id かと `by` を見た後。

### `ResolveSessions` 引き当て

```json
{ "issuer": "tpm", "refs": ["claude.session:5f0c2a8e-…", "claude.session:知らない物"] }
```

```json
{
  "asOf": "2026-11-22T04:00:02Z",
  "results": [
    { "ref": "claude.session:5f0c2a8e-…", "session": { "id": "019a…", "name": "se.1", "kind": "ai" } },
    { "ref": "claude.session:知らない物" }
  ]
}
```

出し手の中の、鍵の付随する id だけで引く。答えは問いと同じ順で、引けない物（知らない・鍵でない・出し手が違う）は `session` が無い。`refs` は 1〜100 個。1 つでも形の違う参照があれば、全体を 400 で断る。

## `GetSession` 1 つのセッション

セッションの欄（`id`・`name`・`kind`・`issuer`・`sentAt`・`receivedAt`・`clockSkew`・`cli`・`externalKey`。`cli` は 6.1.0 から。登録の `cli` で、引けなければ欄ごと無い。`externalKey` は 7.3.0 から。登録の `externalKey` のままで、送られなかったセッションには無い）と、`labels`（ラベル）・`bindings`（付随する id の全部）・`currentBindings`（種類ごとの最新を種類の順に）・`events`・`settings`（名で）・`currentSettings`（最新の 1 つ。無ければ無い）・`linksIn`・`linksOut`・`state`・`asOf`。1 つの読む transaction の中で、揃った写しを読む。ラベルは map（JSON の鍵の順は決まらない）で、ほかの並びは受けた順（seq の順）。

```json
{
  "id": "019a…", "name": "se.1", "kind": "ai", "issuer": "tpm",
  "labels": { "project": "castlist" },
  "state": { "presence": "entered", "present": true, "inferred": false, "enteredAt": "…" },
  "currentSettings": { "sessionId": "019a…", "model": "claude-opus-5-5", "effort": "high", "source": "observed", "sentAt": "…", "receivedAt": "…", "clockSkew": false },
  "asOf": "…"
}
```

`state.present` は、状態（稼働中・停止）を替える出来事の最新（seq で）が `entered`・`reentered`・`forked` なら `true`、`cleared`・`exited`・`closed` なら `false`（まだ無ければ `false` で、`presence` は無い）。`state.enteredAt` は初めの `entered` を、`state.exitedAt` は最後の退場を受けた時刻。`state.inferred` は、今の帯を終わらせた出来事（最後の稼働にする出来事より後の、初めの停止にする出来事。タイムラインの帯と同じく、停止中の退場は数えない）が推しの幕引き（`closed` で `detail.inferred` が JSON の true）なら `true`。稼働中なら `false`。字の `"true"` は数えない。なので、推しの幕引きの後に遅れて来た退場では `true` のままで、退場の後に来た推しの幕引きでは `false` のまま。無いセッションは 404。

## 監査の検索

Auditor（台帳の件を監査する AI のメンバー）が、件の記録に残っている物だけで castlist を引くための道。Auditor が持つのは、project・issue の Key（ラベル `tpm.key`）・役（ラベル `tpm.role`）・居場所の宛先（herdr の terminal。付随する id `herdr.terminal.ref`）・時刻だけ。どれも読む接続だけで答え、ほかの問い合わせと同じく 5 秒まで。読む操作は、どれも 1 つの読む transaction の中で読み、`asOf` は読み始める前に取る。

### 時刻の決まり

- 時刻の条件（`at`・`activeFrom`・`activeTo`・`from`・`to`・`time`）は、どれも castlist が受けた時刻（`receivedAt`）と比べる。送り手の時刻（`sentAt`）とは比べない。送り手の時計がずれていても、答えが揺れないように。
- 時刻は UTC（`Z`）で書く。日本時間の 11:00 は `02:00:00Z`。
- 「最新」は `seq` の大きい方。
- 窓の両端は含む（`from ≤ receivedAt ≤ to`）。前の答えの `asOf` を `from` に渡せば、その後に来た物を引ける（同じミリ秒の物は、前の答えと重なりうる。書き終える前の行の抜けは、下の「後で決める物」）。
- 答えの行には、`sentAt`・`receivedAt`・`clockSkew` を、どれも付ける。

### ページ

- `maxResults` は 1 ページの数（既定 100・1000 まで）。
- 答えの `nextToken` を、次の要求の `nextToken` にそのまま渡す（中は読まない）。終わりでは `nextToken` が無い。
- 並べる値と `seq` の続きから読む（keyset）ので、辿る間に行が足されても、元からあった行に穴も重なりも出ない（足された行は、並べ方によって後ろに出るか、もう過ぎた所に入って出ない）。
- `ListSessions` のページの印は、検索の種類・`sort`・`order`・最後の行の並べる値と seq を 16 進にした字。`ListSettings`・`ListEvents`・`ListUsage`・`ListWork` の物は、検索の種類と最後の行の seq を 16 進にした字。崩れた物・ほかの検索の物・`sort` か `order` の違う物は 400。ほかの条件は結ばない。
- `ListSessions` の並べる値（初めの登場・最後の退場）は出来事で動くので、もう出したセッションが辿る間に退場すると出直すことがある（動かない値で分けるなら並べ方の意味が変わるので、別の課題）。

### セッションの一覧の 1 行

`ListSessions` の `sessions[]` と、`GetSessionLineage` の `nodes[]` は同じ形（`SessionRow`）。ただし `wait`・`lastActiveAt` は、`ListSessions` に `include=wait` を付けた時だけ在る（`GetSessionLineage` の点と、付けない一覧には無い）。

```json
{
  "id": "019a…", "name": "se.3", "kind": "ai", "issuer": "tpm",
  "sentAt": "…", "receivedAt": "…", "clockSkew": false,
  "labels": { "project": "castlist", "tpm.key": "t-23zs", "tpm.role": "software-engineer" },
  "firstEnteredAt": "2026-11-22T02:10:00Z",
  "lastExitedAt": "2026-11-22T03:00:00Z", "lastExitType": "exited",
  "present": false, "inferred": false, "presence": "exited", "skewed": false,
  "model": "claude-opus-5-5", "effort": "high",
  "url": "/timeline?session=019a…",
  "cli": "claude",
  "externalKey": "ABC-12"
}
```

- `firstEnteredAt`: 最初の登場（`entered`・`reentered`・`forked` のどれか）の受けた時刻。`state.enteredAt`（`entered` だけ）とは違う。
- `lastExitedAt`・`lastExitType`: 最後の退場（`cleared`・`exited`・`closed`）の受けた時刻と種類。
- `present`: 今稼働中か（`GetSession` の `state.present` と同じ決め方）。
- `inferred`: 推しの幕引きで停止したか（`GetSession` の `state.inferred` と同じ決め方）。
- `presence`: 稼働を替える出来事（6 種）の最新の種類（`GetSession` の `state.presence` と同じ）。1 つも無ければ、欄ごと無い。1.1.0 で足した欄。
- `skewed`: 時刻ずれの行（登録・出来事・model と effort のどれか）を持つか（絞りの `skewed` と同じ意味。線は見ない）。`clockSkew` は登録だけの印で、これとは別。1.1.0 で足した欄（前のバージョンの答えには無い）。
- `model`・`effort`: 最新（seq で）の名。
- `url`: セッションの盤（lightboard の時系列の画面で、そのセッションを選んだ画面）の path と query（`/timeline?session={id}`）。画面は lightboard が出す（[lightboard の画面](https://uraitakahito.github.io/lightboard/screens.html)）。7.0.0 までは前の画面の名（相関図）の path（`/graph/network?session={id}`。4.1.x までは引数の名が前の名で、5.0.0 で `session` にした）、3.3.0 より前はプロフィールの path（`/actors/{id}`）で、どちらも今の lightboard は送らない（開くと 404）。castlist の番地に付けても開かない（2.0.0 から）。
- `cli`（6.1.0 から）: セッションを動かす CLI の名（`claude`・`codex` など）。登録で送られなかった行は、鍵の付随する id の種類（`claude.session`・`codex.session`）から引く。どちらでも分からなければ欄ごと無い（`GetSession` の `cli` と同じ）。
- `wait`（6.2.0 から。`include=wait` の時だけ）: 最後の待ち（`PutWait` の行のうち `n` のいちばん大きい物）。`{ "kind", "text", "hand", "changedAt", "skewed" }`。`text` は種類だけの待ちなら無い。`skewed` は `changedAt` が受けた時刻から 5 分より後（送り手の時計が進んでいる見込み。止まっている時間は分からない）。待ちの無いセッションは欄ごと無い。
- `lastActiveAt`（6.2.0 から。`include=wait` の時だけ）: 最後に道具を呼んだ時刻（鍵の `claude.session` の道具の呼びのうち `kind` が `tool` の最後の `at`。API の呼びは数えない）。道具の呼びを当てるのは、その会話の id を鍵として初めに持ったセッションだけ（`GetToolUseFrame` と同じ）。別の出し手が同じ値を後から鍵にしたセッションには付かない。道具の呼びの無いセッション（Codex のセッションなど）は欄ごと無い。
- `externalKey`（7.3.0 から）: 登録の `externalKey`（外へ書く課題の名）のまま。送られなかったセッションには無い。lightboard が、CI の run の課題の Key（branch の頭）を、それを受け持つセッションに結ぶのに読む（名簿の Key のラベル `tpm.key` は外へ書く名と違うことがあるため）。作った時だけ書くので、セッションが居る間に外へ書く名が替わった時（動いている課題を後から共有の課題の対にした時）は、そのセッションの欄は替わらず、次のセッション（`/clear`・起こし直し）から新しい名になる。
- 値の無い欄（まだ登場していない者の `firstEnteredAt` など）は、欄ごと無い。

### `ListSessions` セッションを探す

`GET /api/sessions`。条件は、どれも AND。

| 引数 | 中身 |
|---|---|
| `label=鍵:値` | そのラベルを持つ。何度でも付けられ、どれも持つ者だけ |
| `binding=種類:値` | `at`（無ければ `asOf`）までに受けた、その値の付随する id の最新の行（出し手と鍵かを問わない）のセッション（1 つまで）。居場所の宛先のように使い回される物を、時刻で引き分ける |
| `at` | `binding` の時点。castlist の時計（`receivedAt`）での時刻で、送り手の時刻（`sentAt`）ではない。`binding` 無しでは 400 |
| `activeFrom`・`activeTo` | 稼働した期間が窓に掛かる（両端を含む）。稼働した期間は、最初の登場から最後の退場まで。最新の稼働・停止の出来事が退場でなければ、今まで稼働中。登場の無いセッションは入らない |
| `kind` | `ai` か `human` |
| `model`・`effort` | その名の settings の行を、1 つでも持つ（今の物でなくてよい） |
| `active` | `true` で今稼働中のセッション、`false` で今停止しているセッション |
| `launchedBy=<セッションの id>` | そのセッションが起動した（`launched`）。id は `SessionId` の形（UUID）だけを受ける（形の違う id は 400） |
| `skewed=true` | 送り手の時計がずれた行（セッション・出来事・model と effort のどれか）を持つ。true だけを受け、false は 400（「時刻ずれの無いセッション」と読まれないように。絞らないなら付けない） |
| `sort` | `entered`（最初の登場・既定）か `exited`（最後の退場）。まだ無い者は、昇順で先・降順で後。同じ値は受けた順（同じ向き） |
| `order` | `asc`（既定）か `desc` |
| `maxResults`・`nextToken` | ページ |
| `include=wait` | 行に `wait`・`lastActiveAt` を足す（6.2.0 から）。付けなければ足さない。知らない名は 400。絞りではない（索引で引ける条件には数えない） |

索引で引ける条件（`label`・`binding`・`activeFrom`・`activeTo`・`active=true`・`model`・`effort`・`launchedBy`・`skewed` のどれか）を 1 つ以上付ける。無ければ 400（セッションの表を端から読むことになるので。`kind` と `active=false` は数えない）。

```json
{ "asOf": "…", "sessions": [{ "id": "019a…", "name": "se.1", "…": "…" }] }
```

Auditor の使い方（時刻は UTC。日本時間の 11:00〜12:00 は `02:00:00Z`〜`03:00:00Z`）:

- t-23zs のメンバーのセッション（/clear で引き継いだセッションも。引き継いだセッションも同じラベルで登録される）: `?label=tpm.key:t-23zs`
- t-23zs のメンバーのセッションで、11:00〜12:00 に稼働したセッション: `?label=tpm.key:t-23zs&activeFrom=2026-11-22T02:00:00Z&activeTo=2026-11-22T03:00:00Z`
- t-23zs の software-engineer で、その時間に稼働したセッション: 上に `&label=tpm.role:software-engineer` を足す
- 宛先 herdr:t-23zs を、11:30 に使っていたのは誰か: `?binding=herdr.terminal.ref:herdr:t-23zs&at=2026-11-22T02:30:00Z`（日付はほかの例に揃えた物。付随する id の種類は castlist が決めず、送り手が付ける名。roster が herdr に移る前（2026-12-20 の途中まで）の記録は、種類 `cmux.workspace.ref`・値 `workspace:<数>` の形で残り、同じ問いで引ける: `?binding=cmux.workspace.ref:workspace:3&at=2026-11-22T02:30:00Z`）
- tpm.1 が起動したセッション: `?launchedBy=<tpm.1 の id>`
- sonnet で動いたことのある者・effort max を使ったことのある者: `?model=claude-sonnet-5`・`?effort=max`
- 退かないまま残っている者: `?label=tpm.key:t-23zs&active=true`
- 退き方（`lastExitType`）を、最後に退いた順に: `?label=tpm.key:t-23zs&sort=exited&order=desc`
- 送り手の時計がずれた行を持つ者: `?label=tpm.key:t-23zs&skewed=true`
- 前の答えの後に動いた者: `?label=tpm.key:t-23zs&activeFrom=<前の答えの asOf>`

### `GetSessionLineage` 誰が起動したか・誰を起動したか

`GET /api/sessions/{sessionId}/lineage`。

| 引数 | 中身 |
|---|---|
| `direction` | `up`（起動した側へ）・`down`（起動された側へ）・`both`（既定） |
| `depth` | 辿る段（1〜20）。付ければ上にも下にもそれを使う。無ければ、上は根まで（20 段まで）・下は 1 段 |
| `type` | `launched` か `continued` だけを辿る（上りと下りの両方。無ければ両方の種類） |

上る時は、人（`kind: human`）のセッションで止める（人は含め、その先へは上らない。起点が人なら上らない）。点を引く所も、線を辿る所と同じ 1 つの読む transaction で読む。

```json
{
  "asOf": "…", "sessionId": "019a…（se.3）",
  "nodes": [{ "id": "019a…", "name": "pm.1", "…": "…" }],
  "edges": [{ "id": "l-1", "type": "launched", "from": "019a…", "to": "019a…", "sentAt": "…", "receivedAt": "…", "clockSkew": false }]
}
```

- `nodes` は起点と、辿って着いたセッション（一覧の 1 行の形。初めの登場の順、同じなら受けた順）。`edges` は辿った線（`GetSession` の線と同じ形。受けた順）。どちらも重ならない。
- se.3 を起動したのは誰か（/clear の引き継ぎを越えて、人の PM まで）: `/api/sessions/<se.3 の id>/lineage?direction=up`
- tpm.1 が起動したセッションと、その先の引き継ぎ: `/api/sessions/<tpm.1 の id>/lineage?direction=down&depth=2`
- 道のセッションの id は `SessionId` の形だけを受ける（形の違う id は 400）。無いセッションは 404。

### `ListSessionSettings`・`GetSessionSettingAt` X の model と effort

- `ListSessionSettings`（`GET /api/sessions/{sessionId}/settings`）: そのセッションの model と effort の全部を受けた順に返す（`settings`）。ページは分けない（1 つのセッションの行は少ない）。行は `GetSession` の model と effort と同じ形（`Setting`。セッションの名は付けない）。
- `GetSessionSettingAt`（`GET /api/sessions/{sessionId}/settings/at?time=…`）: 時刻 `time`（castlist の時計 `receivedAt` での時刻。送り手の時刻 `sentAt` ではない）に効いていた 1 行。受けた時刻が `time` まで（含む）の行の最新（seq で）1 つを `setting` に、比べた形（UTC・ミリ秒まで）に直した `time` を `at` に返す。行が無ければ `setting` は欄ごと無い。`time` は要る（無ければ 400）。`at` は 0001 年からしか書けないので、0000 年の `time` は 400。

```json
{
  "asOf": "…", "sessionId": "019a…", "at": "2026-11-22T02:30:00Z",
  "setting": {
    "id": "t-1", "sessionId": "019a…",
    "model": "claude-sonnet-5", "effort": "high",
    "source": "observed", "sentAt": "…", "receivedAt": "…", "clockSkew": false
  }
}
```

- se.2 は日本時間の 11:30 に何で動いていたか: `/api/sessions/<se.2 の id>/settings/at?time=2026-11-22T02:30:00Z`
- 登録の時に頼んだ行（`requested`）には `id` が無い。
- 無いセッションは 404。

### `ListSettings` model と effort の行を、セッションをまたいで

`GET /api/settings`。条件はどれも AND で、無くてもよい。並びは受けた順（seq）。

| 引数 | 中身 |
|---|---|
| `model`・`effort` | その名の行 |
| `source` | `requested` か `observed` |
| `from`・`to` | 受けた時刻の窓 |
| `mismatch=true` | 実際の行（`observed`）のうち、同じセッションのそれより前（seq で）に最後に指定した行（`requested`）と、model か effort が違う物。指定した行がまだ無ければ入らない。true だけを受け、false は 400 |
| `skewed=true` | 送り手の時計がずれた行。true だけを受け、false は 400 |
| `maxResults`・`nextToken` | ページ（受けた順） |

```json
{ "asOf": "…", "settings": [{ "id": "t-1", "sessionId": "019a…", "sessionName": "se.2", "model": "claude-sonnet-5", "…": "…" }] }
```

- 行（`SettingRow`）は、model と effort の欄（mixin の `SettingFields`）に `sessionName` を足した形。中の番号（`models`・`efforts` の id）は出さない。
- 指定と違う model・effort で動いていた所: `?mismatch=true`
- 日本時間の 11:00 から後に実際に動いた model: `?source=observed&from=2026-11-22T02:00:00Z`

### `ListEvents` 出来事を、セッションをまたいで

`GET /api/events`。条件はどれも AND で、無くてもよい。並びは受けた順（seq）。

| 引数 | 中身 |
|---|---|
| `type` | 出来事の種類（10 のどれか。ほかは 400）。何度でも付けられ、どれか（OR） |
| `session=<セッションの id>` | そのセッションの物（`SessionId` の形だけ） |
| `from`・`to` | 受けた時刻の窓 |
| `reason`・`source` | `detail` の同じ名の欄（`detail.reason`・`detail.source`）が、その字と等しい（空でない 256 字まで）。ほかの欄では探せない（全文の検索はしない） |
| `skewed=true` | 送り手の時計がずれた行。true だけを受け、false は 400 |
| `maxResults`・`nextToken` | ページ（受けた順） |

```json
{ "asOf": "…", "events": [{ "id": "e-1", "sessionId": "019a…", "sessionName": "devops.1", "type": "model_unreadable", "detail": { "reason": "timeout" }, "sentAt": "…", "receivedAt": "…", "clockSkew": false }] }
```

- 行（`EventRow`）は、出来事の欄（mixin の `EventFields`）に `sessionName` を足した形。
- model が読めなかった所（セッションをまたいで）: `?type=model_unreadable`、訳で絞るなら `&reason=timeout`
- 11:00〜12:00 の退場: `?type=cleared&type=exited&type=closed&from=…&to=…`
- /clear で入った者の登場: `?type=entered&source=clear`
- 前の答えの後に起きた物: `?from=<前の答えの asOf>`

## トークンの使用量

### `ListUsage` トークンの使用量の行を、セッションをまたいで

`GET /api/usage`（2.1.0 から）。`PutUsage` で足した行を、そのまま返す。集計はしない（まとめるのは呼ぶ側）。条件はどれも AND。並びは受けた順（seq）。軽い読みの接続（`ListSettings`・`ListEvents` と同じ側）の、1 つの読む transaction の中で読む。

| 引数 | 中身 |
|---|---|
| `from`・`to` | 区間の終わりの時刻（`toAt`）の窓。**始めは含み、終わりは含まない**（`from ≤ toAt < to`。隣り合う窓で、行が重ならない）。どちらも要る（無ければ 400）。`to − from` は 31 日まで（越えれば 400）。ほかの検索と違い、受けた時刻（`receivedAt`）とは比べない |
| `label=鍵:値` | そのラベルを持つセッションの行（`ListSessions` の `label` と同じ書き方・同じ意味）。何度でも付けられ、どれも持つセッションの行だけ |
| `sessionId=<セッションの id>` | そのセッションの行（`SessionId` の形だけ） |
| `maxResults`・`nextToken` | ページ（受けた順。ほかの検索と同じ） |

```json
{
  "asOf": "…",
  "usage": [{ "id": "u-1", "sessionId": "019a…", "model": "claude-opus-5-5", "speed": "standard", "serviceTier": "standard", "fromAt": "2026-11-24T10:05:00Z", "toAt": "2026-11-24T10:55:00Z", "apiRequestCount": 3, "…": "…" }],
  "sessions": [{ "id": "019a…", "name": "se.1", "labels": { "project": "castlist", "tpm.key": "t-23zs" } }]
}
```

- 行（`Usage`）は `PutUsage` の答えと同じ形（mixin の `UsageFields`）。セッションは `sessionId` で指す。
- `sessions` は、**そのページの行に出てきたセッションを 1 度ずつ**（行に初めて出た順。`id`・`name`・`labels`・`cli`。`cli` は 6.1.0 から、`GetSession` と同じ値）。次のページには、そのページのセッションがまた付く。
- **同じセッション・同じ時・同じ種類の行は、2 つ以上在りうる。読む側は、数を足し、`peakTotalInputTokens` は大きい方を取る**（上の `PutUsage`）。
- `from > to` の窓と、行の無い窓は、空の答え（`usage` も `sessions` も空）。
- 2026-11-24 の 1 日（UTC）の、ラベル `project:castlist` のセッションの行: `?from=2026-11-24T00:00:00Z&to=2026-11-25T00:00:00Z&label=project:castlist`

## 仕事の出来事

### `ListWork` 仕事の出来事の行を、セッションをまたいで

`GET /api/work`（3.1.0 から）。`PutWork` で足した行を、そのまま返す。集計はしない（まとめるのは呼ぶ側）。条件はどれも AND。並びは受けた順（seq）。軽い読みの接続（`ListUsage` と同じ側）の、1 つの読む transaction の中で読む。

| 引数 | 中身 |
|---|---|
| `from`・`to` | 起きた時刻（`occurredAt`）の窓。**始めは含み、終わりは含まない**（`from ≤ occurredAt < to`）。どちらも要る（無ければ 400）。`to − from` は 31 日まで（越えれば 400）。受けた時刻（`receivedAt`）とは比べない |
| `label=鍵:値` | そのラベルを持つセッションの行（`ListUsage` と同じ書き方・同じ意味）。何度でも付けられ、どれも持つセッションの行だけ |
| `sessionId=<セッションの id>` | そのセッションの行（`SessionId` の形だけ） |
| `kind` | その種類（`review`・`done`・`merged`・`incident`）の行。1 つだけ |
| `maxResults`・`nextToken` | ページ（受けた順。ほかの検索と同じ） |

```json
{
  "asOf": "…",
  "work": [{ "id": "w-1", "sessionId": "019a…", "issuer": "tpm", "kind": "incident", "occurredAt": "2026-11-24T10:05:00Z", "key": "t-ytmq", "incidentType": "safety", "tags": ["guard"], "…": "…" }],
  "sessions": [{ "id": "019a…", "name": "se.1", "labels": { "project": "castlist", "tpm.key": "t-23zs" } }]
}
```

- 行（`Work`）は `PutWork` の答えと同じ形（mixin の `WorkFields`）。セッションは `sessionId` で指す。
- `sessions` は、**そのページの行に出てきたセッションを 1 度ずつ**（行に初めて出た順。`id`・`name`・`labels`）。次のページには、そのページのセッションがまた付く。
- `from > to` の窓と、行の無い窓は、空の答え（`work` も `sessions` も空）。
- 2026-11-24 の 1 日（UTC）の、ラベル `project:castlist` のセッションのレビュー: `?from=2026-11-24T00:00:00Z&to=2026-11-25T00:00:00Z&label=project:castlist&kind=review`

## リクエストの間隔と cache

### `GetRequestIntervalFrame` リクエストの間隔と cache の frame

`GET /api/frames/request-intervals?from=…&to=…[&next=…]`（3.2.0 から。`next` は 7.4.0 から。4.0.0 で名を `GetCacheGapFrame`・`/api/frames/cache-gaps`・データソースの名 `castlist-cache`・列 `gapMinutes` から替えた。前の道は 404）。`PutRequestInterval` で足した行を、heptascope の受け渡しの形（`heptascope/1` の frame。列ごとの値の並び）で返す。heptascope が外のデータソース（`request-intervals`）として読む。重い読みの接続の、1 つの読む transaction の中で読む。

| 引数 | 中身 |
|---|---|
| `from`・`to` | リクエストの時刻（`at`）の窓。**始めは含み、終わりは含まない**（`from ≤ at < to`）。どちらも要る（無ければ 400）。`to − from` は 31 日まで（越えれば 400 `ValidationException`） |
| `next` | 続きのページの印（前のページの答えの `next`。7.4.0 から）。同じ `from`・`to` の問いに、そのまま渡す。壊れた印・ほかの frame か窓の印は 400。読む間に列が替わった印も 400（下の「ページ」） |

```json
{
  "protocol": "heptascope/1",
  "source": { "name": "request-intervals", "title": { "ja": "リクエストの間隔と cache", "en": "Cache gaps" } },
  "from": "2026-11-24T00:00:00Z", "to": "2026-11-25T00:00:00Z", "asOf": "…",
  "fields": [
    { "name": "time", "type": "datetime", "role": "time", "label": { "ja": "リクエストの時刻", "en": "Request time" } },
    { "name": "session", "type": "string", "role": "dimension", "label": { "ja": "セッション", "en": "Session" } },
    { "name": "sessionId", "type": "string", "role": "dimension", "entity": "session", "hidden": true, "…": "…" },
    { "name": "label_tpm_role", "type": "string", "role": "dimension", "label": { "ja": "tpm.role", "en": "tpm.role" }, "…": "…" },
    { "name": "intervalMinutes", "type": "number", "role": "measure", "unit": "min", "log": true, "floor": 0.01, "aggregate": "median", "…": "…" },
    { "name": "missRatio", "type": "number", "role": "measure", "aggregate": { "ratio": ["misses", "requests"] }, "…": "…" }
  ],
  "values": [["2026-11-24T10:00:00.000Z"], ["se.1"], ["019a…"], ["software-engineer"], [65.0], [null]],
  "truncated": false,
  "hints": { "defaults": { "scatter": { "x": "intervalMinutes", "y": "contextTokens", "color": "result" }, "space": { "x": "model", "…": "…" } }, "joined": ["…"] }
}
```

- 1 行はリクエスト 1 つで、リクエストの時刻の順（同じ時刻は受けた順（通し番号の順））。列は次の順:

  | 列 | 型・役 | 中身 |
  |---|---|---|
  | `time` | `datetime`・time | リクエストの時刻（DB に残す字。UTC・ミリ秒まで） |
  | `session` | `string`・dimension | セッションの名 |
  | `sessionId` | `string`・dimension | セッションの id。`entity` は `session`・`hidden` は `true`（hexascope（今の heptascope）の組み込みの castlist の表と同じ名と印。セッションの名は出し手の違うセッションで重なりうるので、heptascope は id で表を結ぶ。画面の項目の選びには出ない）。束ねの鍵（`key`）は付けない（リクエスト 1 つで 1 点） |
  | `label_<鍵>` | `string`・dimension | 窓の全部の行のセッションのラベルの鍵ごとに 1 列（鍵の順。どのページも同じ。7.3.0 までは、切った後の行のセッションの鍵）。名は、鍵の字・数字・`_` のほかを `_` にした物（重なれば後ろに `_2`…）。`label` は鍵の字のまま。セッションに無い鍵は null。castlist は鍵の意味を知らず、在る鍵を並べるだけ |
  | `model` | `string`・dimension | リクエストの model の名 |
  | `agent` | `string`・dimension | subagent の種類の名。本会話は `main` |
  | `result` | `string`・dimension | `hit`・`miss`・`after-compaction`（圧縮の直後のリクエストは、当たりも外れもこれ） |
  | `intervalMinutes` | `number`・measure | 前のリクエストからの間隔（分）。`unit` は `min`・`log`・`aggregate` は `median`。`floor`（log の軸の下の端）は `0.01`（0.6 秒。heptascope の既定の 1 では、1 分より短い間隔がみな 1 分に寄る） |
  | `contextTokens` | `integer`・measure | 文脈の大きさ（1 つ前のリクエストの読み + 書きの token。`aggregate` は `max`） |
  | `writeTokens` | `integer`・measure | cache に書いた token の数（5 分と 1 時間の和。`aggregate` は `sum`） |
  | `missCost` | `number`・measure | 外れのリクエストの、cache を書いた額（USD。`currency` は `USD`。当たりは 0。`aggregate` は `sum`） |
  | `requests` | `integer`・measure | リクエストの数（いつも 1。`aggregate` は `sum`） |
  | `misses` | `integer`・measure | 外れの数（DB の `result` が `miss` なら 1、ほかは 0。`aggregate` は `sum`） |
  | `missRatio` | `number`・measure | 外れの割合（`aggregate` は `{"ratio": ["misses", "requests"]}`。値はいつも null で、束ねる側が比を取る）。記述に「1 分以上空いたリクエストか外れのリクエストだけを数えた割合」（1 分未満の当たりは送られないので、分母が欠けている） |

- `hints.defaults.scatter` は、散布図の初めの割り当て（X に間隔・Y に文脈の大きさ・色に結果）。`hints.defaults.space` は、空間の初めの割り当て（X に model・Y にセッション・Z と色と大きさに間隔。5.2.0 から）。`hints.joined` は、castlist の `usage`・`work` の表とこの frame を `session`（`entity` の鍵）で結ぶ手がかり（id `request-intervals-usage-work`。道具の呼びの frame の `tool-use-usage-work` と同じ形）。結んだ点では表ごとにセッションで束ねるので、`intervalMinutes`（`aggregate` は `median`）はリクエストが 2 つ以上のセッションで null になる。外れの数・額・割合（`requests`・`misses`・`missRatio`・`missCost`・`writeTokens`）を使用量と並べて見る結び。
- **ページに分ける**（7.4.0 から。AI-132。7.3.0 までは、3.5 MiB を越える所で古い方の行を切り、`truncated` を `true`・`truncatedBy` を `size` にした）。答えを作りながら大きさを数え、**3.5 MiB（3,670,016 byte）を越える所でページを切り**、続きの印を `next` に返す（終わりのページには `next` が無い）。行は間引かないので、`truncated` はいつも `false` で、`truncatedBy` は書かない。
  - **読み手は、`next` が無くなるまで、同じ `from`・`to` に `next` を付けて読む。**7.3.0 までの読み手で `truncated` だけを見て窓を狭める物は、初めのページ（古い方から始まる）だけを読み、2 ページ目からの新しい方の行を黙って落とすので、上げる前に直す（heptascope は `next` を辿る）。
  - 列（ラベルの鍵）は、どのページも窓の全部から決める。続きの印は、窓と列（ラベルの鍵の並びの指紋）を持ち、続きの問いのたびに窓の全部から引き直して比べる。読む間に、窓のどのセッションも持たない鍵のセッションの行が窓に入ると、続きの問いは 400（`next` を付けずに初めから読み直す）。
  - ページを辿る間に届いた行は、印（前のページの最後の行の時刻と通し番号）より後ろなら出て、前なら読み直すまで出ない（`at` は送り手の時刻で、受けた時刻より 5 分を越えて先の時刻だけを断り、過去の時刻はどれだけ前でも受ける）。
  - 列の記述と初めの 1 行だけで 3.5 MiB を越える窓（ラベルの鍵が多い）は、上限を守れないので 400（窓を狭める）。
- `from > to` の窓と、行の無い窓は、行の無い frame（列はラベルの列の無い 13 本で、どれも空の並び）。
- 答えの形は、heptascope の受け渡しの JSON Schema の写し（`crates/server/tests/heptascope-1.schema.json`）で試験が見る（[作る](development.md)）。

## 道具の呼び

### `GetToolUseFrame` 道具の呼びの frame

`GET /api/frames/tool-use?from=…&to=…[&next=…]`（3.2.0 から。`next` は 7.4.0 から）。`POST /v1/logs` で受けた出来事を、セッションと 1 時間ごとに束ね、heptascope の受け渡しの形（`heptascope/1` の frame。列ごとの値の並び）で返す。heptascope が外のデータソース（`tool-use`）として読む。束ねるのは SQL（`crates/server/src/db.rs` の `TOOL_USE_WINDOW`）。重い読みの接続の、1 つの読む transaction の中で読む。

| 引数 | 中身 |
|---|---|
| `from`・`to` | 出来事の時刻（`at`）の窓。**始めは含み、終わりは含まない**（`from ≤ at < to`）。どちらも要る（無ければ 400）。`to − from` は 31 日まで（越えれば 400 `ValidationException`） |
| `next` | 続きのページの印（7.4.0 から。`GetRequestIntervalFrame` と同じ） |

```json
{
  "protocol": "heptascope/1",
  "source": { "name": "tool-use", "title": { "ja": "道具の呼び", "en": "Tool use" } },
  "from": "2026-11-24T00:00:00Z", "to": "2026-11-25T00:00:00Z", "asOf": "…",
  "fields": [
    { "name": "time", "type": "datetime", "role": "time", "label": { "ja": "時刻", "en": "Time" }, "bucket": "PT1H", "…": "…" },
    { "name": "sessionId", "type": "string", "role": "dimension", "key": true, "entity": "session", "hidden": true, "…": "…" },
    { "name": "session", "type": "string", "role": "dimension", "aggregate": "latest", "…": "…" },
    { "name": "label_tpm_code_mode", "type": "string", "role": "dimension", "label": { "ja": "tpm.code-mode", "en": "tpm.code-mode" }, "aggregate": "latest", "…": "…" },
    { "name": "toolCalls", "type": "integer", "role": "measure", "unit": "{call}", "aggregate": "sum", "…": "…" },
    { "name": "callsPerRequest", "type": "number", "role": "measure", "aggregate": { "ratio": ["toolCalls", "requests"] }, "…": "…" }
  ],
  "values": [["2026-11-24T10:00:00.000Z"], ["019a…"], ["se.1"], ["…"], [42], [null]],
  "truncated": false,
  "hints": { "primary": "callsPerRequest", "defaults": { "scatter": { "x": "time", "y": "callsPerRequest", "color": "label_tpm_code_mode" }, "space": { "x": "time", "y": "session", "z": "callsPerRequest", "size": "toolCalls", "color": "label_tpm_code_mode" } }, "joined": ["…"] },
  "notes": { "unboundRows": 0 }
}
```

- 1 行は「セッション × 1 時間（UTC の時）」で、時刻の順（同じ時はセッションの id の順）。出来事のセッションは、会話の id（`session_id`）を結び付き `claude.session` の値に初めに持ったセッション（出し手は問わない。鍵の結び付きだけを見る）。窓の初めと終わりの 1 時間は、`from`・`to` が時の境に無ければ、窓に入った分だけを数える。窓の初めの 1 時間の行の `time` は、その時の始めでなく `from`（ミリ秒まで）にする（7.2.0 から。行の時刻が窓に入る、heptascope の受け渡しの決まり。7.1.0 までは、その時の始め（窓より前）を返した）。列は次の順:

  | 列 | 型・役 | 中身 |
  |---|---|---|
  | `time` | `datetime`・time | 1 時間の始め（UTC。例 `2026-11-24T10:00:00.000Z`）。`from` が時の途中なら、初めの時の行は `from`（例 `2026-11-24T10:06:59.000Z`。heptascope は `bucket` の枠を 1970-01-01 から数えるので、同じ 10 時の枠に入る）。`bucket` は `PT1H` |
  | `sessionId` | `string`・dimension | セッションの id。`key`（束ねる鍵）・`entity` は `session`（`hints.joined` の結びの鍵）・`hidden`（画面の項目の選び・絞り・表には出さない） |
  | `session` | `string`・dimension | セッションの名（`aggregate` は `latest`） |
  | `label_<鍵>` | `string`・dimension | 窓の全部の行のセッションのラベルの鍵ごとに 1 列（鍵の順。どのページも同じ。名の作り方は `GetRequestIntervalFrame` と同じ）。セッションに無い鍵は null（`aggregate` は `latest`） |
  | `requests` | `integer`・measure | 本会話と subagent の model へのリクエストの数（`query_source` が `main`・`subagent`） |
  | `otherRequests` | `integer`・measure | ほかのリクエスト（圧縮・補いなど）の数 |
  | `toolCalls` | `integer`・measure | 終えた道具の呼びの数（JavaScript の中の呼びも含む） |
  | `callsFromCode` | `integer`・measure | Code Mode の JavaScript の中から出た道具の呼びの数（`from_code` が 1） |
  | `modelCalls` | `integer`・measure | model がじかに出した道具の呼びの数（`toolCalls − callsFromCode`） |
  | `replRuns` | `integer`・measure | 道具 `REPL` の呼びの数（JavaScript を 1 度流した数） |
  | `failedCalls` | `integer`・measure | `success` が false の道具の呼びの数 |
  | `resultBytes` | `integer`・measure | 道具の結果の byte 数の和（`unit` は `By`） |
  | `callsPerRequest` | `number`・measure | リクエスト 1 つあたりの道具の呼び（`aggregate` は `{"ratio": ["toolCalls", "requests"]}`。値はいつも null で、束ねる側が比を取る） |
  | `fromCodeShare` | `number`・measure | 道具の呼びのうち JavaScript の中から出た割合（`aggregate` は `{"ratio": ["callsFromCode", "toolCalls"]}`。値はいつも null） |

  数の列（`requests`〜`resultBytes`）の `aggregate` は `sum`。`unit` は、リクエストの 2 本が `{request}`、呼びの 5 本が `{call}`。
- 当たるセッションの無い会話（名乗っていない会話）の出来事は行にせず、窓の中のその数を `notes.unboundRows` に出す（この数は窓の全部の物で、どのページも同じ値）。
- `hints.primary` は主の量（`callsPerRequest`）。`hints.defaults.scatter` は、散布図の初めの割り当て（X に時刻・Y に `callsPerRequest`。窓にラベル `tpm.code-mode` の列が在る時だけ、色にその列）。`hints.defaults.space` は、空間の初めの割り当て（6.0.0 から。X に時刻・Y に `session`・Z に `callsPerRequest`・大きさに `toolCalls`。色は散布図と同じ）。`hints.joined` は、castlist の `usage`・`work` の表とこの frame を `session`（`entity` の鍵）で結ぶ手がかり（id `tool-use-usage-work`）。
- **ページに分ける**（7.4.0 から。`GetRequestIntervalFrame` と同じ決まり。7.3.0 までは古い方の行を切った）。順と続きの印は時とセッションの id。束ねる SQL はどのページも窓の全部を束ね（列と `notes.unboundRows` を窓の全部から出すため）、印より後ろの行を詰める。続きの印は列の指紋と `notes.unboundRows` も持ち、読む間にどちらかが替わる（名乗っていない出来事が足された・前の出来事が後から登録された会話に結び付いた）と、続きの問いは 400（初めから読み直す）。印と同じか前の「時 × セッション」の数が後から増えても、読み直すまで出ない。
- `from > to` の窓と、行の無い窓は、行の無い frame（列はラベルの列の無い 13 本で、どれも空の並び。`notes.unboundRows` は窓の中の名乗っていない出来事の数）。
- 答えの形は、`GetRequestIntervalFrame` と同じ JSON Schema の写しで試験が見る（`crates/server/tests/tool_events.rs`）。

## 使用量・出来事・仕事の frame

### `GetUsageFrame` 使用量・出来事・仕事の表の frame

`GET /api/frames/usage?from=…&to=…[&table=…][&next=…]`（5.1.0 から）。トークンの使用量（`PutUsage` の行）・出来事（`PutEvent` の行）・仕事の出来事（`PutWork` の行）を、heptascope の受け渡しの形（`heptascope/1` の frame。列ごとの値の並び）で返す。heptascope が外のデータソースとして読む。列・ラベル・手がかりは castlist が決める（`crates/server/src/usage_frame.rs` の `usage_fields`・`event_fields`・`work_fields`・`hints`）。重い読みの接続の、1 つの読む transaction の中で読む。

| 引数 | 中身 |
|---|---|
| `from`・`to` | 時刻の窓（使用量は終わりの時刻、出来事は受けた時刻、仕事は起きた時刻）。**始めは含み、終わりは含まない**。どちらも要る（無ければ 400）。`to − from` は 366 日まで（越えれば 400 `ValidationException`） |
| `table` | 表の名 `usage`（使用量）・`events`（出来事）・`work`（仕事）。無ければ `usage`。ほかの名は 400 |
| `next` | 続きのページの印（前のページの答えの `next`）。同じ窓と表の問いに、そのまま渡す。壊れた印・ほかの表の印は 400 |

- 行は時刻と通し番号の順。答えが 3.5 MiB を越える所でページを切り、続きの印を `next` に返す（終わりのページには `next` が無い）。行は間引かないので、`truncated` はいつも false。
- 使用量の表（`usage`）の行は、額の内訳の在る `PutUsage` の行だけ（内訳の無い、前のバージョンの送り手の行は出さない。額を内訳の列に分けられないため）。agent の無い行の列 `agent` は `main`。
- 使用量の表の列 `cli`・`effort`（6.3.0 から。どちらも dimension で、束ねの鍵（`key`））: `cli` はセッションを動かした CLI（`GetSession` の `cli` と同じ決まりで、登録で送られなかったセッションは鍵の付随する id の種類から引く）、`effort` はその区間の effort（`PutUsage` の `effort`）。どちらも、分からない・送られていない行は `（無し）`。
- 列には、みな日本語と英語の名（`label` の `ja` と `en`）が付く（5.2.0 から。ラベルの列 `label_<鍵>` は、どちらも鍵の字）。
- 表の一覧は、どの表の答えにも手がかりの `hints.tables`（`[{ "name": "usage", "label": { "ja": "使用量", "en": "Usage" } }, …]`）に出す。
- 行のセッションの id の列 `sessionId` は、3 つの表みなに在る（`key`・`entity` は `session`・`hidden`）。`hints.joined` は、この列で表を結ぶ見え方。
- 3 つの表の答えには、手がかり `hints.appendOnly: true` を書く（7.2.0 から。heptascope の HEPTASCOPE-15 の語。足すだけの表で、読む側が直近の窓だけを読み足してよい）。どの表も行は trigger で替わらず消えず、列の記述は窓で替わらない（使用量の列 `agent` の `valueNotes` は、表の全部の値から組む。下の設定の表）。ただし時とともには替わる: 新しい名の agent（`<種類>:<名>`）が届いた時と、解説の file が替わった時（同じ時に読めば、どの窓でも同じ。読む側は列の記述を比べ、違えば全部を読み直す）。出来事の窓の時刻は受けた時刻（castlist の時計）。使用量の `toAt` と仕事の `occurredAt` は送り手の時計で前の時刻も受けるので、遅れて届いた行（2026-12-20〜27 の使用量で 3 時間より遅れた物が 1% ほど）は、読む側が全部を読み直すまで出ない。道具の呼びとリクエストの間隔の frame には書かない（束ねた表と、窓でラベルの列が替わる表）。

起こす時の設定（[動かす](run.md) の「frame に足す設定」）が在れば、frame に次を足す。castlist は行き先を知らず、用語集と link は設定の値のまま書き、解説は設定の URL の file を読んで添える。設定が無ければ、どれも書かない。

| 設定 | frame のどこ | 中身 |
|---|---|---|
| `CASTLIST_FRAME_GLOSSARY_URL` | 列の `term` | 用語集に項の在る列（`totalInputTokens`・`peakTotalInputTokens`・`totalInputTokensPerRequest`・`apiRequestCount`・`inputTokens`・`cacheReadTokens`・`cacheWriteTokens`・`outputTokens`・`agent`・`session`）に、項の URL `<設定の値>/glossary/castlist.<項>` |
| `CASTLIST_FRAME_LINKS` | 列の `links` | 設定に書いた列に、値からの link（`url`・`label`・`except`）。`except` の後ろに、名の無い行の値「（無し）」を足す（書いてあれば足さない） |
| `CASTLIST_FRAME_AGENT_DOCS_URL`（列 `agent` の値の解説の JSON の URL） | 使用量の表の列 `agent` の `valueNotes`（5.2.0 から。5.2.x までは、使用量の表の手がかり `hints.explain` にも URL を書いた。6.0.0 で消した） | file から読んだ、値ごとの解説。`{ "page": "<全体のページ>", "items": { "<値>": { "text": { "ja": "…", "en": "…" }, "url": "<詳しいページ>" } } }`。`page`・`url` と、`text` の片方の言語は無いことがある。解説の無い値は `items` に無い。表の全部の値のうち `<種類>:<名>` の形の物（roster が助手の名を添えた agent type。例 `general-purpose:code-review`）で file に無い物には、`:` の前の種類の解説を写して足す（6.3.0 から。名の順に、`items` が 500 件になるまで。7.2.0 から窓に依らず、同じ時ならどの窓・どのページでも同じ。7.1.x までは窓の内の値だけ。名は process が起きた時に表を 1 度読み、後は `PutUsage` で足した行の名を足す。名が増えて `items` が 500 件を越えると、名の順で後ろの物には付かない）。file を 1 度も読めていない間は、`valueNotes` も無い（[動かす](run.md) の「値の解説の file」） |

## 図と画面

- `GetGraph`（`GET /api/graph?label=鍵:値&from=…&to=…`）: セッションの点と線（今の lightboard の時系列の画面は使わない）。ラベルと、登録を受けた時刻の窓（両端を含む）でセッションの組を絞り、組に触れる線（`from` か `to` が組の中）の全部と、その線の向こうの端のセッション（一歩だけ）も入れる（人の根が切れないように）。どれも無ければ全部のセッション。点も線も受けた順（seq）。重い読みの接続（2 本）の 1 つの読む transaction の中で読み、軽い読みの接続は使わない。引数はどれも 1 つだけ（重ねれば初めの物を使う）。
- `GetTimeline`（`GET /api/timeline?label=鍵:値&from=…&to=…`。1.1.0 から）: タイムラインを描く元の値。引数と、点（`nodes`）と線（`edges`）は `GetGraph` と同じ（同じ絞り・同じ順）。それに、点のセッションの出来事の全部（`events`。受けた順。欄は `sessionId`・`type`・`receivedAt`・`inferred`（推しの幕引きか）・`reason`（`detail.reason` が字の時だけ）で、`detail` の全部は出さない）と、model と effort の行の全部（`settings`。受けた順。`GetSession` の行と同じ形）を足す。4 つの並びは、重い読みの接続の 1 つの読む transaction の中で読んだ、揃った写し。並べる計算（帯・切れ・矢印・目盛り）は、呼ぶ側がする。ページは分けない（並べる計算は、組の全部を 1 度に要る）ので、答えの大きさは、組のセッションの出来事の数で決まる。広い組を引く時は、`label` か期間で絞る。
- 点（`GraphNode`）は登録の欄と、`state`（`GetSession` の `state` と同じ形）と、`currentSettings`（`GetSession` の物と同じ形。無ければ無い）。線は `GetSession` の線と同じ形。

```json
{
  "asOf": "…",
  "nodes": [{ "id": "019a…", "name": "pm.1", "kind": "human", "issuer": "tpm", "sentAt": "…", "receivedAt": "…", "clockSkew": false, "state": { "present": false, "inferred": false } }],
  "edges": [{ "id": "l-1", "type": "launched", "from": "019a…", "to": "019a…", "sentAt": "…", "receivedAt": "…", "clockSkew": false }]
}
```

- 画面は castlist に無い（2.0.0 で外した）。図を描くのは lightboard で、時系列の画面は `ListSessions` と `GetTimeline` の答えから描く（額は `ListUsage`）。

## 守りの層

生成した道と手の道の前に、外から順に掛ける（`crates/server/src/guard.rs`）。断る答えは、生成した層の誤りと同じ restJson1 の形（header `X-Amzn-Errortype` に定義の型の名・本文は JSON の `{"message":…}`）にする。型は `ai.common` の `Forbidden`（403）・`PayloadTooLarge`（413）・`Unavailable`（503）で、service の `errors` に置いたので、どの操作の誤りの型にも入る（送り手は型で受けられる）。

| 順 | 守り | 振る舞い |
|---|---|---|
| 1 | 頭の印 | どの答えにも `X-Content-Type-Options: nosniff` と `Referrer-Policy: no-referrer` を付ける（断った答えにも付く。HTML の答えは無いので、CSP は付けない） |
| 2 | 問い合わせの記録 | 1 つにつき 1 行（method・uri・status・latency。tower-http の TraceLayer）。記録の file にだけ書き、stdout には出さない。断った物も残る |
| 3 | Host と Origin | `Host` が 127.0.0.1・localhost でなければ、`GET`・`HEAD` のほかの要求に `Origin` が付いていれば、403 `Forbidden` |
| 3 | HEAD | `GET` にして通し、本文を捨てる（状態と header は `GET` と同じ。`Content-Length` も。`/api/backup` は除く（この行の終わり））。生成した骨の道は GET だけなので、ここで揃える（`HEAD /healthz` は 200）。GET の無い道の HEAD は、GET と同じ答え（405 か 404）。手の道が重い仕事をしないよう、HEAD だったことを要求の印で渡す（`GET /api/backup` は作らずに header だけを返すので、状態は GET と違いうる（GET が 503 になる時も 200）。本文を流す道なので、GET には `Content-Length` が無く、HEAD には `Content-Length: 0` が付く。上の「手の道」） |
| 4 | 時間切れ | 答えの頭まで 5 秒（`REQUEST_TIMEOUT`）を過ぎれば 503 `Unavailable`（待っている物は捨てる）。本文を送る間は数えないので、大きな backup の file を送る途中では切らない。試験は `Config` で短くする。接続を待つ長さ（書く `WRITE_WAIT` 2 秒・読む `READ_WAIT` 3 秒）は、この時間切れより短くする（混んでいる時に「混んでいる」の 503 が先に答え、送り手が時間切れと見分けられるように。試験で止めている） |
| 5 | 本文の上限 | 2 MiB（`BODY_LIMIT`。axum の既定と同じ）。生成した骨は本文を自分で読むので axum の上限が掛からない。だから守りの層が上限まで先に読み切り、超えれば 413 `PayloadTooLarge`（`Content-Length` の有る無しを問わない。castlist の本文は小さな JSON）。途中で切れた本文は 400 `SerializationException`（生成した層が読めない本文に返すのと同じ型） |

## データ

- DB は SQLite で、表は `crates/server/migrations/` の SQL で作る（[DB](db.md)）。決まり（足すだけの trigger・seq・外のキー）は表が持つ。
- 台帳は足すだけで、書き替えも消しもしない。同じ id は 2 度足さない。
- id の値（セッションの UUID v7・出来事・線・設定・トークンの使用量・仕事の出来事・リクエストの間隔と cache・待ちの送り手の id）は変えない（artifact-shelf・message-records（前の名 pagetray）の送り手と roster が、同じ id を送り続けるため）。
- 「最新」は seq で決める（受けた順）。ただし、セッションの最後の待ち（`include=wait` の `wait`）は、送り手の通し番号 `n` の大きい方で決める。`receivedAt` は戻らない（書く transaction の中で、今と、どの表の最新の `receivedAt` の遅い方にする）。
- 0.4.x の DB は、v1.0.0 の image の `migrate` で新しい volume へ移した（AI-36 の切り替え。手順と照らしは [release を出す](release.md) の「切り替え（済み）」）。0.4.x から移した行の送り手の時刻は送られた字のまま残り（時差の付いた字もある）、読む所が UTC に直して返す。
- server（`Db::open` と binary）は、後のバージョン（移行を足したバージョン）が書いた DB（`_sqlx_migrations` に、この server の移行の最も新しいバージョンより後の移行がある物）を、移行を当てずに断る（訳は「この server より新しいバージョンの DB。…書いたバージョンの image で起こす」）。記録の置き場（`logs/`）と WAL の file（`-wal`・`-shm`）は書く。ほかの合わない移行（中身の写しの違うバージョンなど）も、移行を当てずに「DB の移行に落ちた」で断る。binary は 1 で終わる。試験は `crates/server/tests/migrations.rs`（出した migrations の中身が 1 byte も替わっていないことも見る）。
- 同じ id で同じ本文かを見る写し（`body_hash`）は、下の形で取る。0.4.x から移した行の写しは 0.4.x の本文の形の物なので、その行と同じ id を送り直すと 409 になる。特別な決まり（移した印で 200 にする）は置かない: 送り手の roster は 409 を「もう在るので済んだ」とみなす。
- 写しの形（`crates/server/src/body.rs`。替えれば、前に受けた物の送り直しが 409 になる）:
  1. 本文の欄を、定義の名の JSON の物にする。道の id は入れない。出来事は `issuer`・`by`・`type`・`detail`・`sentAt`、線は `issuer`・`type`・`from`・`to`・`sentAt`、model と effort は `issuer`・`by`・`model`・`effort`・`source`・`sentAt`。トークンの使用量は `issuer`・`by`・`model`・`agent`（main の API リクエストと、agent を送らない Codex CLI の会話の行なら欄ごと無い）・`speed`・`serviceTier`・`fromAt`・`toAt`・`turns`・`inputTokens`・`outputTokens`・`cacheReadTokens`・`cacheWrite5mTokens`・`cacheWrite1hTokens`・`webSearchRequests`・`webFetchRequests`・`costMicroUsd`・`maxContext`・`buckets`・`sentAt`（`fromAt`・`toAt` は DB に残す字（UTC・ミリ秒まで・24 字）、`buckets` は `bucket` の順に並べた物。同じ時刻の違う書き方と、段の並びの違いは、同じ本文）。額の内訳（`inputCostMicroUsd`・`outputCostMicroUsd`・`cacheReadCostMicroUsd`・`cacheWrite5mCostMicroUsd`・`cacheWrite1hCostMicroUsd`）は、送られた時だけ入れる（送られなければ欄ごと無い。内訳の入る前に受けた行の写しと同じ字になるので、前の形の本文の送り直しは 200 のまま。内訳を付けて送り直せば 409）。`effort`（6.1.0 から）も、送られた時だけ入れる（同じ訳で、effort の無い本文の送り直しは 200 のまま。effort を足す・外す・替えると 409）。鍵は前の名（`turns`・`maxContext`・段の `turns`）のまま: 3.0.0 で API の名を `apiRequestCount`・`peakTotalInputTokens`・段の `apiRequestCount` に替えたが、写しは前の名の鍵で組み、値は新しい名の欄の値を入れる（2.5.0 までに受けた行を新しい名で送り直しても、同じ写しになる）。仕事の出来事は `issuer`・`by`・`kind`・`occurredAt`・`key`・`sentAt` と、送られた時だけ `verdict`・`round`・`light`・`target`・`targetKind`・`incidentType`・`tags`（送られなければ欄ごと無い。`occurredAt` は DB に残す字（UTC・ミリ秒まで・24 字）、`tags` は送られた並びの字の配列なので、並びの違いは違う本文）。リクエストの間隔と cache は `issuer`・`by`・`at`・`model`・`gapMs`・`contextTokens`・`cacheReadTokens`・`cacheWrite5mTokens`・`cacheWrite1hTokens`・`result`・`afterCompaction`・`writeCostMicroUsd`・`sentAt` と、送られた時だけ `agent`（本会話なら欄ごと無い。`at` は DB に残す字（UTC・ミリ秒まで・24 字））。鍵 `gapMs` は前の名のまま: 4.0.0 で API の名を `intervalMs` に替えたが、写しは前の名の鍵で組み、値は `intervalMs` の値を入れる（3.3.x までに受けた行を新しい名で送り直しても、同じ写しになる）。待ちは `issuer`・`by`・`n`・`kind`・`hand`・`changedAt`・`sentAt` と、送られた時だけ `text`（種類だけの待ちなら欄ごと無い。`changedAt` は DB に残す字（UTC・ミリ秒まで・24 字））。
  2. `detail` は、無ければ（JSON の null も）空の物 `{}`。`by`・`from`・`to` は送られた参照の字（`種類:値`）のまま。
  3. `sentAt` は DB に残す送り手の時刻と同じ字（UTC の RFC 3339。秒の下は要る桁だけ。例 `2026-11-24T00:00:00Z`・`2026-11-24T00:00:00.5Z`）。同じ時刻の違う書き方は同じ字になる。
  4. どの深さの物も鍵を UTF-8 の byte の順に並べ、空白を入れずに書く。字と数は serde_json の書き方（字は `"`・`\`・制御文字だけを escape する。小数は短い字）。
  5. その字の UTF-8 の byte の SHA-256 を、小文字の 16 進 64 字にする。
- 出来事の `detail` は、4 の形（鍵を並べた字）で残す。

## `GetHealth`

`GET /healthz` は `{"status":"ok","version":"…","now":"…"}`。`now` は castlist の今の時刻（送り手の roster が、自分の動く host の時計との差を測る）。

## 後で決める物（候補）

- 鍵でない付随する id に、鍵と同じ種類の物を入れられる（例 `[claude.session:s-1, claude.session:s-2]`。s-2 は鍵でない行で残り、後で s-2 を鍵にした登録は別のセッションを作る）。
- `asOf` は壁の時計から取るが、書く時の `receivedAt` は 10 の表の最新より前にならないよう決める。host の時計が戻ると、答えの `asOf` が同じ答えの行の `receivedAt` より前になり得る。読む transaction の中で表の最新を読み、今との遅い方を `asOf` にするかを決める。
- `asOf` から後を問う時の抜け: 書く側は受けた時刻を transaction の初めに決め、その後で commit する。だから、受けた時刻が前の答えの `asOf` より前で、まだ commit していなかった行は、次に `from=<前の asOf>` で問うても入らない。読み手は、前の `asOf` より書く鍵の待ち（2 秒）ほど前から重ねて問い、id で重なりを除く。直すなら、読む写しの中の 10 の表の最新の `receivedAt` を「次の起点」として返す欄を足す（`asOf` の意味は替えない）。
