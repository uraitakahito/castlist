# 変えたこと

バージョンごとに、API（[docs/src/api.md](docs/src/api.md) の `/api/`。定義は `model/`）と DB の移行（`crates/server/migrations/`）が変わったかを書く。0.4.x までの節の API は `/v1/`、移行は repo の頭の `migrations/` の物（もう無い）。release の workflow は、tag のバージョンの節（`## <バージョン>`）が無いと何も出さない（`ci/check-release-version.sh`）。

## 7.4.0

リクエストの間隔と cache の frame（`GetRequestIntervalFrame`）と道具の呼びの frame（`GetToolUseFrame`）を、使用量の frame と同じく、行を切らずにページに分けて続きの印 `next` を返すようにした版（AI-132。heptascope の HEPTASCOPE-20 で、31 日の「リクエストの間隔と cache」が「途中まで」で止まっていた。31 日は約 20,000 行・約 5.8 MiB あり、7.3.0 は答えを 3.5 MiB に収めるため古い方の約 8,300 行を切っていた。CEO の決め「お勧めで」）。

- **API（足した・答えが替わる）**: 2 つの frame の問いに `next`（任意。前のページの答えの `next` をそのまま渡す）、答えに `next`（任意。続きの印。窓の行がそのページで終わりなら無い）を足した。答えが 3.5 MiB を越える所でページを切り、行は切らない（`truncated` はいつも `false`。`truncatedBy` は欄を残して書かない）。行の順は前と同じ（request-intervals は時刻と通し番号、tool-use は時とセッションの id）。31 日の窓の上限は替えていない。
  - ラベルの列（`label_<鍵>`）は、窓の全部の行のセッションの鍵で決め、どのページも同じ（7.3.0 までは、切った後の行のセッションの鍵。heptascope は、続きのページの列が 1 ページ目と違うと 502 にする）。tool-use の `notes.unboundRows` も窓の全部の数で、どのページも同じ値。
  - 続きの印は frame の種類・窓・列の指紋（tool-use は `unboundRows` も）を持つ。壊れた印・ほかの frame か窓の印は 400。読む間に列（窓のどのセッションも持たない鍵のセッションの行が入った）か `unboundRows` が替わると、続きの問いは 400 で、初めから読み直す。
  - 列の記述と初めの 1 行だけで 3.5 MiB を越える窓（ラベルの鍵が多い）は 400（窓を狭める）。
- **読む側（移る条件）**: 読み手は `next` が無くなるまで、同じ `from`・`to` に `next` を付けて読む。7.3.0 までの読み手で `truncated` だけを見て窓を狭める物は、7.4.0 では初めのページ（古い方から始まる）だけを読み、2 ページ目からの新しい方の行を黙って落とす（7.3.0 は古い方を落としたので、欠ける側が逆になる）。定義の上は任意の欄を足すだけだが、読める行は替わる。読み手を確かめた: heptascope は `next` を辿る（替える要は無い。1 回の問いで 64 ページ・48 MiB まで継ぐ）。roster・message-records・artifact-shelf・callboard の生成した client はこの 2 つの操作を持つが、呼ぶ code は無い。roster は、定義が替わる版なので、release の手順（[release を出す](docs/src/release.md) の 7）どおり `.castlist-version` とそれを名指す試験・定義の留めと client を 7.4.0 に替える（この 2 つの操作は呼ばないので、振る舞いは替わらない）。message-records・artifact-shelf・callboard は、この 2 つの操作を呼ばず `common.smithy` も替わらないので留めたままでよい。lightboard は frame を読まない。
- **定義（`model/` が替わる）**: `castlist.smithy` の 2 つの操作の入力と出力に `next`、例 `GetRequestIntervalFrameRequestWithNext`・`GetToolUseFrameRequestWithNext` を足し、説明と `truncated`・`truncatedBy` の字を直した。作り直した `crates/castlist-sdk` の差も、この欄と例と字だけ。`common.smithy` は替えていない。
- **DB の移行**: 無い（索引も足していない。request-intervals のページは今の時刻の索引 `request_intervals_at` の順に読む）。7.3.0 の image へ同じ volume で戻せる。戻す時は、heptascope を先に戻す（新しい heptascope と 7.3.0 の組みでは、切った答えを「途中まで」と出す）。
- **試験**: `tests/request_intervals.rs`・`tests/tool_events.rs` の「3.5 MiB を越える所で古い方の行を切る」試験を、ページの試験に替えた: 鍵の違うラベルのセッションが同じ時刻（同じ時）に並ぶ 3.5 MiB を越える固定のデータで、同じ時刻の行がページの境をまたぐこと・どのページも上限の内で列・手がかり・注が同じこと・全ページを継いだ物が DB から 1 度に引いた期待の表（tool-use は見本から作った表）と行も値も一つずつ合うこと。壊れた印・中身だけを壊した印・別の窓の印・読む間に列か `unboundRows` が替わった印の 400、列だけで上限を越える窓の 400 も足した。新しい SQL を `LOOKUPS` に足し、時刻の索引で並べ直さずに読むことを `explain query plan` で見る。
- **docs**: [API](docs/src/api.md) の 2 つの frame の「ページに分けない」をページの決まりに書き替え、`next` の引数とラベルの列の説明を直した。README と [概要](docs/src/index.md) の版の字、[動かす](docs/src/run.md) の版。
- **動かし方**: image の版を替えて起こし直す（移行は無い。[動かす](docs/src/run.md) の「版を上げる」。roster で動かす環境では、DevOps Engineer メンバーが `roster castlist upgrade` で上げる）。heptascope より先に上げる。設定の名と形は 7.3.0 と同じ。

## 7.3.0

セッションに、外へ書く課題の名（`externalKey`）の任意の欄を足す版（roster の t-ga44 plan-7 の 7b）。roster が課題の Key をローカルの番号（`local-12`）にそろえた後も、共有の課題（Jira の `CAPTURE-607` など）の対の課題を受け持つメンバーは、git の branch の頭・PR の題に Jira・GitHub の Key を書く。名簿の Key（ラベル `tpm.key`）はそのまま残し、外へ書く名を別の欄で持って、lightboard が CI の run（branch の頭の Key）を受け持つセッションに結べるようにする。欄を足すだけで、前の呼ぶ側は壊れない。

- **API（足した。セッションの外へ書く課題の名）**: `RegisterSession` の本文に `externalKey`（任意。型 `ExternalKey`: Jira の `ABC-12` か GitHub の `owner/repo#12`。100 字まで。形の外れは 400）を足した。新しく作った時だけ、送られたまま書く（鍵が既にあれば読まない。ラベル・`cli` と同じ）。`GetSession` と、`ListSessions` の行・`GetSessionLineage` の点（`SessionRow`）に `externalKey` を足した。送られなかったセッション（7.2.x までに登録した物も）は欄ごと無い（ほかから引かない）。
  - 作った時だけ書くので、セッションが居る間に外へ書く名が替わった時（動いている課題を後から共有の課題の対にした時）は、そのセッションの欄は替わらず、次のセッション（`/clear`・起こし直し）から新しい名になる。それまで lightboard は、その課題の CI の run をそのセッションに結べない。
- **足さなかった所**: 仕事の出来事（`PutWork`・`ListWork`）の `key` は名簿の Key のまま残し、外へ書く名の欄は足していない（lightboard の merged の弧は、記録を送ったセッションか、名簿の Key を受け持つ者へ引くので、外へ書く名を読まない）。`ListUsage`・`ListWork` の `sessions` と図の点（`GetGraph`）にも足していない。
- **定義（`model/` が替わる）**: `castlist.smithy` に型 `ExternalKey`、`sessions.smithy` に上の欄と、`RegisterSession` の例 `RegisterSessionRequestWithExternalKey` を足した。作り直した `crates/castlist-sdk` の差も、この欄と例だけ。`common.smithy` は替えていない。
- **DB の移行 0014（`0014_session_external_key.sql`）**: `sessions` に列 `external_key`（空を許す。`CHECK` は長さ 1〜100 と字の種類）を足すだけ。行は書き替えない。**この版を当てた volume は、前の版（7.2.x）の image では開けない**（7.2.x は後の版の移行を当てた DB を断る）。0014 に戻す移行は無い。
- **戻し方**: 上げる前に取ったバックアップからリストアし、7.2.0 の image で起こす（バックアップの後に受けた行は失う。お勧めは、戻さずに直す版を出すこと。[動かす](docs/src/run.md) の「版を上げる」と「バックアップからリストアする」）。
- **読む側**: 替える要は無い（欄を足しただけ）。外へ書く名を送るには roster、読むには lightboard の定義の留めを 7.3.0 の物に替える（t-ga44 の 7c・7d。roster が送り始めるのは、castlist を 7.3.0 に上げてから。7.2.x は本文の知らない欄を断らずに読み飛ばすので、上げる前に送った名は残らない）。message-records・artifact-shelf・heptascope は留めたままでよい（`common.smithy` と frame は替えていない）。
- **試験**: `tests/register.rs` に `externalKey`（作った時だけ送られたまま書き、鍵が既にあれば書かない・送らなければ欄ごと無い・形の外れは 400）の試験を足した。`tests/migrations.rs` に 0014 の試験（0013 までの DB に前の形の行を入れて当て、前のセッションに欄が無いこと・前の鍵の登録は名を書かないこと・DB の `CHECK`）を足し、0014 をまだ出していない移行に足し、「後の版の DB」の番号を 15 にした。`tests/db.rs` の移行の数を 14 にした。
- **docs**: [API](docs/src/api.md) の `RegisterSession`・`GetSession`・セッションの一覧の 1 行に `externalKey` を、[DB](docs/src/db.md) に列と移行を書いた。README と [概要](docs/src/index.md) の版の字、[動かす](docs/src/run.md) の版。 文書の食い違いの直し: API の「セッションの一覧の 1 行」に、6.1.0 からある `cli` の説明と例が無かったので足した。
- **動かし方**: 上げる前に「DB のバックアップを取る」をし、image の版を替えて起こし直す（移行が流れる。[動かす](docs/src/run.md) の「版を上げる」。roster で動かす環境では、DevOps Engineer メンバーが `roster castlist upgrade` で上げ、移行の足された版は TPM メンバーに相談してから `--migrate` で当てる）。

## 7.2.0

道具の呼びの frame（`GetToolUseFrame`）が、問いの窓の始め `from` が時の途中の時に、窓より前の時刻（その時の始め）の行を返していたのを直した版（roster の t-yuxs。heptascope の受け渡しの決まり「データソースは、その窓に入る行を返す」に合わせる。HEPTASCOPE-15 のメンバーが、`from=…T19:06:59Z` の問いに `time` が `…T19:00:00.000Z` の行が返るのを見つけた）。あわせて、使用量の frame の 3 つの表に手がかり `appendOnly` を足した。

- **API（値が替わる）**: `GetToolUseFrame` の答えの、窓の初めの 1 時間の行の `time` を、その時の始めでなく `from`（DB に残す形・ミリ秒まで）にした。数の列（窓に入った出来事だけを数える）・ほかの時の行の `time`・列と欄の名と形は替えていない。`from` が時の境なら、答えは前と同じ。heptascope は `bucket`（`PT1H`）の枠を 1970-01-01 から数えるので、その行は前と同じ時の枠に入る。
- **minor にした訳**: 手がかりに語（`appendOnly`）を足したので minor にした。道具の呼びの frame の時刻の直しだけなら、決まりから外れていた値の直しで patch に当たる（答えの形・定義の形・DB の移行は替わらず、7.1.0 へ戻せる。4.1.1 と同じ筋）。
- **読む側**: 替えなくてよい。heptascope の画面では、窓の初めの時の点の時刻の見えが `from` になる（束ねた点は遅い時刻を取る）。束ねの枠と数は替わらない。この frame は束ねた表なので、窓を継ぎ足して読む cache には向かない（前に読んだ初めの時の行と、新しい窓の初めの時の行が同じ枠で足され、継ぎ目の時が 2 重になる）。読む側は窓ごとに全部を読む。
- **API（足した。手がかり）**: `GetUsageFrame` の 3 つの表（使用量・出来事・仕事）の答えの `hints` に `appendOnly: true` を足した（heptascope の HEPTASCOPE-15 の語。足すだけの表で、読む側は直近の窓だけを読み足してよい。CEO の決め「HEPTASCOPE-15は実装に進めてください」「HEPTASCOPE-15はお勧めで」と Director の指示）。使用量の `toAt` と仕事の `occurredAt` は送り手の時計で、遅れて届いた行（使用量で 3 時間より遅れた物が 1% ほど）は、読む側が全部を読み直すまで出ない。今の heptascope（0.40.x）は知らない語として捨てる。
- **API（値が替わる。列の記述）**: 使用量の表の列 `agent` の `valueNotes` に足す `<種類>:<名>` の値の解説を、窓の内の値でなく表の全部の値から組むようにした（列の記述を窓で替えないため。`appendOnly` の決まり）。窓に出ない名の agent の解説も載る。名は process が起きた時に表を 1 度だけ端から読み、後は `PutUsage` で足した行の名を memory に足す（頼みのたびに表を読まない）。列の記述は、同じ時ならどの窓でも同じで、新しい名の agent が届いた時と解説の file が替わった時に替わる。
- **定義（`model/` が替わる。doc の字だけ）**: `castlist.smithy` の `GetToolUseFrame` の説明の、時刻の列の字。作り直した `crates/castlist-sdk` の差も、この字だけ。
- **DB の移行**: 無い。7.1.0 の image へ同じ volume で戻せる（戻すと、初めの時の行の `time` も、その時の始めに戻る）。
- **試験**: `tests/tool_events.rs` に、窓の始めが時の途中の時、初めの時の行の `time` が `from` で、数が窓に入った出来事だけで、どの行の時刻も窓に入ることを見る試験と、窓が 1 つの時の中で 2 つのセッションの行がどちらも `from` になること・窓の始めが時の境ちょうどなら時の始めのままなことを見る試験を足した。`tests/value_notes.rs` の名の agent の解説の試験を、窓の外の値にも足し、行の無い窓でも列の記述が同じことを見るようにした。`tests/usage_frame.rs` の手がかりの試験に `appendOnly` を足した。
- **docs**: [API](docs/src/api.md) の道具の呼びの frame の行と `time` の列の説明、README と [概要](docs/src/index.md) の版の字、[動かす](docs/src/run.md) の版。
- **動かし方**: image の版を替えて起こし直す（移行は無い。[動かす](docs/src/run.md) の「版を上げる」。roster で動かす環境では、DevOps Engineer メンバーが `roster castlist upgrade` で上げる）。設定の名と形は 7.1.0 と同じ。

## 7.1.0

lightboard の「相関図」の画面が「時系列」になり、path が `/graph/network` から `/timeline` に替わったのに合わせ、セッションの行の `url` を `/timeline?session=<id>` にした版（roster の t-u35f。CEO の決め「t-u35fは1. 時系列 2. URLは替えて」と、前の URL の送りへの「不要です。」。lightboard は前の path を送らない）。

- **API（値が替わる）**: セッションの行（`SessionRow`。セッションの一覧・1 つのセッション・系譜などの答えに載る）の `url` を `/graph/network?session=<id>` から `/timeline?session=<id>` にした。欄の名と形は同じ。今の lightboard と roster は、この欄を読まない（lightboard は画面の中で、roster は `ROSTER_CALLBOARD_URL` から自分で URL を作る）。
- **定義（`model/` が替わる）**: `sessions.smithy` の `url` の説明と、操作の例 3 つの値。作り直した `crates/castlist-sdk` の差も、この字だけ。
- **DB の移行**: 無い。7.0.0 の image へ同じ volume で戻せる（戻すと `url` も前の path に戻る）。
- **docs**: [API](docs/src/api.md) の `url` の説明と例、[動かす](docs/src/run.md) の確かめの画面の URL と版、README と [概要](docs/src/index.md) の「相関図」の字。
- **動かし方**: image の版を替えて起こし直す（移行は無い。[動かす](docs/src/run.md) の「版を上げる」。roster で動かす環境では、DevOps Engineer メンバーが `roster castlist upgrade` で上げる）。lightboard の `/timeline` が出た後に上げる。

## 7.0.0

frame を読む側の heptascope が、列のまとめ方の欄の名を `agg` から `aggregate` に替えたのに合わせ（heptascope 0.40.0。CEO の決め「略すとわからないのでaggregateに変更してください。」。heptascope は前の名を読まない）、**3 つの frame の列の欄 `agg` を `aggregate` に替えた**版（ai の t-2kbj）。読む側を壊すので 7.0.0。

- **API（替えた。frame の列の欄の名）**: `GetRequestIntervalFrame`・`GetToolUseFrame`・`GetUsageFrame` の答えの `fields[].agg` を `fields[].aggregate` にした。値（`sum`・`max`・`min`・`latest`・`median` の字か `{"ratio": [分子, 分母]}`）と、どの列に付くかは替えていない。受け渡しの名（`heptascope/1`）も同じ。
- **定義（`model/` が替わる）**: `castlist.smithy` の `FrameField` の member `agg` を `aggregate` にし、3 つの frame の操作の例と doc の字も替えた。作り直した `crates/castlist-sdk` の差も、この名だけ（Rust の欄と関数も `aggregate`）。`common.smithy` は替えていない。
- **DB の移行**: 無い。6.5.x の image へ同じ volume で戻せる（戻すと、欄の名も `agg` に戻る。下の「読む側」）。
- **読む側**: **heptascope 0.40.0 と間を空けずに続けて上げる**。片方だけが替わった間の崩れは、向きで違う: heptascope 0.40.0 が先なら、castlist が 7.0.0 になるまで castlist のデータソースは読めない（0.40.0 は列に `agg` があると誤りにする。`/api/frame` は 502）。castlist が先なら、heptascope が 0.40.0 になるまで、0.39.x は `aggregate` を知らない欄として捨て、比・最大の列を既定のまとめ方（量は和）でまとめて、黙って違う値を出す（順を決めるのは当て直しを頼む側）。上げた後、開いている heptascope の画面は読み込み直す（まとめ方を読むのは画面）。roster は、定義の留めを 7.0.0 の物に替える。castlist の定義の写しから作った client を持つ repo（callboard・token-usage-view・lightboard など）は、frame の操作を呼んでいないので、次に定義を写し直す時に付いてくる。
- **試験**: frame の形を見る JSON Schema の写し（`crates/server/tests/heptascope-1.schema.json`）を、heptascope の tag `v0.40.0` の物に写し直した（列の欄 `aggregate`。前の名 `agg` は `false` で禁じる）。3 つの frame の試験が見る欄の名を替え、`tests/request_intervals.rs` に、数の列のまとめ方の値がみな前と同じことと、どの列にも `agg` が無いことを足した。
- **試験（小さい直し。AI-94 の残り）**: `tests/guard.rs` の時間切れの試験から、実時間の上限（1 秒）を外した（時間切れが先に答えたことは、答えの文で見る）。`tests/concurrency.rs` の注の接続の待ちを、書く接続 2 秒・読む接続 3 秒にした。
- **注**: `crates/server/src/get_graph.rs` の頭の注を、今の lightboard の画面は `GetGraph` を使わない（呼ぶのは callboard の e2e の試験）と直した。API は替えていない。
- **docs**: [API](docs/src/api.md) の 3 つの frame の例と列の表、[作る](docs/src/development.md) の `Document` の欄の名。
- **動かし方**: heptascope 0.40.0 と並べて、image の版を替えて起こし直す（移行は無い。[動かす](docs/src/run.md) の「版を上げる」。roster で動かす環境では、DevOps Engineer メンバーが `roster castlist upgrade` で上げる）。設定の名と形は 6.5.2 と同じ。

## 6.5.2

`GET /api/backup` の守りを締める版（ai の t-w33t。artifact-shelf 2.2.3・local-issues 0.2.1・message-records 5.1.3 と同じ形）。API の形（定義 `model/`）と DB の移行は替わらない（6.5.0 の volume のまま上げ下げできる）。

- **`GET /api/backup` は、`Sec-Fetch-Site` が無いか `none`（人が URL を打った）の時だけバックアップを作る**。`Origin` の付いた要求と、`Sec-Fetch-Site` が `none` でない値（`same-origin`・`same-site`・`cross-site`・知らない値・空・`none` と並んだ値）の要求は、作る前に 403 `Forbidden` で断る（`HEAD` も）。6.5.1 は `cross-site` だけを断っていたので、127.0.0.1 の別の口のページ（artifact-shelf の置いたページ・lightboard など）の `<img src="http://127.0.0.1:8802/api/backup">` は `same-site` で通り、そのたびに DB をまるごと写していた。`curl`・roster はどちらの header も付けないので、今どおり取れる。
- **試験**: `tests/backup.rs` の断る試験に `same-origin`・`same-site`・知らない値・空・`none` と `same-site` の並びを足した。返る試験を `none` だけにした（名を `backup_from_a_typed_url_is_served` に替えた）。
- **docs**: [API](docs/src/api.md) の手の道の守りの行。`HEAD` の項に、状態 200 と `Content-Length: 0` を書き足した（t-99v5 のレビューの残り）。
- **動かし方**: image の版を替えて起こし直す（移行なし。roster で動かす環境では、DevOps Engineer メンバーが `roster castlist upgrade` で上げる）。

## 6.5.1

`GET /api/backup` の守りを足す版（ai の t-99v5。artifact-shelf 2.2.1（t-qka5）と同じ穴を同じ形で塞ぐ）。API の形（定義 `model/`）と DB の移行は替わらない（6.5.0 の volume のまま上げ下げできる）。

- **`GET /api/backup` は、`Origin` の付いた要求と `Sec-Fetch-Site: cross-site` の要求を、バックアップを作る前に 403 `Forbidden` で断る**。守りの層は `GET`・`HEAD` の `Origin` を通していたので、ほかの site のページが `<img src="http://127.0.0.1:8802/api/backup">` を繰り返し読ませると、そのたびに DB をまるごと `VACUUM INTO` で写していた（中身はそのページから読めないが、CPU と volume の書き込みを使う）。`curl`・roster はどちらの header も付けないので、今どおり取れる。断る文は「browser の中のページからのバックアップの頼みは受けない」・「Backups are not served to pages in the browser」（誤りの文 `backup-from-page`）。`Sec-Fetch-Site: same-site`（127.0.0.1 の別の口のページ）は、artifact-shelf 2.2.1 と同じく断らない。
- **`HEAD /api/backup` は、バックアップを作らずに header（`Content-Type: application/vnd.sqlite3`・`Content-Disposition`）だけを返す**（前は GET と同じに作ってから本文を捨てていた）。守りの層が `HEAD` を `GET` に替える時に印を付け、手の道がそれを見る。`HEAD` の状態は GET と違いうる（GET が 503 になる時も 200）。本文を流す道なので、GET には `Content-Length` が無く、`HEAD` には `Content-Length: 0` が付く。
- **試験**: `tests/backup.rs` に、重い読みの接続をみな握ったまま断る答えが待たずに返る（作ろうとしていない）こと・`HEAD` が header だけを返すこと・`same-origin`・`same-site`・`none` は今どおり返ることを足した。`tests/locales.rs` に文の写し。
- **docs**: [API](docs/src/api.md) の手の道と守りの層の表。
- **動かし方**: image の版を替えて起こし直す（移行なし。roster で動かす環境では、DevOps Engineer メンバーが `roster castlist upgrade` で上げる）。

## 6.5.0

待ちの種類に `ceo`（CEO の答え待ち）を足す版（ai の t-pdu8。利用者の役職名を Product Manager から CEO に替える段 C1 で、roster が C2 から送る `ceo` を前もって受けるため）。受ける値を足すだけで、前の呼ぶ側は壊れない。

- **API（足した。待ちの種類）**: `PutWait` の `kind` に `ceo` を足した（`work`・`pm`・`ceo`・`tpm`・`review`・`lead`・`other`）。`pm` は `ceo` の前の名として、同じ意味で受け続ける。castlist は送られた字をそのまま残して返し、`pm` を `ceo` に読み替えない（一覧の `include=wait` の `wait.kind` も、送られた字のまま）。
- **定義（`model/` が替わる）**: `castlist.smithy` の `WaitKind` の pattern に `ceo` を足し、注を替えた。作り直した `crates/castlist-sdk` の差は、pattern の字と注だけ。例は前の値（`pm`）のまま。`common.smithy`（頭の注）と `sessions.smithy`（doc の字）は注の字だけが替わった（shape は同じ）。frame の受け渡しの名（`heptascope/1`）と JSON Schema も替わっていない。
- **DB の移行 0013（`0013_waits_ceo.sql`）**: SQLite は列の `CHECK` を替えられないので、表 `waits` を作り直す（足すだけの trigger を外し、表の名を `waits_old` に替え、0011 と同じ字（種類の `CHECK` に `ceo` を足しただけ）で `waits` を作り、行を `seq` ごと写し、`sqlite_sequence` の続きを引き継いでから前の表を消し、trigger を同じ字で付け直す）。行の値・本文の写し・索引・trigger・`seq` の続きは替わらない（前に受けた待ちの送り直しは 200 のまま）。**この版を当てた volume は、前の版（6.4.x）の image では開けない**（6.4.x は後の版の移行を当てた DB を断る）。0013 に戻す移行は無い。
- **戻し方**: 上げる前に取ったバックアップからリストアし、6.4.0 の image で起こす（バックアップの後に受けた行は失う。お勧めは、戻さずに直す版を出すこと。[動かす](docs/src/run.md) の「版を上げる」と「バックアップからリストアする」）。
- **読む側**: 替える要は無い（受ける値を足しただけ）。lightboard は、`ceo` を `pm` と同じに読む版を web-capture が出す（取り決め t-pdu8 plan-3）。
- **送り手の順**: `ceo` を送る roster（C2）は、castlist を 6.5.0 に上げてから入れる（6.4.x は `ceo` を 400 で断る）。
- **試験**: `tests/migrations.rs` に 0013 の試験（0012 までの DB に待ちを入れて当て、行・表の字・索引と trigger・`seq` の続きが同じ、`ceo` と `pm` の待ちを足せる、UPDATE・DELETE と知らない種類を断る）を足し、0012 を出した移行の表に移し（6.4.0 で出したのに、まだ出していない物に残っていた）、「後の版の DB」の番号を 14 にした。`tests/waits.rs` に `ceo`。
- **docs・字**: [API](docs/src/api.md) の `PutWait` の種類、[DB](docs/src/db.md) の `waits` と移行。利用者の役職名を Product Manager から CEO に替えた（前の版の節・出した移行の file・glossary から引く断片は替えない）。
- **動かし方**: 上げる前に「DB のバックアップを取る」をし、image の版を替えて起こし直す（移行が流れる。[動かす](docs/src/run.md) の「版を上げる」。roster で動かす環境では、DevOps Engineer メンバーが `roster castlist upgrade` で上げ、移行の足された版は TPM メンバーに相談してから `--migrate` で当てる）。

## 6.4.0

使用量の行に、長い入力の割増（total input tokens が model の境を越えた API リクエストの、高い値段）の数・余分の額・境を残す版（ai の t-6pqc。lightboard が、25,000 刻みの段に頼らずに割増を出すため）。任意の欄を足すだけで、前の呼ぶ側は壊れない。

- **API（足した。長い入力の割増）**: `PutUsage` の本文と答え・`ListUsage` の行に、`longRequestCount`（長い入力の値段で数えた API リクエストの数）・`longExtraCostMicroUsd`（割増で余分になった額。100 万分の 1 ドル）・`longThresholdTokens`（その model の境）を足した。どれも任意。数と額は 2 つとも付けるか付けない・境は 2 つと一緒・数は行の `apiRequestCount` まで・額は行の `costMicroUsd` まで・数が 0 なら額も 0・数が 1 以上なら境が要る（外れたら 400）。境と値段は送り手が持ち、castlist は持たない。送られた時だけ本文の写しに入れるので、前の形（欄無し）の送り直しは 200 のまま。同じ id に欄を足す・外す・替えると 409。
- **定義（`model/` が替わる）**: `castlist.smithy` に上の 3 つの欄（`effort` の後の終わり）と型 `LongThreshold` を足した。作り直した `crates/castlist-sdk` の差も、この欄だけ。`common.smithy` は替えていない。frame の受け渡しの名（`heptascope/1`）と JSON Schema も替わっていない（`GetUsageFrame` には欄を足していない）。
- **DB の移行 0012（`0012_usage_long.sql`）**: `usage` に列 `long_request_count`・`long_extra_cost_micro_usd`・`long_threshold_tokens`（どれも空を許す）を足すだけ。前の行は NULL のまま（行は書き替えない。前の行に後から足す道は無い）。**この版を当てた volume は、前の版（6.3.x）の image では開けない**（6.3.x は後の版の移行を当てた DB を断る）。0012 に戻す移行は無い。
- **戻し方**: 上げる前に取ったバックアップからリストアし、6.3.0 の image で起こす（バックアップの後に受けた行は失う。お勧めは、戻さずに直す版を出すこと。[動かす](docs/src/run.md) の「版を上げる」と「バックアップからリストアする」）。
- **SQL**: `ListUsage` の窓の問いで、ページの続きの `seq` を索引に選ばせない形（`+u.seq`）にした（意味は同じ。列を足すと、統計の無い DB で SQLite が窓の索引 `usage_to` でなく rowid の下限で表を辿る計画に替わるため。試験が止めた）。
- **読む側**: 替える要は無い（欄を足しただけ。roster・lightboard の生成した client は、知らない欄を読み飛ばす）。割増を送る・読むには、roster・lightboard の定義の留めを 6.4.0 の物に替える。callboard・pagetray・artifact-shelf・heptascope は留めたままでよい（`common.smithy` と frame は替えていない）。
- **送り手の順**: 割増を送る roster は、castlist を 6.4.0 に上げてから入れる（6.3.0 は欄を読み飛ばして写しに入れないので、6.3.0 が受けた欄付きの行を、上げた後に同じ本文で送り直すと 409 になる）。
- **試験**: `tests/usage.rs` に欄の在る無し・決まりの 400・写しと 409・表の check、`tests/migrations.rs` に 0012 の試験（0011 までの DB に前の形の行を入れて当て、欄が空・前の形の送り直しが 200・欄を付けた送り直しが 409）を足し、0011 を出した移行の表に移し、「後の版の DB」の番号を 13 にした。
- **docs**: [API](docs/src/api.md) の `PutUsage`（欄と、読む側が欄の在る行だけを足すこと）、[DB](docs/src/db.md) の `usage` の列と移行。
- **docs・字（6.3.0 の後に入れた物。公開の本は、この release で出る）**: 用語の断片を glossary v18 から引き直した（`castlist.agent-type`。t-5pkn）。
- **動かし方**: 上げる前に「DB のバックアップを取る」をし、image の版を替えて起こし直す（移行が流れる。[動かす](docs/src/run.md) の「版を上げる」。roster で動かす環境では、DevOps Engineer メンバーが `roster castlist upgrade` で上げ、移行の足された版は TPM メンバーに相談してから `--migrate` で当てる）。

## 6.3.0

使用量の frame で、役割 × CLI × effort × agent type を分けて見られるようにする版（ai の t-c45t）。列を足すだけで、前の読む側は壊れない。

- **API（足した。使用量の frame の列）**: `GetUsageFrame` の使用量の表（`usage`）に、列 `cli`（セッションを動かした CLI。`GetSession` の `cli` と同じ決まりで、登録で送られなかったセッションは鍵の付随する id の種類から引く）と `effort`（区間の effort。`PutUsage` の `effort`）を、列 `agent` の後に足した。どちらも dimension の束ねの鍵（`key`）で、分からない・送られていない行は `（無し）`。
- **API（替えた。値の解説）**: 列 `agent` の `valueNotes` に、窓の内の `<種類>:<名>` の形の agent type（roster が助手の名を添えた物。例 `general-purpose:code-review`）で、解説の file に無い値は、`:` の前の種類の解説を写して足す（file に値そのものの解説があればそれを使う。名の順に、`items` が 500 件になるまで）。
- **定義（`model/`）**: 替えていない。frame の受け渡しの名（`heptascope/1`）と JSON Schema も替わっていない。
- **DB の移行**: 無い（読むのは 6.1.0 の 0010 で在る `sessions.cli`・`usage.effort_id`）。6.2.0 の DB をそのまま開き、6.2.0 の image に戻しても開ける。
- **SQL**: セッションの CLI を鍵から引く所（`cli_sql!`）を、初めの鍵を `min(seq)` で引く形にした（意味は同じ。frame の行ごとの問いが仮の並べ替えの表を作らないため）。
- **読む側**: 替える要は無い。heptascope は新しい列をそのまま出す。roster・callboard・pagetray・artifact-shelf・lightboard は定義を留めたままでよい。
- **試験**: `tests/usage_frame.rs` に列 `cli`・`effort`（鍵から引く・登録で送った CLI が先・どちらも無い）、`tests/value_notes.rs` に種類の解説の写し、中の試験に上限 500 で止まる事を足した。
- **docs**: [API](docs/src/api.md) の `PutUsage`（1 行の区間の長さは送り手が決める・種類に `effort`・Claude Code か Codex CLI）・写しの組み方（Codex CLI の行も `agent` が無い）・`GetUsageFrame`（額の内訳の無い行を出さない・新しい列・解説の写し）、[DB](docs/src/db.md) の `usage`、[release](docs/src/release.md) の 8（版上げは、roster で動かす環境では DevOps Engineer メンバーが `roster castlist upgrade` でする）。
- **動かし方**: image の版を替えて起こし直す（移行は流れない。[動かす](docs/src/run.md) の「版を上げる」）。

## 6.2.0

メンバーの待ち（roster の `roster wait` などが替える、今何をしているか・何を待っているかの短い字）を残し、セッションの一覧から読める版（ai の t-5f7p。lightboard の盤面に、メンバーごとの待ちと止まっている時間を出すため）。操作と任意の欄を足すだけで、前の呼ぶ側は壊れない。

- **API（足した。待ち）**: `PutWait`（`PUT /api/waits/{waitId}`）。本文は `issuer`・`by`・`n`（セッションごとの通し番号）・`kind`（`work`・`pm`・`tpm`・`review`・`lead`・`other`）・`text`（任意。1〜256 字）・`hand`・`changedAt`・`sentAt`。同じ id で同じ本文なら 200、違えば 409。同じセッションの同じ `n` が別の id で在れば 409。`changedAt` は先の時刻でも断らない（送り直しは長く遅れて届く）。
- **API（足した。一覧の include=wait）**: `ListSessions` に引数 `include=wait` を足した。付けた時だけ、行に `wait`（`n` のいちばん大きい待ち。`changedAt` が受けた時刻から 5 分より後なら `skewed`）と `lastActiveAt`（鍵の `claude.session` の道具の呼びのうち `kind` が `tool` の最後の時刻。その会話の id を鍵として初めに持ったセッションだけに当てる）を足す。付けない一覧と `GetSessionLineage` の点には出さない。
- **定義（`model/` が替わる）**: `castlist.smithy` に `PutWait` と型（`WaitKind`・`WaitSeq`・`WaitFields`）、`sessions.smithy` に `include`（`SessionIncludes`）・`SessionRow` の `wait`・`lastActiveAt`・`SessionWait` を足した。`common.smithy` は説明の字（「頁」→「ページ」）だけが替わり、形は替わらない。
- **DB の移行 0011（`0011_waits.sql`）**: 表 `waits` を足すだけ（足すだけの trigger・`unique(session_id, n)`・`sessions(id)` への外のキー）。前の表と行は替えない。受けた時刻の時計に `waits` を入れた。**この版を当てた volume は、前の版（6.1.x）の image では開けない**（6.1.x は後の版の移行を当てた DB を断る）。0011 に戻す移行は無い。
- **戻し方**: 上げる前に取ったバックアップからリストアし、6.1.0 の image で起こす（バックアップの後に受けた行は失う。お勧めは、戻さずに直す版を出すこと。[動かす](docs/src/run.md) の「版を上げる」と「バックアップからリストアする」）。
- **読む側**: 替える要は無い（`include=wait` を付けなければ、答えは前と同じ）。待ちを送る・読むには、roster・lightboard の定義の留めを 6.2.0 の物に替える。callboard・pagetray・artifact-shelf は留めたままでよい（`common.smithy` は説明の字だけ）。heptascope が使う frame（名と JSON Schema）は替わっていない。
- **待ちの字の扱い**: 待ちの字は、castlist を読める者がみな読める。台帳は足すだけなので、入れた字は消せない。送り手の roster が、秘密の形を走査して伏せてから送る（[API](docs/src/api.md) の `PutWait`）。
- **試験**: `tests/waits.rs`（`PutWait` の 201・200・409・400、同じ `n` の 409、字の長さと形、時計、足すだけ、`include=wait` の在る無し・`n` の大きい待ち・`lastActiveAt` の当て方・`skewed` の 5 分の境・系譜に出ないこと・索引）を足した。`tests/migrations.rs` に 0011 の試験を足し、0010 を出した移行の表に移し、「後の版の DB」の番号を 12 にした。
- **docs**: [API](docs/src/api.md) に `PutWait`・`include=wait`・写しの形を、[DB](docs/src/db.md) に表・列・索引・移行・ER 図の `waits` を書いた。
- **docs・字（6.1.0 の後に入れた物。公開の本は、この release で出る）**: 定義の説明・本・コメント・試験の字で、「ページ」の意味の「頁」を「ページ」にした（t-wjd7）。誤りの文（`message`）の字は替わっていない。
- **動かし方**: 上げる前に「DB のバックアップを取る」をし、image の版を替えて起こし直す（移行が流れる。[動かす](docs/src/run.md) の「版を上げる」。roster で動かす環境では、TPM メンバーに相談してから `--migrate` で当てる）。

## 6.1.0

セッションを動かす CLI（Claude Code か Codex CLI）と、使用量の区間の effort を持つ版（AI-82。roster が Codex CLI のメンバーも起こすため）。欄を足すだけで、前の呼ぶ側は壊れない。

- **API（足した。セッションの CLI）**: `RegisterSession` の本文に `cli`（任意。英小文字・数字・`.`・`-` で 1〜64 字）を足した。新しく作った時だけ書く（鍵が既にあれば読まない。ラベルと同じ）。`GetSession`・`ListSessions` の行・`ListUsage` の `sessions` に `cli` を足した。列が空なら、鍵の付随する id の種類から引く（`claude.session` は `claude`、`codex.session` は `codex`、ほかは欄ごと無い）ので、6.0.x までに登録したセッションも出る。
- **API（足した。使用量の effort）**: `PutUsage` の本文と答え・`ListUsage` の行に `effort`（任意）を足した。知らない名は足して持つ。`effort` は送られた時だけ本文の写しに入れるので、前の形（effort 無し）の送り直しは 200 のまま。同じ id に effort を足す・外す・替えると 409。
- **定義（`model/` が替わる）**: `sessions.smithy`・`castlist.smithy` に上の欄を足した。作り直した `crates/castlist-sdk` の差も、この欄だけ。`common.smithy` は替えていない。
- **DB の移行 0010（`0010_session_cli_usage_effort.sql`）**: `sessions` に列 `cli`（空を許す）、`usage` に列 `effort_id`（`efforts(id)` を指す。空を許す）を足すだけ。行は書き替えない。**この版を当てた volume は、前の版（6.0.0）の image では開けない**（6.0.0 は後の版の移行を当てた DB を断る）。0010 に戻す移行は無い。
- **戻し方**: 上げる前に取ったバックアップからリストアし、6.0.0 の image で起こす（バックアップの後に受けた行は失う。お勧めは、戻さずに直す版を出すこと。[動かす](docs/src/run.md) の「版を上げる」と「バックアップからリストアする」）。
- **読む側**: 替える要は無い（欄を足しただけ）。CLI と effort を送る・出すには、roster・callboard の定義の留めを 6.1.0 の物に替える。pagetray・artifact-shelf・heptascope は留めたままでよい（`common.smithy` と frame は替えていない）。
- **試験**: `tests/migrations.rs` に 0010 の試験（0009 までの DB に前の形の行を入れて当て、前のセッションの `cli` が鍵の種類から引けること・前の形の送り直しが 200 のこと）を足し、「後の版の DB」の番号を 11 にした。`register.rs` に `cli`（作った時だけ書き、ほかは鍵から引く）、`usage.rs` に `effort`（持って返す・無い行は無い・送った時だけ照らす）の試験を足した。
- **docs**: [API](docs/src/api.md) に `cli`・`effort` を、[DB](docs/src/db.md) に列・移行・ER 図の `usage.effort_id` を書いた。
- **docs（6.0.0 の後に入れた物。公開の本は、この release で出る）**: 用語の断片を glossary v17 から引き直した（`castlist.session`）。[API](docs/src/api.md) と [はじめに](docs/src/index.md) の付随する id の例を herdr の形にした。[動かす](docs/src/run.md) の「版を上げる」で、roster で動かす環境では移行の足された版を TPM メンバーに相談してから `--migrate` で当てると書いた（前は Product Manager の承認）。[release](docs/src/release.md) の手順で、heptascope を定義を留め直す側から外した。
- **動かし方**: 上げる前に「DB のバックアップを取る」をし、image の版を替えて起こし直す（移行が流れる。[動かす](docs/src/run.md) の「版を上げる」）。

## 6.0.0

frame を読む側の hexascope が heptascope に名を替えたのに合わせ、**3 つの frame の受け渡しの名を `heptascope/1` に替えた**版。読む側が手がかり `explain` を使わなくなった後の片付けも入れた（**`GetUsageFrame` の手がかりの欄を 1 つ消した**）。どちらも読む側を壊しうるので 6.0.0。

- **API（替えた。受け渡しの名）**: `GetRequestIntervalFrame`・`GetToolUseFrame`・`GetUsageFrame` の答えの `protocol` を `hexascope/1` から `heptascope/1` にした。欄・列・値の形は同じ。
- **API（消した。frame の手がかり）**: `GetUsageFrame` の使用量の表の `hints.explain`（`{ "field": "agent", "docs": "<設定の URL>" }`）を消した。値の解説は、5.2.0 からの列 `agent` の `valueNotes` で渡す。設定 `CASTLIST_FRAME_AGENT_DOCS_URL` の名と働き（file を読んで `valueNotes` を添える）は替えていない。
- **API（足した。frame の手がかり）**: `GetToolUseFrame` の `hints.defaults` に、空間の初めの割り当て `space`（X に時刻・Y に `session`・Z に `callsPerRequest`・大きさに `toolCalls`。色は散布図と同じ）を足した。
- **定義（`model/` が替わる）**: 3 つの frame の操作の doc と例の `protocol` を `heptascope/1` にし、`GetToolUseFrame` の `hints` の doc に空間の軸を足した。作り直した `crates/castlist-sdk` の差も、この字と例だけ。`common.smithy` は替えていない。
- **DB の移行**: 無い。5.2.0 の image へ同じ volume で戻せる（戻すと、受け渡しの名も `hexascope/1` に戻る。下の「読む側」）。
- **読む側**: **先に heptascope を 0.35.0 以上にする**（0.35.0 は `hexascope/1` と `heptascope/1` の両方を読む。0.34.x までの hexascope は `heptascope/1` の frame を断り、データが出ない）。`explain` を読んでいた hexascope 0.33.x 以前は、agent type の解説が出なくなる（0.34.0 から `valueNotes` を読み、`explain` は要らない）。roster は、定義の留めを 6.0.0 の物に替える。`common.smithy` は替えていないので、callboard・pagetray・artifact-shelf は留めたままでよい。
- **用語集**: 用語の断片を glossary v15 から引き直した（`castlist.agent-type`・`castlist.total-input-tokens` の中の hexascope の名と link を heptascope にした版。ほかの文は替わらない）。
- **試験**: `crates/server/tests/frame_settings.rs` は、設定が在っても `explain` がどの表にも無いことを見る。`tool_events.rs` に `space` の確かめを足した。frame の形を見る JSON Schema の写しを、heptascope の tag `v0.35.0` の `heptascope-1.schema.json` に替えた（file の名も替えた）。
- **docs**: [API](docs/src/api.md) の設定の表から `hints.explain` を外し、`GetToolUseFrame` の `hints.defaults.space` を書いた。[動かす](docs/src/run.md) の「値の解説の file」から `hints.explain` の 1 文を外した。読む側の名と受け渡しの名を heptascope にした（API・動かす・作る・release）。
- **動かし方**: heptascope を 0.35.0 以上にしてから、image の版を替えて起こし直す（移行は無い。[動かす](docs/src/run.md) の「版を上げる」）。設定の名と形は 5.2.0 と同じ。

## 5.2.0

読む側（hexascope）が castlist の列の名や値の意味を知らなくても、frame だけで画面に出せるようにした版（t-86rf）。**今までの操作・欄・引数は替えていない**（足しただけ）。

- **API（足した。定義 `model/` が替わる）**: frame の列の型に、任意の欄 `valueNotes`（値ごとの解説。日英の 1 行の文と、詳しい頁の URL）を足した。付くのは、`GetUsageFrame` の使用量の表の列 `agent` だけで、下の設定の file を読めている時だけ。
- **API（足した。frame の字と手がかり）**: `GetUsageFrame` の 3 つの表の列に、みな日本語と英語の名（`label`）を付けた。`GetRequestIntervalFrame` の `hints.defaults` に、空間の初めの割り当て `space` を足した。
- **設定（働きを足した。名と形は同じ）**: `CASTLIST_FRAME_AGENT_DOCS_URL` の file を、castlist が読むようにした（起きた時と、その後 10 分ごと。読めなければ 1 分後）。**5.1.x でこの設定を渡していた環境では、版を上げるだけで、castlist がその URL へ https で読みに行く**（外へ出さない環境では、設定を外す。外すと `hints.explain` も付かない。外さなくても、読めないことが記録に残るだけで、起動と答えは変わらない）。今までの `hints.explain` も残す。file は `items` を持つ形だけを使い、前の形（`agents` だけ）の file では `valueNotes` は付かない。形・間隔・上限は [動かす](docs/src/run.md) の「値の解説の file」。
- **DB の移行**: 無い。5.1.1・5.1.0 の image へ同じ volume で戻せる。
- **読む側**: 替えなくてよい。`valueNotes` を使うのは hexascope（0.34.0 から）。roster は、定義の留めを 5.2.0 の物に替える。`common.smithy` は替えていないので、callboard・pagetray・artifact-shelf は留めたままでよい。
- **image に入る部品**: https で読むための部品（rustls・ring・webpki-roots など）が増えた。許しの文は、今までどおり image の `/licenses` に入る。根証明書は image の中の一覧（webpki-roots）を使い、host の物は見ない。
- **試験**: `crates/server/tests/value_notes.rs` を足し、`usage_frame.rs`・`request_intervals.rs` に列の名と割り当ての確かめを足した。
- **docs**: [API](docs/src/api.md) に `valueNotes`・列の名・`hints.defaults.space` を、[動かす](docs/src/run.md) に「値の解説の file」を書いた。
- **動かし方**: image の版を替えて起こし直す（移行は無い。[動かす](docs/src/run.md) の「版を上げる」）。

## 5.1.1

文書・コードの注・定義の doc の字を直した版（t-3xtr・t-9z75・HEXASCOPE-9）。**API の形・操作・欄・引数は替えていない**。答えの中で替わるのは、frame の列の説明の字だけ。

- **字（t-3xtr）**: コンピューターを指す「機械」を、どの環境でも通じる言い方にした（castlist の動く所は「castlist を動かす環境」、起こし直す・落ちる・時計は「host」、loopback は「同じ host の中」「host の外」、CI は「runner」「OS・CPU」「platform」）。本（はじめに・API・DB・動かす・開発のしかた）・CI の注・コードと試験の注・`ci/check-wording.sh` を直した。[動かす](docs/src/run.md) の roster の準備へのリンクを、roster の新しい見出し「新しい環境の準備（roster setup）」に替えた。
- **定義（doc の字だけ。`model/` が替わる）**: `common.smithy` の `Forbidden` の doc を「`Host` が 127.0.0.1・localhost でない要求と、…」に替えた。形と wire は 5.1.0 と同じ。作り直した `crates/castlist-sdk` の差も doc の注だけ。
- **公開する字の見張り（t-3xtr）**: `ci/check-wording.sh` が、公開する字（CHANGELOG.md を除く）とコードの注・`*.ftl` に「を動かす機械」「この機械」「同じ機械」「機械の中・外・負荷」が戻るのを止める（見本は `ci/testdata/bad-machine.md`・`ok-machine.md`）。
- **frame の列の説明（HEXASCOPE-9）**: `GetUsageFrame` の frame の列の説明と、コードの注・試験の注・[API](docs/src/api.md)・[動かす](docs/src/run.md) の語を、用語集の表示名 input-tokens・cache-read・cache-write にそろえた（欄の名と値は替えていない）。
- **DB のバックアップ（t-9z75）**: [動かす](docs/src/run.md) の「DB のバックアップを取る」で、写しを `~/castlist-backups/`（mode 700）に、`umask 077` で置くようにした。リストアの 1 行もその folder を読む。`crates/server/src/hand.rs` の注も同じ置き場にした。
- **DB の移行**: 無い。5.1.0 の image へ同じ volume で戻せる。
- **読む側**: 替えなくてよい（API の形は同じ）。`common.smithy` の digest が替わるので、callboard・pagetray・artifact-shelf・hexascope・roster が定義を留め直す時は、5.1.1 の物と digest にする（doc の字を揃えるため。留めたままでも動く）。
- **動かし方**: image の版を替えて起こし直す（移行は無い。[動かす](docs/src/run.md) の「版を上げる」）。

## 5.1.0

使用量・出来事・仕事の表を、hexascope の受け渡しの形（`hexascope/1` の frame）で読む操作を足した版（HEXASCOPE-9）。hexascope が、castlist を組み込みの翻訳でなく、外のデータソースとして読めるようにするため。**今までの操作・欄・引数は替えていない**（足しただけ）。

- **API（足した。定義 `model/` が替わる）**: `GetUsageFrame`（`GET /api/frames/usage?from=…&to=…[&table=usage|events|work][&next=…]`）。トークンの使用量・出来事・仕事の出来事の行を、列ごとの値の並びで返す。窓は 366 日まで。1 頁は 3.5 MiB までで、続きがあれば `next`（次の頁の印）を付ける。`hints.tables` に、読める表の一覧を載せる。frame の列の型に、任意の欄 `decimals`・`term`・`links` を足した（今までの frame の答えは替わらない）。
- **設定（足した。3 つとも無くてよい）**: `CASTLIST_FRAME_GLOSSARY_URL`（用語集の道具の URL。列に `term` を付ける）・`CASTLIST_FRAME_LINKS`（列の値からの link）・`CASTLIST_FRAME_AGENT_DOCS_URL`（列 `agent` の値の解説の JSON の URL）。設定が無ければ、その手がかりを付けない。形の違う値では起きない（訳を出して終わる）。値の形は [動かす](docs/src/run.md) の「frame に足す設定」。
- **DB の移行**: 無い。5.0.0 の image へ同じ volume で戻せる。
- **読む側**: 替えなくてよい。新しい操作を使うのは hexascope（0.31.0 から）。roster は、定義の留めを 5.1.0 の物に替え、castlist を起こす 1 行で設定を渡す。callboard・pagetray・artifact-shelf は留めたままでよい（使う操作と `common.smithy` は替えていない）。
- **試験**: `crates/server/tests/usage_frame.rs`・`frame_settings.rs`。
- **docs**: [API](docs/src/api.md) に「使用量・出来事・仕事の frame」、[動かす](docs/src/run.md) に設定 3 つを書いた。用語集の表示名を cache-read・cache-write・input-tokens・output-tokens にそろえた（t-etw9。API の欄の名は替えていない）。
- **動かし方**: image の版を替えて起こし直す（移行は無い。[動かす](docs/src/run.md) の「版を上げる」）。設定を渡す時は、起こす 1 行に `-e` で足す。

## 5.0.0

4.1.0 で非推奨にした前の名（「アクター」）の操作・欄・引数を消し、DB の表と列の名もセッションの名にする版（t-2gjz。4.1.0 で新しい名を並べ、呼ぶ側が新しい名へ移った後）。**API を壊す版**。行の中身・数・形は替えていない。

- **API（壊す。消した）**: 前の名の操作 7 本 `RegisterActor`（`POST /api/actors`）・`GetActor`（`GET /api/actors/{actorId}`）・`ListActors`（`GET /api/actors`）・`GetLineage`・`ListActorSettings`・`GetActorSettingAt`（`/api/actors/{actorId}/…`）・`ResolveActors`（`POST /api/resolve`）を消した。**前の道は 404**（残さない）。答えの欄 `actorId`・`actorName`・`actors`・`actor` と、引数 `ListEvents` の `actor`・`ListUsage`・`ListWork` の `actorId` も消した。4.1.0 で足したセッションの名の操作・欄・引数（`/api/sessions…`・`sessionId`・`session` など）だけが残る。前の名の引数は 400 `ValidationException` で断る（誤りの文の鍵 `query-name-removed`。訳に新しい名を書く。読み飛ばすと、前の名で絞ったつもりの呼び手が絞らない全件を誤りなく受け取るため）。2 つを両方付けた時の 400（`query-names-differ`）は、要らなくなったので外した。
- **API（壊す。名を替えた）**: 定義の型 `ActorState` を `SessionState` に替えた。`common.smithy` から前の名の型 `ActorId`・`ActorKind`・`ActorSummary`・`ActorRef` を消した。セッションの一覧の 1 行の `url` を `/graph/network?actor={id}` から `/graph/network?session={id}` に替えた（欄の名と形は替えていない）。
- **頁の印**: `nextToken` の中の頭の字（`actors`）は替えていない。4.1.x で受けた印も、そのまま使える。
- **DB の移行 0009（`0009_sessions.sql`）**: 表 `actors` を `sessions` に、列 `actor_id` を `session_id` に、`from_actor`・`to_actor` を `from_session`・`to_session` に、view `actor_state`・`actor_current_settings`・`actor_current_bindings` を `session_state`・`session_current_settings`・`session_current_bindings` にする。`tool_events` の会話の id（Claude Code の session id）の列 `session_id` は、`claude_session_id` にする。名に前の名の付く索引と足すだけの trigger と view は、新しい名で付け直す。行・数・本文の写しは替わらない。**この版を当てた volume は、前の版（4.1.1）の image では開けない**（4.1.1 は後の版の移行を当てた DB を断る）。0009 に戻す移行は無い。
- **戻し方**: 上げる前に取ったバックアップからリストアし、前の版の image で起こす（バックアップの後に受けた行は失う。お勧めは、戻さずに直す版を出すこと。[動かす](docs/src/run.md) の「版を上げる」と「バックアップからリストアする」）。
- **読む側**: 替える要がある。前の名を使う呼ぶ側は、5.0.0 で 404 を受けるか、欄が欠ける。roster・callboard・pagetray・artifact-shelf・hexascope は、4.1.x の新しい名（`/api/sessions`・`sessionId`）に移った版にし、定義の留め（`common.smithy` の digest も）を 5.0.0 の物に替える。
- **上げる順**: 呼ぶ側（roster・hexascope・callboard など、castlist を呼ぶ側）がみな 4.1.x の新しい名に移ってから、castlist を 5.0.0 にする。上げる前に「DB のバックアップを取る」をし、その写しで 5.0.0 を先に試す（移行が流れる）。
- **試験**: 4.0.0 の client の試験（4.0.0 の定義の写し `crates/server/tests/v4.0.0-model.json` で作った要求）は、前の名の道が無いので成り立たず、消した。代わりに、4.1.x の client の試験（`crates/server/tests/v4_clients.rs`）を置く。`actor.rs`・`search_actors.rs` を `session.rs`・`search_sessions.rs` にした。公開する字の見張り（`ci/check-wording.sh`）が、定義（`*.smithy`）の英語の名 actor も見る（3.3.0 より前の盤の path `` `/actors/{id}` `` は通す）。
- **docs**: README.md・はじめに・API・DB・動かす・開発のしかたから、前の名の操作・欄・引数の記述を消し、DB の表と列の名を新しい名にした。[動かす](docs/src/run.md) の「DB のバックアップを取る」の数える表を、どの版でも同じ名の `events` にした。
- **動かし方**: image の版を替えて起こし直す（移行が流れる。[動かす](docs/src/run.md) の「版を上げる」）。

## 4.1.1

リクエストの間隔と cache の frame（`GetRequestIntervalFrame`）の手がかりに、使用量・仕事の表とセッションで結ぶ `joined` を足した版（t-8m4z）。4.0.0 で frame を足した時から、列 `sessionId`（`entity` は `session`）を持つのに結びが無く、hexascope で使用量と結べなかった。**API の形・定義（`model/`）は替えていない**（`hints` は `Document`）。答えに語を足したが patch にしたのは、4.0.0 で frame を足した時の宣言の抜けを埋める直しで、定義と wire の形が同じだから（t-2gjz の 5.0.0 の前に出す順も確かめた）。

- **API（足した。frame の手がかり）**: `GetRequestIntervalFrame` の `hints.joined` に、結び `request-intervals-usage-work`（label は「セッションごとの使用量と仕事とリクエストの間隔」、英語は `Usage, work and cache gaps by session`）を足した。castlist の `usage`・`work` の表とこの frame（`request-intervals`）を `session` で結び、使用量の表に在るセッションをみな残す（`require` は `{"left": 0}`）。`GetToolUseFrame` の `tool-use-usage-work` と同じ形。読むのは hexascope だけで、0.30.0 がそのまま読む（替えなくてよい）。
- **DB の移行**: 無い。4.1.0 の image へ同じ volume で戻せる。
- **試験**: `crates/server/tests/request_intervals.rs` で、frame の `hints.joined` を見る。
- **読む側**: 替えなくてよい。roster・callboard・pagetray・hexascope の定義の留めも替えない（定義は 4.1.0 と同じ）。
- **docs**: [API](docs/src/api.md) の「リクエストの間隔と cache」に `hints.joined` を書いた。
- **動かし方**: image の版を替えて起こし直す（移行は無い。[動かす](docs/src/run.md) の「版を上げる」）。

## 4.1.0

castlist が台帳に持つ物の呼び方を、「アクター」（`actor`）から「セッション」（`session`）に替える版の 1 つ目（t-2gjz。用語集 v12 の `castlist.session`）。新しい名の操作と欄を足し、前の名の操作・欄・引数は非推奨にして 5.0.0 まで残す（2.5.0 → 3.0.0 と同じ置き方）。**API は壊さない**（足しただけ）。行の中身・数・形は替えていない。

- **API（足した）**: セッションの名の操作 7 本 `RegisterSession`（`POST /api/sessions`）・`GetSession`（`GET /api/sessions/{sessionId}`）・`ListSessions`（`GET /api/sessions`）・`GetSessionLineage`・`ListSessionSettings`・`GetSessionSettingAt`（`/api/sessions/{sessionId}/…`）・`ResolveSessions`（`POST /api/sessions/resolve`）を足した。中身は前の名の操作と同じで、答えの欄の名だけが新しい（`session`・`sessions`・`sessionId`）。前の名の操作の `nextToken` を新しい名の操作に渡してよい。定義は新しい file `model/model/sessions.smithy` に置いた。`common.smithy` に `SessionId`・`SessionKind`・`SessionSummary`・`SessionRef` を足した（前の型は残す。説明の字も替えた）。
- **API（足した。並べた）**: ほかの操作の答えに、新しい名の欄を前の名の欄と同じ値で並べた: 出来事・model と effort・トークンの使用量・仕事の出来事・リクエストの間隔と cache の行と `GetTimeline` の出来事の `sessionId`、`ListEvents`・`ListSettings` の行の `sessionName`、`ListUsage`・`ListWork` の `sessions`。引数は、`ListEvents` の `session`、`ListUsage`・`ListWork` の `sessionId` を足した（前の名と両方を付けて値が違えば 400 `ValidationException`。誤りの文の鍵 `query-names-differ` を日本語と英語で足した）。
- **API（非推奨）**: 前の名の操作 7 本（`RegisterActor`・`GetActor`・`ListActors`・`GetLineage`・`ListActorSettings`・`GetActorSettingAt`・`ResolveActors`）と、前の名の欄（`actorId`・`actorName`・`actors`）・引数（`actor`・`actorId`）を、定義で `@deprecated(since: "4.1.0")` にした。5.0.0 で消す。対応は [API](docs/src/api.md) の「前の名の操作と欄（4.1.0 から非推奨・5.0.0 で消す）」。
- **API（替えた。frame の列）**: `GetRequestIntervalFrame`・`GetToolUseFrame` の列 `actor`・`actorId` を `session`・`sessionId`（`entity` は `session`）に、label を「セッション」（英語は `Session`）に替えた（frame の列は並べない。hexascope の受け渡しの形では、列の名が表の項目になるため）。`GetToolUseFrame` の `hints.joined` の結びの鍵も `session` で、その label を「セッションごとの使用量と仕事と道具の呼び」（英語は `Usage, work and tool use by session`）に替えた。これを読むのは hexascope だけで、0.30.0 が新しい列の名で読む（t-2gjz の hexascope の PR）。
- **誤りの文**: 日本語の字の「アクター」を「セッション」に、英語の字の `Actor`・`actor` を `Session`・`session` に替えた（`session-not-found`・`token-other-sessions`・`ref-not-found`・`link-same-session` など）。鍵も `actor-not-found` を `session-not-found` に、`actors-need-filter`・`actors-at-needs-binding`・`actors-token-other-order`・`token-other-actors`・`link-same-actor` を `sessions-…`・`token-other-sessions`・`link-same-session` に替えた（鍵は API に出ない。答えの `message` の字だけが替わる）。
- **DB の移行**: 無い。表と列の名（`actors`・`actor_id` など）は前の名のまま（5.0.0 の移行で替える）。4.0.0 の image へ同じ volume で戻せる。
- **試験**: 4.0.0 の定義の写し（`crates/server/tests/v4.0.0-model.json`）で作った要求 22 本を 4.1.0 の server に送り、4.0.0 の形の答えとして読めることを見る試験（`crates/server/tests/v4_clients.rs`）と、新しい名の操作の試験（`crates/server/tests/sessions.rs`）を足した。
- **読む側**: 替えなくても動く（前の名の操作・欄・引数は 5.0.0 まで残す。frame の列を読む hexascope だけは 0.30.0 に上げる）。新しい名の操作を使う呼ぶ側（callboard・roster・pagetray・artifact-shelf・hexascope）は、定義の留めに `sessions.smithy` を足し（castlist の定義の file が 3 つになる）、`common.smithy` の digest も替える（型を足したので、pagetray と artifact-shelf の定義が使う `ai.common` も 4.1.0 の物に揃える）。
- **上げる順**: castlist 4.1.0 を先に、hexascope 0.30.0 をその直後に（その間、hexascope の 2 つの frame の表が、セッションの列を引けない）。ほかの呼ぶ側は、4.1.0 の後なら、いつ新しい名に移ってもよい。5.0.0 は、呼ぶ側がみな移った後に出す。
- **docs**: README.md・はじめに・API・DB・動かす・開発のしかた・出し方と定義・server・locale の注の「アクター」を「セッション」に、roster の「担当」を「メンバー」に替えた。用語集を glossary v12 で引き直した（`castlist.actor` の断片を `castlist.session` に替えた）。公開する字の見張り（`ci/check-wording.sh`）が、鉤括弧の外の「アクター」「担当」も見る（crates の `*.rs`・`*.ftl` も。移行の SQL は見ない）。[DB](docs/src/db.md) に、表と列の名が前の名のままであることを書いた。
- **動かし方**: image の版を替えて起こし直す（移行は無い。[動かす](docs/src/run.md) の「版を上げる」）。

## 4.0.0

prompt の cache の「取り置きの間」の操作・道・欄・データソースの名を、「リクエストの間隔と cache」の名に替える版（t-wbzy。Product Manager の決め: 名も替える。英語の画面の字は「Cache gaps」のまま）。**API を壊す版**。行の中身・数・形は替えていない。

- **API（壊す。名を替えた）**: 操作 `PutCacheGap` を `PutRequestInterval` に、道 `PUT /api/cache-gaps/{gapId}` を `PUT /api/request-intervals/{intervalId}` に、入力と答えの欄 `gapMs` を `intervalMs` にした。操作 `GetCacheGapFrame` を `GetRequestIntervalFrame` に、道 `GET /api/frames/cache-gaps` を `GET /api/frames/request-intervals` に、frame の `source.name` を `castlist-cache` から `request-intervals` に、間隔の列の名 `gapMinutes` を `intervalMinutes` にした（列の値・単位・軸は替えていない）。**前の道は 404**（残さない）。定義の型の名も替えた（`common.smithy` は変えていない）。
- **誤りの文**: 鍵を `conflict-cache-gap`・`cache-gap-at-in-future`・`cache-gap-span-too-long` から `conflict-request-interval`・`request-interval-at-in-future`・`request-interval-span-too-long` に替え、日本語の字を「リクエストの間隔と cache」に直した。英語の字は替えていない。
- **本文の写し**: 前の名の鍵 `gapMs` で組むまま（値は `intervalMs` の値。3.0.0 の使用量と同じ置き方）。3.3.x までに受けた行を新しい名で送り直しても、同じ写しで 200。
- **DB の移行 0008（`0008_request_intervals.sql`）**: 表 `cache_gaps` を `request_intervals` に、列 `gap_ms` を `interval_ms` にし、索引と足すだけの trigger を新しい名で付け直す。行・数・本文の写しは替わらない。**この版を当てた volume は、前の版（3.3.0）の image では開けない**（3.3.0 は後の版の移行を当てた DB を断る）。戻す時は、上げる前に取ったバックアップからリストアする（バックアップの後に受けた行は失う。お勧めは、戻さずに直す版を出すこと。[動かす](docs/src/run.md) の「版を上げる」）。
- **読む側**: 替える要がある。roster（新しい道で送る client。送れなかった行は控えに積み、新しい道で送り直す）と hexascope 0.29.0（設定のデータソースの名を `request-intervals` にし、別名の設定 `HEXASCOPE_SOURCE_ALIASES=castlist-cache=request-intervals` で前の名の URL も開く）。前の版の読み手は 404 を受ける（データは失わない。roster は控えに積む）。
- **上げる順**: roster は castlist の前でも後でもよい（どちらの順でも、404 を受けた行は控えに積み、上がった後に送る）。castlist を上げる 1 行は、新しい roster の `roster setup --check` が出す。castlist を 4.0.0 にした直後に hexascope を 0.29.0 と新しい設定にする（その間、hexascope の「リクエストの間隔と cache」だけが読めない）。
- **docs**: README.md・はじめに・API・DB・動かす・開発のしかたの名を替えた。[動かす](docs/src/run.md) に、hexascope が `request-intervals` を読む行を足した（前は無かった）。公開する字の見張り（`ci/check-wording.sh`）が、前の呼び方「取り置き」も見る（用語集の断片は、正本を直して引き直す後の PR で替える）。
- **動かし方**: image の版を替えて起こし直す（移行が流れる。[動かす](docs/src/run.md) の「版を上げる」）。

## 3.3.0

アクターの行の `url` を、callboard の相関図の盤（`/graph/network?actor={id}`）にした版（t-v4ps）。callboard 5.0.0 でプロフィールの頁（`/actors/{id}`）を消し、盤へ 308 で送るようにした（t-q7bu）ので、転送を通らない行き先を返す。欄の名と形（`String`・必ず在る）は変えず、値だけを替えた。

- **API（値だけ）**: `ListActors`・`GetLineage` などの行の `url` が `/actors/{id}` から `/graph/network?actor={id}` になった。前の値も callboard 5.0.0 から同じ盤へ送られるので、前の値を覚えた物も開く。この欄を読む呼ぶ側（callboard・roster・pagetray・hexascope）は無い。定義（`castlist.smithy`）は、欄の説明と例の値が替わった（`common.smithy` は変えていない）。
- **DB の移行**: 無い。3.2.0 の image へ同じ volume で戻せる。
- **読む側**: 替えなくてよい（値だけ。前の値も callboard 5.0.0 から同じ盤に着く）。
- **動かし方**: image の版を替えて起こし直す（移行は無い。[動かす](docs/src/run.md) の「版を上げる」）。
- **docs**: README.md・はじめに・API の「画面は castlist に無い」の文が、5.0.0 で消えたアクターの一覧・プロフィールと、4.0.0 で消えたタイムラインを callboard の画面に挙げていたので、相関図（アクターの表と盤）に直した。release の手順 7 が roster に無い `CASTLIST_VERSION` を挙げていたので、roster の今の手順（`.castlist-version` と試験・定義の留め）に直した。

## 3.2.0

prompt の cache（取り置き）の間と、当たったか外れたかを残し（AI-75）、Claude Code が OTLP で送る道具の呼びとリクエストを残し（AI-60）、どちらも hexascope の受け渡しの形（`hexascope/1`）の frame で返す版。足しただけで、前からある操作と欄は変えていない（`common.smithy` は変えていない）。

- **API（足しただけ）**: 操作 `PutCacheGap`（`PUT /api/cache-gaps/{gapId}`）を足した。1 行は、アクター 1 人の、要求 1 つの前の取り置きの間（`gapMs`）・文脈の大きさ・取り置きの読み書きの token・結果（`hit`・`miss`）・圧縮の直後か・取り置きを書いた額で、本会話でなければ subagent の種類（`agent`）も。要求の時刻（`at`）が受けた時刻から 5 分より後なら 400。同じ id で同じ本文は 200、違う本文は 409（`PutWork` と同じ）。
- **API（足しただけ）**: 操作 `GetCacheGapFrame`（`GET /api/frames/cache-gaps`）を足した。`from`・`to`（必ず要る。`from <= at < to`。31 日まで）の行を、hexascope の `hexascope/1` の frame（`source.name` は `castlist-cache`）で返す。列は時刻・アクターの名・アクターの id（`actorId`。`entity: "actor"`・`hidden: true` で、hexascope の組み込みの castlist の表と同じ名と印）・窓に出たアクターのラベルの鍵ごとの列・model・agent（本会話は `main`）・結果（圧縮の直後は `after-compaction`）・間（分。log の軸で、下の端 `floor` は 0.01 分）・文脈の大きさ・書きの token・外れの額・要求の数・外れの数・外れの割合。頁に分けない。答えが 3.5 MiB を越えるなら古い方の行を切り、`truncated: true`・`truncatedBy: "size"` を立てる。
- **API（足しただけ。手の道）**: `POST /v1/logs` を足した（Smithy の定義の外。守りの層の中）。Claude Code が OTLP/HTTP の JSON（`ExportLogsServiceRequest`）で送る計測の出来事のうち、`tool_result`（道具の呼び）と `api_request`（リクエスト）だけを、決めた属性だけ決まった形に直して残す（道具の名・model の名・リクエストの出どころ・effort・speed・出来たか・大きさ・長さ。`mcp__…` の道具は `mcp` に畳む）。会話の中身・命令・path・アカウント・id は残さない。ほかの出来事は捨てる。JSON でない型（protobuf など）と圧縮した本文は 415、読めない JSON は 400。形の読めない記録（会話の id が英数字と `-` の 128 字までに合わない物も）と、受けた時刻から 5 分より後の記録は足さず、200 の `partialSuccess.rejectedLogRecords` に数える（ほかの記録は足す）。無くてもよい数（長さ・大きさ）は、読めなければ空にして記録は残す。同じ出来事（会話の id・時刻・通し番号・種類）は 2 度来ても 1 行。
- **API（足しただけ）**: 操作 `GetToolUseFrame`（`GET /api/frames/tool-use`）を足した。`from`・`to`（必ず要る。`from <= at < to`。31 日まで）の出来事を「アクター × 1 時間」に束ね、`hexascope/1` の frame（`source.name` は `tool-use`）で返す。アクターは、会話の id を結び付き `claude.session` で初めに持ったアクター。当たるアクターの無い出来事は行にせず、数を `notes.unboundRows` に出す。列は時刻（`bucket` は `PT1H`）・アクターの id（`key`・`entity: "actor"`・`hidden`）・アクターの名・窓に出たアクターのラベルの鍵ごとの列・リクエスト・ほかのリクエスト・道具の呼び・コードからの呼び・model の呼び・REPL の実行・出来なかった呼び・結果の大きさ・リクエストあたりの呼びとコードからの割合（`agg` の比。値は null）。`hints` に主の量・散布図の初めの割り当て・使用量と仕事の表との結び（`joined`）。3.5 MiB を越えれば古い方の行を切る（`GetCacheGapFrame` と同じ）。
- **API（足しただけ）**: frame の列の記述（`FrameField`）に、欄 `bucket`（time の列の束ねる枠）・`key`（束ねる鍵の dimension）を足した（無くてもよい欄。前の答えの形は変わらない）。
- **誤りの文**: 先すぎる要求の時刻（`cache-gap-at-in-future`）・窓の長さ（`cache-gap-span-too-long`）・同じ id で違う本文（`conflict-cache-gap`）と、`POST /v1/logs` の型（`logs-unsupported-type`）・圧縮（`logs-unsupported-encoding`）・読めない JSON（`logs-unreadable-json`）・足さなかった記録（`logs-rejected`）と、道具の呼びの窓の長さ（`tool-use-span-too-long`）の文を、日本語と英語で足した。前からある文の字は替えていない。
- **DB の移行 0006（`0006_cache_gaps.sql`）と 0007（`0007_tool_events.sql`）を足した**: 0006 は表 `cache_gaps` と索引 `cache_gaps(at)`・`cache_gaps(actor_id, seq)`、0007 は表 `tool_events`（外のキーは無い。`unique(session_id, at, event_seq, kind)`）と索引 `tool_events(at)`。どちらも足すだけの trigger を持つ。今の表には触らない。**この版を当てた volume は、前の版（3.1.0）の image では開けない**（3.1.0 は後の版の移行を当てた DB を断る。戻すなら、上げる前のバックアップから: [動かす](docs/src/run.md) の「版を上げる」）。
- **試験**: 2 つの frame が hexascope の受け渡しの JSON Schema に合うことを、写し（`crates/server/tests/hexascope-1.schema.json`。hexascope の `v0.26.0` から）で見る（開発の依存に `jsonschema` を足した。image の中身には入らない）。
- **読む側**: 替えなくてよい（新しい操作だけ）。roster が取り置きの間を送る・Claude Code を起こす時に OTEL の環境変数を付けて `POST /v1/logs` へ送らせる・hexascope が frame を読む（道具の呼びは外のデータソース `tool-use`）のは、それぞれの側の変更。
- **動かし方**: image の版を替えて起こし直す（移行が流れる。[動かす](docs/src/run.md) の「版を上げる」）。

## 3.1.0

アクターの仕事の出来事（レビューを返した・仕事を終えた・merge した・台帳の件を起こした）を残す版（t-ytmq）。足しただけで、前からある操作と欄は変えていない（定義は v3.0.0 から壊す形に変わっていない: `ci/gen.sh --diff`。`common.smithy` は変えていない）。

- **API（足しただけ）**: 操作 `PutWork`（`PUT /api/work/{workId}`）を足した。1 行は、アクター 1 人の、課題（`key`）の上の出来事 1 つで、種類（`kind`）は `review`・`done`・`merged`・`incident`。種類ごとに付ける欄が決まっている（`verdict` は `review` に要る・`round`・`light` は `review` だけ・`target` は `review`・`merged` だけ・`targetKind` は `target` と一緒にだけ・`incidentType` は `incident` に要る・`tags` は `incident` だけ。外れれば 400）。起きた時刻（`occurredAt`）が受けた時刻から 5 分より後なら 400。同じ id で同じ本文は 200、違う本文は 409（`PutUsage` と同じ）。
- **API（足しただけ）**: 操作 `ListWork`（`GET /api/work`）を足した。`from`・`to`（必ず要る。`from <= occurredAt < to`。31 日まで）・`label`・`actorId`・`kind` で絞り、行と、その頁に出てきたアクター（id・名・ラベル）を返す。集計はしない（まとめるのは呼ぶ側）。
- **誤りの文**: 種類ごとの欄の決まり（`work-field-required`・`work-field-not-allowed`・`work-target-kind-without-target`）・先すぎる起きた時刻（`work-occurred-in-future`）・窓の長さ（`work-span-too-long`）・同じ id で違う本文（`conflict-work`）・ほかの検索の頁の印（`token-other-work`）の文を、日本語と英語で足した。前からある文の字は替えていない。
- **DB の移行 0005（`0005_work.sql`）を足した**: 表 `work` と索引 `work(occurred_at)`・`work(actor_id, seq)`、足すだけの trigger。今の表には触らない。種類ごとの欄の決まりは、表の `CHECK` も見る。**この版を当てた volume は、前の版（3.0.0）の image では開けない**（3.0.0 は後の版の移行を当てた DB を断る。戻すなら、上げる前のバックアップから: [動かす](docs/src/run.md) の「版を上げる」）。
- **読む側**: 替えなくてよい（新しい操作だけ）。roster・callboard・hexascope が仕事の出来事を送る・読むのは、それぞれの側の変更。
- **動かし方**: image の版を替えて起こし直す（移行が流れる。[動かす](docs/src/run.md) の「版を上げる」）。

## 3.0.0

トークンの使用量の欄の前の名を外し、DB の列の名と段の JSON の鍵も新しい名にする版（t-m4kv。2.5.0 で新しい名を並べ、読む側（roster・hexascope・callboard）が新しい名へ移った後）。**API を壊す版**。

- **API（壊す）**: PutUsage の入力と使用量の行（ListUsage・PutUsage の答え）から、前の名 `turns`・`maxContext`・段の `turns` を外した。`apiRequestCount`・`peakTotalInputTokens`・段の `apiRequestCount` が要る欄になった。前の名だけの本文は、要る欄が無いので 400（前の名を一緒に送っても、知らない欄として読み飛ばす）。2.5.0 の、新しい名が前の名と違う値の 400（`usage-name-mismatch`）と、新しい名の無い本文の記録の 1 行は、要らなくなったので外した。定義の型 `TurnCount` を外した。
- **本文の写し**: 前の名の鍵で組むまま（値は新しい名の欄の値）。2.5.0 までに受けた行を新しい名で送り直しても 200。
- **DB の移行 0004（`0004_usage_names.sql`）**: `usage` の列 `turns`・`max_context` を `api_request_count`・`peak_total_input_tokens` にし、`buckets` の JSON の鍵 `turns` を `apiRequestCount` にする（前の行を書き替えるため、足すだけの trigger `usage_no_update` を 1 度外して付け直す。Product Manager の決定: t-m4kv confirm-1 の項目 2 の c）。行の数・数の和・最大・段ごとの数と額・本文の写しは替わらない（試験と、12-05 のバックアップの写しで確かめた）。**2.5.0 の image へは、同じ volume で戻せない**（2.5.0 は後の版の移行を当てた DB を断る）。戻す時は、上げる前に取ったバックアップからリストアする（[動かす](docs/src/run.md) の「版を上げる」）。
- **読む側**: roster（前の名で控えた行も新しい名に読み替える）・hexascope（0.20.0 から）・callboard（4.1.0 から）は、2.5.0 の間に新しい名を読む版にしてある。古い版の読み手は、前の名の欄を 0 で読む（smithy の client は、欠けた要る欄を 0 で埋める）ので、上げる前に読み手の版を見る。
- **docs**: [動かす](docs/src/run.md) の「版を上げる」に、移行の足された版をバックアップの写しで先に試す段と、作り直した container の名が DNS に載るまで待つ段を足した（台帳 #1061）。
- **動かし方**: image の版を替えて起こし直す（移行が流れる。[動かす](docs/src/run.md) の「版を上げる」）。

## 2.5.0

トークンの使用量の欄に、決めた呼び名の新しい名を、前の名と並べる版（t-m4kv。呼び名は t-mhus で「API リクエスト」「total input tokens」に決めた。前の名は 3.0.0 で外す）。

- **API（足しただけ）**: PutUsage の入力の終わりと段（`UsageBucket`）の終わりに、任意の欄 `apiRequestCount`（`turns` と同じ値）・`peakTotalInputTokens`（`maxContext` と同じ値）・段の `apiRequestCount`（段の `turns` と同じ値）を足した。送るなら前の名と同じ値で、違えば 400（`usage-name-mismatch`）。前の名は今までどおり要る欄。答え（PutUsage の答え・ListUsage の行）にも同じ欄を任意の欄として足し、server はいつも付ける（前の版の答えを読む client を壊さないため。2.4.0 の `totalInputTokens` と同じ置き方）。
- **本文の写し**: 新しい名は写しに入れない（前の名の鍵で組む）。どちらの名で送っても同じ写しで、前に受けた行の送り直しは 200 のまま。
- **記録**: 新しい名が 1 つでも無い本文を受けたら、server の記録に 1 行出す（3.0.0 の前に、送り手がみな新しい名へ移ったかを見るため）。
- **字**: 定義・api.md・db.md の「回」（model への 1 往復）を「API リクエスト」に、「文脈の長さ」を「total input tokens」に替えた（台帳 #985）。agent の欄の説明を「subagent の agent type」に、本体の回を main の API リクエストに替えた（t-6j58。#96）。
- **読む側**: 替えなくてよい（restJson1 の読み手は知らない欄を読み飛ばす）。roster は 8802 を 2.5.0 に上げた後に、新しい名も送る版にする（roster の client は定義に無い欄を送らない）。hexascope と callboard は、その後に新しい名を読む版にする。
- DB の移行の SQL は足していない（2.4.0 の volume でそのまま起き、2.4.0 の image へそのまま戻せる）。
- **動かし方**: image の版を替えて起こし直す（[動かす](docs/src/run.md) の「版を上げる」）。

## 2.4.0

トークンの使用量の行に、区間の total input tokens の和を足す版（t-g663。使用量を見る hexascope が、和と 1 API リクエストあたりの total input tokens を、値も計算も持たずに出せるようにする）。

- **API（足しただけ）**: 使用量の行（ListUsage の `Usage`・PutUsage の答え）の終わりに、任意の欄 `totalInputTokens` を足した。区間の total input tokens（1 つの API リクエストで送った量: 入力 ＋ cache 読み ＋ cache 書き）の和で、castlist が `inputTokens` ＋ `cacheReadTokens` ＋ `cacheWrite5mTokens` ＋ `cacheWrite1hTokens` を出す。送り手は送らない（PutUsage の入力には無い）。前に足した行にも付く。server はいつも付けるが、定義は任意の欄（前の版の答えを読む client を壊さないため）。読む側は、同じ時の行をまとめる時に足す。
- 前の欄の名と意味（`turns`・`maxContext` など）は替えていない。
- DB の移行の SQL は足していない（2.3.1 の volume でそのまま起き、2.3.1 の image へそのまま戻せる）。
- **動かし方**: image の版を替えて起こし直す（[動かす](docs/src/run.md) の「版を上げる」）。

## 2.3.1

同時に来る書き込みが、遅い disk の上で 503「混んでいる」になるのを直した版（AI-69。CI の 50 同時の試験がたまに落ちていた。台帳 #124・#525）。API・定義（`model/` の `.smithy`）・作った SDK・誤りの文は 2.3.0 と同じ。

- **commit で disk に書き切らない**: どの接続も `synchronous=NORMAL` にした（前は sqlx の既定の `FULL`）。前は commit ごとに disk に書き切るのを待ったので、書く接続（1 本）に並んだ書き手の待ちが「書き切る長さ × 並んだ数」になり、disk が遅い時に 2 秒（`WRITE_WAIT`）を越えて 503 になった。
- **1 秒ごとに書き切る**: server が、別の書き切る接続（1 本）で 1 秒ごとに `wal_checkpoint(PASSIVE)` を流し、続けて WAL の file を fsync する（長い読みの間に checkpoint が写せない回も、WAL は書き切る）。書き手も読み手も待たせない。
- **失いうる物**: castlist の process だけが落ちた時は、何も失わない。VM・機械が急に落ちた時は、直前 1 秒ほどの記録を失いうる（DB は壊れない）。その時に返したアクターの名は、起き直した後の登録にもう一度配られうる（id は UUID なので重ならない。[DB](docs/src/db.md) の「接続」）。
- **CI・開発**: 定義から SDK を作る生成器の jar を、版と digest を固めて取る（AI-66。`model/smithy-lock.json`・`ci/gen.sh`）。image の中身は変わらない。
- DB の移行の SQL は足していない（2.3.0 の volume でそのまま起き、2.3.0 の image へそのまま戻せる）。

## 2.3.0

トークンの使用量の行に、額の内訳を持たせる版（t-p39f。送り手の roster が回ごとに計算した内訳を持ち、使用量を見る hexascope は値段の表を持たずに読むだけにする）。

- **API（足しただけ）**: PutUsage の入力と使用量の行（ListUsage・PutUsage の答え）に、任意の欄 `inputCostMicroUsd`・`outputCostMicroUsd`・`cacheReadCostMicroUsd`・`cacheWrite5mCostMicroUsd`・`cacheWrite1hCostMicroUsd`（100 万分の 1 ドル。トークンの 5 つの欄と対）。5 つみな付けるか、みな付けないか（一部だけは 400 `usage-cost-parts-partial`）。付けたら、和が `costMicroUsd` と合う（違えば 400 `usage-cost-parts-sum`）。内訳の無い行（2.3.0 より前に送った行と、付けずに送った行）は、答えに 5 つの欄を出さない。読み手は替えなくてよい（restJson1 の読み手は知らない欄を読み飛ばす。callboard も替えない）。
- **同じ id の送り直し**: 本文の写しには、付けた時だけ 5 つを入れる。付けない本文の写しは 2.2.2 と同じなので、前の行を前の本文で送り直すと 200 のまま。
- **DB の移行 0003（`0003_usage_costs.sql`）**: `usage` の表に 5 つの列（NULL を許す・0 以上）を足す。前の行は NULL のまま。足すだけの trigger は替えない。**2.2.2 の image へは、同じ volume で戻せない**（2.2.2 は、後の版の移行を当てた DB を断る）。戻す時は、上げる前に取ったバックアップからリストアする（[動かす](docs/src/run.md) の「版を上げる」）。
- **送り手**: roster は、8802 を 2.3.0 に上げた後に、内訳を送る版にする（古い castlist は知らない欄を黙って捨てるので、先に roster を替えると、その間の行の内訳が落ちる）。

## 2.2.2

image に、配る時に添える許しの文（`/licenses`）を置く版（t-p9jg）。API・DB・誤りの文・server の振る舞いは 2.2.1 と同じ（定義 `model/` と server の code は変えていない）。

- **`/licenses` を足す**: binary に入る第三者の crate の一覧と許しの文（`castlist-server.third-party.txt`。image の build の段で cargo-about が `Cargo.lock` から作る）・Rust の std とその依存（`rust-std-COPYRIGHT.html`）・static に入る musl libc（`musl-COPYRIGHT`）・LICENSE の file も authors も持たない crate の著作権の行（`third-party-holders.txt`）・castlist 自身の MIT（`castlist-LICENSE`）。前は、MIT・BSD-3-Clause・BlueOak-1.0.0（minicbor）などの crate が求める許しの文を、image に添えていなかった。
- image の layer が 2 枚から 3 枚になる（`/licenses` の 1 枚）。`ci/check-image.sh` が、中身の一覧に加えて、型どおりの文の crate がみな著作権の主の記しを持つかを見る（`ci/check-licenses.sh`）。
- DB の移行の SQL は足していない（2.2.1 の volume でそのまま起き、2.2.1 の image へそのまま戻せる）。

## 2.2.1

起きた行と止める合図の直しの版（t-q4kd）。API・DB・誤りの文は 2.2.0 と同じ（定義 `model/` は変えていない）。

- **起きた行の `listen=` に、待ち受けた所を出す**（前は、設定 `CASTLIST_LISTEN` の字）。port を 0 にして起こすと、OS が取った port が出る（`listen=127.0.0.1:0` でなく `listen=127.0.0.1:41234` など）。callboard・usagescope の browser の試験が、この行から port を読めるようになる（それらの `e2e/listen-port.sh` が `lsof` で読む代わりを外すため）。名で書いた設定（`localhost:8080` など）は、解いて待ち受けた所（`127.0.0.1:8080` か `[::1]:8080`）で出る。既定の `0.0.0.0:8080` は、前と同じ字。
- **止める合図の受け口を、DB を開く前に作る**（前は、起きた行を出した後）。起きた行を見てすぐ送った合図で、記録を書かずに殺されることが無くなった（Linux で、起きた行を見てすぐ SIGTERM を送ると、前は殺される回があった。pagetray の 2.1.0 の後の直し（pagetray #93）と同じ形）。DB を開く間・待ち受ける間に来た合図は、待ち受けた後に受けて、すぐ閉じる（前は、container の中では PID 1 なので無視され、止める命令の SIGKILL まで待った）。
- DB の移行の SQL は足していない（2.2.0 の volume でそのまま起き、2.2.0 の image へそのまま戻せる）。

## 2.2.0

誤りの文を、頼みの言語（日本語か英語）で返す版（AI-48。Product Manager の答え「案 1 サーバーが文にする・API と CLI」「項目２は英語で」）。**言語を付けない頼みの誤りの文が、日本語から英語に変わる。**日本語で受けるには `Accept-Language: ja` を付ける。

- **API の形は変えていない**（定義は v2.1.1 から壊す形に変わっていない: `ci/gen.sh --diff`。操作・型・欄は同じ。`model/model/castlist.smithy` は注釈だけが変わった（鍵と値の組の呼び方を「ラベル」に揃えた: #66）ので、file の digest は替わり、作り直した `crates/castlist-sdk/` も注釈だけが違う。`common.smithy` は変えていない）。定義を digest で固めて取る呼び手（callboard・roster）は、2.2.0 の tag に上げる時に `castlist.smithy` の digest を替えて、client を作り直す。変わるのは、誤りの `message` の字の言語だけ。誤りの種類（`X-Amzn-Errortype`）と状態の数は、言語で変わらない。
- **言語の決め方**: 頼みの `Accept-Language` の並びを前から見て、初めに当たった `ja`・`en`（`ja-JP` は `ja`。重み `;q=` は見ない）。header が無い・`*`・どちらでもない言語は、英語。守りの層（Host・Origin・時間切れ・本文の上限）が断る文も同じ。生成した層が自分で返す文（定義の形の検査の 400 など）は、今までどおり英語。
- **日本語の文は、2.1.1 の字と 1 字も違わない**（試験 `crates/server/tests/locales.rs` が、2.1.1 の字の写しと突き合わせる）。
- **受ける字が変わる呼び手**:

  | 呼び手 | 前 | 今 | 日本語で受けるには |
  |---|---|---|---|
  | 言語を付けずに呼ぶ物（`curl`・自前の client） | 日本語 | 英語 | `Accept-Language: ja` を付ける |
  | roster（PR #305 から） | 日本語 | 日本語（いつも `Accept-Language: ja` を付ける） | — |
  | callboard（1.7.0 から） | 日本語 | 画面の言語（`ja` か `en` を付ける） | — |
  | callboard 1.6.0 まで・roster の #305 より前 | 日本語 | **英語**（言語を付けない） | 先に callboard と roster を上げる |

- **上げる順**: roster（#305）と callboard（1.7.0）を先に入れてから、この版にする。先にこの版にすると、担当の読む誤りの文と、日本語の画面の誤りの訳が、英語になる。
- **文の置き場**: 外に出す文は、コードの中でなく `crates/server/locales/{en,ja}/main.ftl`（Fluent）に在る（`fluent-templates` で binary に埋める。image の中身は binary 1 つのまま）。足し方は、本の「開発」の「外に出す文」。
- **使い方の 1 行**（引数を付けて起こした時の stderr）は、環境の言語（`LC_ALL` → `LC_MESSAGES` → `LANG` の初めの空でない値。`C`・`POSIX` は英語）で出す。無ければ英語。
- **記録（log）**: 日本語だった記録の字（中の失敗・本文を読めない・中の失敗の訳の 3 つ）を英語にした。記録の行は、頼みの言語で変わらない。起こす時の誤り（DB を開けない・移行に落ちた）の字は、日本語のまま。
- DB の移行の SQL は足していない（2.1.1 の volume でそのまま起き、2.1.1 の image へそのまま戻せる）。

## 2.1.1

字だけの版（t-5dhg）。API・DB・動きは 2.1.0 と同じ。

- 呼び方: データの名「トークンの数と費え」を「トークンの使用量」に替えた（Product Manager の答え。callboard の画面の名「費え」も「使用量」に替える）。定義（`model/`）のコメントと、作り直した `crates/castlist-sdk/`、本の api・db・development、README、コードのコメント、外に出る誤りの文 2 つの字（PutUsage の 409「同じ id（…）のトークンの使用量が、違う中身で既にある」と、ListUsage に崩れた `nextToken` を渡した時の 400「nextToken が読めない（使用量の検索の nextToken ではない）」）。定義は wire の形が同じ（`ci/gen.sh --diff` が通る）。`common.smithy` は変えていない。
- 出した移行の file（`0002_usage.sql`）のコメントは、替えない決まりなので前の字のまま。
- DB の移行の SQL は足していない（2.1.0 の volume でそのまま起き、2.1.0 の image へそのまま戻せる）。
- `ci/check-wording.sh` が「費え」も止める（README・本・定義（`model/model`）。前の節の記録が残る CHANGELOG.md は見ない）。

## 2.1.0

アクターごとの「トークンの数と費え」を残す版（t-j4pp）。足しただけで、前からある操作と欄は変えていない（定義は v2.0.0 から壊す形に変わっていない: `ci/gen.sh --diff`。`common.smithy` は変えていない）。

- API: 操作 `PutUsage`（`PUT /api/usage/{usageId}`）を足した。1 行は、アクター 1 人の、時計の 1 時間（UTC の時）の内の、同じ種類（model・手伝いの種類・speed・service tier）の回のまとめ（回の数・トークンの数・web の検索と取得の回数・額・いちばん長い文脈・文脈の長さの段ごとの数）。同じ id で同じ本文は 200、違う本文は 409。区間が同じ UTC の時の内に無い・同じ段が 2 つ・段の和が行と合わない、は 400。
- API: 操作 `ListUsage`（`GET /api/usage`）を足した。`from`・`to`（必ず要る。`from <= toAt < to`。31 日まで）・`label`・`actorId` で絞り、行と、その頁に出てきたアクター（id・名・ラベル）を返す。集計はしない（まとめるのは呼ぶ側）。
- **読む側の決まり**: 同じアクター・同じ時・同じ種類の行は 2 つ以上在りうる（送り手が、増えた分を新しい行で送る）。数は足し、`maxContext` は大きい方を取る（[API](docs/src/api.md)）。
- **DB の移行の SQL を足した**（`0002_usage.sql`。表 `usage` を 1 つ足すだけで、今の表には触らない）。**この版を当てた volume は、前の版（2.0.0）の image では開けない**（戻すなら、上げる前のバックアップから: [動かす](docs/src/run.md) の「版を上げる」）。
- 圧縮の出来事（`compacted`）の `detail` に、送り手が圧縮の前後の長さを載せるようになる（roster の側の変更。castlist は、今までどおり `detail` を好きな JSON の物として受ける）。
- smoke: 数の行を書いて読み返すことを足した。

## 2.0.0

**画面を外した版（壊す変わり）。**アクターの一覧・プロフィール・タイムライン・相関図は、castlist の API を通して [callboard](https://github.com/uraitakahito/callboard)（0.2.0 から）が出す（AI-32）。API と DB は変えていない。

- **前の画面の URL は、どれも 404 になる**（閉じる。callboard へは送らない。Product Manager の決め）: `GET /`（一覧）・`GET /actors/{id}`（プロフィール）・`GET /graph/timeline`・`GET /graph/network`・`GET /static/…`。同じ画面は、callboard の `http://127.0.0.1:8803/actors/`・`/actors/{id}`・`/graph/timeline`・`/graph/network` にある（プロフィールと図の path は同じで、番地だけが替わる。一覧は `/` から `/actors/` に替わる）。
- **上げる前に**: callboard を 0.2.0 からにして、castlist の 4 つの画面が callboard で開くことを見る。castlist の画面の URL を指している所（roster の `castlist` の命令が出すプロフィールの URL・pagetray の `PAGETRAY_CASTLIST_LINK_URL`）を、callboard の番地に替える。
- API: 操作と欄は 1.1.0 と同じ（定義は v1.1.0 から壊す形に変わっていない: `ci/gen.sh --diff`）。一覧の行の `url`（`/actors/{id}`）は、そのまま（callboard の画面の path。castlist の番地に付けても開かない）。定義は、この欄の注を直しただけで、wire の形は替わらない。
- DB の移行の SQL は足していない（1.1.0 の volume でそのまま起きる。戻す時も、1.1.0 の image で同じ volume を開ける）。
- 答えの頭の印: HTML の答えが無くなったので、Content-Security-Policy は付けない。`X-Content-Type-Options: nosniff` と `Referrer-Policy: no-referrer` は、今までどおり、どの答えにも付く。
- 無くした物: 画面の code（`templates/`・`static/`・`crates/server/src/ui.rs`・`ui/params.rs`・並べる計算の `timeline.rs`）・画面の試験（`crates/server/tests/ui.rs`・`e2e/`）・取り込んだ cytoscape と、その突き合わせ（`ci/check-vendor.sh`）・画面の本（`docs/src/ui.md`。callboard の本の「画面」に移った）。image の binary から、template・CSS・script が消える。
- CI: job `e2e` を無くした（ruleset で必須にしている時は、外す）。`ci/check-wording.sh` の、画面の字の決まりは callboard に移した。smoke は、前の画面の道が 404 なことを見る。

## 1.1.0

画面を別の server（callboard）に移すために、API に足した版（AI-32）。足しただけで、前からある操作と欄は変えていない（定義は v1.0.0 から壊す形に変わっていない: `ci/gen.sh --diff`）。DB の移行の SQL は足していない（1.0.0 の volume でそのまま起きる。戻す時も、1.0.0 の image で同じ volume を開ける）。

- API: 一覧の行（`ListActors` の `actors[]` と `GetLineage` の `nodes[]`）に、欄を 2 つ足した。`presence`（稼働を替える出来事の最新の種類。`GetActor` の `state.presence` と同じ）と `skewed`（時刻ずれの行を持つか。絞りの `skewed` と同じ意味）。どちらも、必ずあるとは決めていない欄（前の版の答えには無い）。
- API: 操作 `GetTimeline`（`GET /api/timeline`）を足した。タイムラインを描く元の値（`GetGraph` と同じ組の点と線に、その点の出来事と、model と effort の行の全部を足す）。並べる計算は、呼ぶ側がする。
- 画面は変えていない（一覧・プロフィール・タイムライン・相関図は、今までどおり castlist が出す）。
- 定義の注: `ListActorSettings` の注から、0.4.x の server を指す字（「今の server と同じ」）を消した（wire の形は替わらない。定義の file の digest は替わる）。
- 1.0.0 の節の直し: CI と release の smoke の打ち方は `ci/smoke-image.sh <image>`（引数は image だけ）。1.0.0 の節は `ci/smoke-image.sh <image> api` と書いているが、後ろの引数は、0.4.x の server の code を消した時に無くした。
- smoke: `GET /api/timeline` が、書いた出来事を返すかを足した。

## 1.0.0

AI-36 の作り直しの新しい server（`crates/server`）を、ふつうの release にした版。この版から、image（`Containerfile`）に入るのは新しい server で、今の server（0.4.x）の image は出さない。API と DB の移行の SQL は 1.0.0-rc.1 と同じ（0.4.x からは、どちらも替わる。1.0.0-rc.1 の節）。

- **切り替え（0.4.x から上げる時）: volume は新しい物（`castlist-data-v1`）にし、先に migrate で移す。** 今の volume（`castlist-data`）では起こさない（新しい server は今の server の DB を開かずに止める）。今の server の `GET /v1/backup` で写しを取り、この版の image に `migrate --from <写し> --to /data/castlist.db` を付けて新しい volume に移し、移し終えてから新しい volume で起こす。今の volume は、戻す時のために残す。手順は [release を出す](https://uraitakahito.github.io/castlist/release.html) の「切り替え」、起こす行は [動かす](https://uraitakahito.github.io/castlist/run.html)。
- API: 1.0.0-rc.1 と同じ（`/api/…`。形は [新しい API の形](https://uraitakahito.github.io/castlist/api.html)（1.0.0 から API の仕様に入れた））。定義（`model/`）は、例の引数の値の `:` を `%3A` で書くようにしただけで、wire の形は替わらない。`HEAD` の答えの `Content-Length` を、`GET` と同じにした。
- image と release: `Containerfile` が新しい server を作る（binary は今と同じ `/castlist-server`。環境変数・port も同じ）。CI の job `image` と release の確かめは、新しい API の形の smoke（`ci/smoke-image.sh <image> api`）を流す。release の workflow の rc の分け（`-rc.` の tag だけ `Containerfile.next`）は無くした（`-rc.` の tag を pre-release にする所は残す）。`Containerfile.next` と今の server の code は段 9 で消す。
- smoke の予行（1.0.0-rc.1 の後に足した）: image の smoke の終わりに、今の版（v0.4.0。digest で固める）に今の API でアクター・ラベル・線・model と effort（登録で頼んだ物と、見た物）・出来事を置いて写しを取り、この image の migrate で新しい volume に移し、照らしの行がみな ok で、新しい API で同じ物が読めるかを見る。予行の途中の container は消さずに止め、落ちた時に log を出す。
- docs: [動かす](https://uraitakahito.github.io/castlist/run.html) の起こす行を、切り替えの後の形（`v1.0.0`・volume `castlist-data-v1`・`/api/backup`・`/api/logs`）にした。[release を出す](https://uraitakahito.github.io/castlist/release.html) の rc の節を切り替えの手順にし、今の server（0.4.x）を直して出す道を消した（1.0.0 の後は出さない。戻す時は v0.4.0 の image と今の volume で起こす）。

## 1.0.0-rc.1

AI-36 の作り直しの初めの候補（pre-release）。この版の image は、新しい server（`crates/server`。Smithy の定義 `model/` から作った骨の上に処理を入れた物）を `Containerfile.next` で作った物で、今の server（0.4.0）とは別の物。動いている castlist（`castlist.box`）は替えない。切り替え（AI-36 の段 8）までは、試しと予行にだけ使う。

- **API がみな替わった**（今の server との互換は無い。Product Manager の決め: AI-36）: 道は `/api/…`（`/healthz` だけは外）、protocol は restJson1、欄の名は camelCase、誤りは定義に書いた型（`X-Amzn-Errortype` と `{"message":…}`）、ページ送りは `nextToken`・`maxResults`、時刻は UTC だけ。形は [新しい API の形](https://uraitakahito.github.io/castlist/api.html)（1.0.0 から API の仕様に入れた）。
- **DB の移行の SQL が替わった**: 新しい server は、新しい migrations（`crates/server/migrations/`）で新しい DB を作る。**今の volume（`castlist-data`）では起こさない**（新しい server は今の server の DB を開かずに止める）。今のデータは、今の server の `GET /v1/backup` の写しから `castlist-next migrate --from … --to …` で新しい volume に移す（id・順・時刻の字・本文の写しを守り、数と中身の digest と外のキーを照らす）。手順は [release を出す](https://uraitakahito.github.io/castlist/release.html) の「rc を動かす時と切り替え」。
- 画面（一覧・プロフィール・タイムライン・相関図）は今と同じ。相関図は `/api/graph` を読む。
- image の中身・環境変数・port は今と同じ（binary は `/castlist-server`）。起こし方は、volume のほかは今と同じ（volume は新しい物にする）。

## 0.4.0

落ちた session の終わりを、送り手（tpm）が推して後から送る「推しの幕引き」を描き分ける（t-3ec4。PM の答え: 案 B）。API（`/v1/`）は答えに欄を 1 つ足しただけで、移行の SQL は替わらない（0.3.0 と同じ volume で起き、0.3.0 へもそのまま戻せる）。起こし方・環境変数・image の中身も変わらない。

- API: `GET /v1/actors/{id}` と `GET /v1/graph` の `state`、`GET /v1/actors` の行に `inferred` を足した。今の状態を決めた出来事が、推しの幕引き（`closed` で `detail.inferred` が JSON の true）なら `true`（今の帯を終わらせた出来事で決める。推しの幕引きの後に遅れて来た退場では `true` のまま）。出来事の受け取り方は替わらない（`detail` は前から好きな JSON の物を受ける）。
- 画面: タイムラインは、推しの幕引きで終わる帯の、最後の便りから終わりまでを点線の縁と薄い塗りで描き、マウスを重ねると推した訳（居場所が消えた・居場所に別の session が入った）を出す。凡例に「点線の帯」を足した。一覧とプロフィールの状態は「停止（推し）」、相関図の点の説明も「停止（推し）」。
- docs: 推しの幕引きの `detail` の形（`inferred`・`reason`）を API の章に書いた。概要の page から、API と画面の中身を並べ「動かす」「release を出す」を指す文を消した（#33。サイドメニューが同じ道案内をする）。
- 試験: 推しの帯の並べ方（単体）・`state.inferred`（API）・画面の字（ui）・相関図の説明（e2e）を足した。e2e の見本の other.1 は、推しの幕引きで終わる。

## 0.3.0

不正終了の原因を、後から調べられるようにした。系図の画面を消した。API（`/v1/`）は道を 1 つ足しただけで、移行の SQL は替わらない（0.2.0 と同じ volume で起き、0.2.0 へもそのまま戻せる）。起こし方・環境変数・image の中身も変わらない。

- 記録: 自分の終わり方と、時刻つきの記録を、volume の `/data/logs/` に残す（[動かす](https://uraitakahito.github.io/castlist/run.html) の「落ちた後に調べる」）。`container logs` は container を起こし直すと消えるが、こちらは残る。
  - 起きるたびに、前回の終わり方を 1 行で出す（`previous: …`）: きれいに止まった・止める合図は受けたが終わり切らなかった・panic（場所と文）・誤りで終わった（訳）・停止の印なし（最後に生きていた時刻）。
  - 記録の file（`server.log`）には、今までの行に加えて、問い合わせごとの 1 行（method・path・status・かかった時間）を書く。
  - **ディスクの上限**: 記録は 1 MiB × 4 file で回し、終わり方の印は 64 KiB まで。合わせて 4 MiB と 64 KiB を超えない。書けない時も castlist は動く（行を捨てる）。
- API: `GET /v1/logs` を足した。印と記録を古い順の字で返す（止めずに読める）。ほかの道は替わらない。
- **log の行の形が変わった**: `container logs` に出るどの行も、頭に時刻（UTC）と重さ（`INFO` など）が付く（`2026-01-02T03:04:05.000000Z  INFO castlist_server: castlist 0.3.0 listen=… db=…`）。行の中の文（`castlist <版> listen=… db=…`・`castlist stopped`）は変わらない。初めの行は、前回の終わり方になった。問い合わせごとの行は `container logs` には出ない（量を増やさないため）。誤りの行は、stderr でなく stdout に出る。止める合図を受けた時に `signal SIGTERM`（か `SIGINT`）の行を出す。
- 画面: 系図の画面（`/graph/tree`）を消した。前の URL は 404。一覧・タイムライン・相関図の頭の「系図へ」も無い（Product Manager の決めごと: 系図は使わない）。API と移行は替わらない。
- 画面: 期間の link の行の見出し「期間をすぐ選ぶ（…）」を「期間（今の条件のまま、期間だけを替えます）」に替えた。
- docs: 図の呼び名から記号（図 B・図 C）を外し、名だけ（タイムライン・相関図）にした。
- docs と誤りの字: DB の「写し」を「バックアップ」、「写しから戻す」を「バックアップからリストアする」にそろえた（`GET /v1/backup` の誤りの字も）。run.md の見出し「断るのは、機械の外からだけ」を「同じ network の container からは届く」にした。roster の `CASTLIST_VERSION` を上げる段を [release を出す](https://uraitakahito.github.io/castlist/release.html) に書いた。
- 中: 記録の 1 行を同期で書く `src/runlog.rs` だけ、塞ぐ呼び出しの断り（clippy）を外した（`panic = "abort"` で、落ちる直前の行を残すため）。
- 試験: 試験ごとに空の folder を作り、その中に DB を置く（記録が DB の隣の `logs/` にできるため）。本物の binary を止め方ごとに起こし直す試験（`tests/runlog.rs`）と、image の smoke での確かめを足した。

## 0.2.0

送り手の時刻の名を `at` から `sent_at` にした（PM の答え。`at` だけでは誰の時刻か分からないため）。API（`/v1/`）と移行の SQL が替わる。

- 移行: `0003_sent_at.sql` が、`actors`・`bindings`・`links`・`events`・`settings` の列 `at` を `sent_at` にする（列の名を替えるだけで、行は書き替えない）。**当てた後は 0.1.x では開けない。前の版へ戻すなら、上げる前に取った写しから戻す。**
- API: 書く 4 つの道（`POST /v1/actors`・`PUT /v1/events/{id}`・`PUT /v1/links/{id}`・`PUT /v1/settings/{id}`）の本文は `sent_at`。移る間は 0.1.x の名 `at` も受ける（両方を付ければ 422）。答えの行は、どれも `sent_at`（送り手の時刻の `at` の鍵は出ない。`?at=` の答えだけは、頭の `at` に問いの時点を返す）。`at` が読めない時の字は「sent_at（0.1.x の名 at） は RFC 3339 の時刻」。同じ id を前の名と新しい名で送り直しても、同じ物として 200。
- API: 問い合わせの `?at=`（`GET /v1/actors?binding=…&at=`・`GET /v1/actors/{id}/settings?at=`）の名は替えない。castlist の時計（`received_at`）での時点だと docs に書いた。
- docs: DB の「表」の章に ER 図（表と外のキー）を足し、移行した DB と合うかを試験が見る（PM の答え: 案 B。SVG を db.md に直に書き、JavaScript は使わない）。
- docs: DB の「列」の章（列の型・NULL・既定・決まり・中身の形）を足し、移行した DB と合うかを試験が見る。送り手の時刻を何の時刻か説明した。
- 送り手（tpm）は、castlist を上げた後で `sent_at` を送るように替える（それまでは `at` のままで通る）。

## 0.1.3

画面と試験だけを替えた。API（`/v1/`）と移行の SQL は替わらない（0.1.2 と同じ volume で起き、0.1.2 へもそのまま戻せる）。

- 画面: 「AI」の印を消し、人（Product Manager）にだけ「人」を付ける（一覧・プロフィール・系図・タイムライン・相関図の説明）。種類の絞りは、人を探す道として残す。
- 画面: 一覧・系図・タイムライン・相関図の絞り込みの枠の見出しの括弧書きを消した（訳は docs の画面の章に残す）。
- 画面: 期間の欄の読めない値の 400 の画面は、欄の見出しと直し方を書く（「「稼働した期間（から）」の日時を読めません。日時の欄で選ぶか、2026-11-22T13:00 の形で入れてください。」）。API の訳は替わらない。
- 画面: タイムラインの帯の字を、矢印の線（点線・実線）が通る所を避けて書く。空いた所に収まらなければ書かない（値は帯にマウスを重ねると出る）。
- 中: 使われていない `Db::actor_at`・`Db::actors_with_label` を消した（索引は移行にあるので残る）。
- 試験: CI の負荷の試験（job `load`）の一時の DB を memory の上（`/dev/shm`）に置く。CI の機械の disk の詰まりで、稀に 503 で落ちていた。基準は替えない。

## 0.1.2

画面だけを替えた。API（`/v1/`）と移行の SQL は替わらない（0.1.1 と同じ volume で起き、0.1.1 へもそのまま戻せる）。

- 画面: 一覧の稼働した期間と、系図・タイムライン・相関図の登録した期間の欄を、browser の日時の欄（`datetime-local`）にした。入れた時刻は日本時間として RFC 3339（`+09:00`）にしてから探す。RFC 3339 の期間を書いた前の link も、そのまま効く。
- 画面: 期間の欄の下に「期間をすぐ選ぶ」の link（直近 1 時間・今日・昨日・直近 7 日。script なし）。ほかの条件はそのままで、期間を RFC 3339（`+09:00`）で URL に置くので、開いた URL を証拠に貼れる。
- 試験: 期間の欄とすぐ選ぶ link を、画面の試験（`tests/ui.rs`）と本物の browser の試験（`e2e/tests/dates.spec.ts`）で見る。

## 0.1.1

API と移行の SQL は替わらない（0.1.0 と同じ volume で起き、0.1.0 へもそのまま戻せる）。

- 画面の字を直した: 状態（稼働中・停止）・図の名（系図・タイムライン・相関図。まとめは図 A・B・C）・時刻ずれあり・ラベル・説明の文は です・ます（Product Manager が決めた字の一覧の通り）。
- docs: container の名を `castlist.box` にした（同じ network の container が DNS の domain `box` で名で引くため。置き場の pagetray は `http://castlist.box:8080` で聞く）。`Host` の検査が断るのは機械の外とほかの browser のページだけで、同じ network の container からは届くことを書いた。1 台の機械を指す言い方を、どの機械でも通じる言い方に直した。
- repo の設定: pm-only の守りの match に、新しい名 `castlist.box` を足した（前の名も残す）。
- CI: 「動かす」の container の命令が名 `castlist.box` を指し、pm-only の守りに当たるかを見る `ci/check-run-docs.sh`。公開する字に、1 台を指す言い方・前の画面の字が無いかを見る `ci/check-wording.sh`。

## 0.1.0

初めの版。API は `/v1/`。移行の SQL は `0001_init.sql`・`0002_search.sql`。

- アクターの台帳。Claude Code の session 1 つ（起動 1 回）と、人（Product Manager）を、それぞれ 1 つのアクターとし、本当の id（UUID v7）と名（`<接頭辞>.<n>`）を castlist が出す。Claude Code の session の id などは「付随する id」として残す。
  - API: 登録（`POST /v1/actors`。鍵の付随する id で 1 つにまとめる）・出来事（`PUT /v1/events/{id}`。登場・退場など 10 の種類）・線（`PUT /v1/links/{id}`。起動した・引き継いだ）・model と effort（`PUT /v1/settings/{id}`）・引き当て（`POST /v1/resolve`）・1 つのアクター（`GET /v1/actors/{id}`）。同じ id で同じ本文は 200、違う本文は 409。
- 足すだけの記録。どの表にも、書き替えと消しを断る trigger がある。Rust の source に書き替える・消す SQL が無いかを、`ci/check-sql.sh` が CI で見る。
- 外のキー（消す・替える時は断る）。起きる時に `PRAGMA foreign_key_check` を流し、崩れた行があれば起きない。
- model と effort の名の一覧（master の表 `models`・`efforts`）。知らない名は足す。`effort` は low・medium・high・xhigh・max を初めから持つ。
- 監査の検索: アクターを探す（`GET /v1/actors`）・誰が起動したか・誰を起動したか（`GET /v1/actors/{id}/lineage`）・時刻 T の model と effort（`GET /v1/actors/{id}/settings`）・model と effort の行（`GET /v1/settings`）・出来事（`GET /v1/events`）。
- 図の点と線（`GET /v1/graph`）と、動かしたまま取れる DB の写し（`GET /v1/backup`）。`GET /healthz` は版と castlist の今の時刻を返す。
- 画面: アクターの一覧（`/`）・プロフィール（`/actors/{id}`）・系図（図 A。`/graph/tree`）・タイムライン（図 B。`/graph/timeline`）・相関図（図 C。`/graph/network`）。相関図だけが script を使い、ほかは script なしで読める。
- 守り:
  - `Host` が `127.0.0.1`・`localhost` でない要求と、`Origin` の付いた書く要求を 403 で断る（castlist を動かす機械の browser で開いた、ほかのページからは書けない）。
  - 画面の応答に CSP（`default-src 'none'; script-src 'self'; style-src 'self'; …`）を付け、inline の script と style を使わない。
  - 相関図が使う cytoscape 3.35.0（MIT）は、CDN から読まず、`static/vendor/` に取り込んで binary に埋め込んで配る。npm の物と同じかを `ci/check-vendor.sh` が CI で見る。
- 動かす物: 空の image に binary 1 つ（`castlist-server`）と空の `/data`。止める合図（SIGTERM）で、走っている物を終えてから閉じる。並列の問い合わせを待たせない（塞ぐ呼び出しと、鍵を握ったままの await を clippy で断る）。負荷の試験（50 の客で 10 秒）を CI で流す。
