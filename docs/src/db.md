# DB

SQLite の file 1 つ（`CASTLIST_DB`。既定は `/data/castlist.db`）。表・索引・view は `crates/server/migrations/0001_init.sql` にあり（1.0.0 から。0.4.x の 3 つの移行を当てた後の形を 1 つにまとめた物）、トークンの使用量の表（`usage`）は `0002_usage.sql` が足し（2.1.0 から）、額の内訳の列は `0003_usage_costs.sql` が足し、`0004_usage_names.sql` が使用量の列の名と段の JSON の鍵を新しい名にする（3.0.0 から）。仕事の出来事の表（`work`）は `0005_work.sql` が足し（3.1.0 から）、リクエストの間隔と cache の表は `0006_cache_gaps.sql` が `cache_gaps` の名で、道具の呼びの表（`tool_events`）は `0007_tool_events.sql` が足し（どちらも 3.2.0 から）、`0008_request_intervals.sql` が `cache_gaps` を `request_intervals` に替え（4.0.0 から）、`0009_sessions.sql` が表・列・view の名をセッションの名に替える（5.0.0 から。下の「表」）。`0010_session_cli_usage_effort.sql` が `sessions.cli` と `usage.effort_id` の列を足す（6.1.0 から。列を足すだけで、前の行は NULL のまま。当てた後は 6.0.x の image で開けない）。待ちの表（`waits`）は `0011_waits.sql` が足す（6.2.0 から。表を足すだけ。当てた後は 6.1.x の image で開けない）。`0012_usage_long.sql` が `usage` に長い入力の割増の 3 列を足す（6.4.0 から。列を足すだけで、前の行は NULL のまま。当てた後は 6.3.x の image で開けない）。`0013_waits_ceo.sql` が `waits` を作り直し、種類の `CHECK` に `ceo` を足す（6.5.0 から。SQLite は `CHECK` を替えられないので、表の名を替えて同じ形の表を作り、行を `seq` ごと写して前の表を消す。行・索引・足すだけの trigger・`seq` の続きは替わらない。当てた後は 6.4.x の image で開けない）。`0014_session_external_key.sql` が `sessions.external_key` の列を足す（7.3.0 から。列を足すだけで、前の行は NULL のまま。当てた後は 7.2.x の image で開けない）。移行の SQL は binary に埋め込む。移行は足すだけで、出した file は替えない（替えていないことは `crates/server/tests/migrations.rs` が中身の写しで見る）。後のバージョンが書いた DB は、開かずに断る（[API](api.md) の「データ」）。

## 接続

- WAL。書く接続は 1 本だけ（番号を数える所と、同じ物かを見る所が 1 列に並ぶ）。読む接続は 4 本で、読むだけ。書いている間も、読む物は待たない。図の点と線とタイムラインとリクエストの間隔と cache と道具の呼びの frame（`GetRequestIntervalFrame`・`GetToolUseFrame`）の重い読みは、別の読むだけの接続 2 本だけを使い、軽い読み（引き当て・検索・画面）の 4 本を取らない（並べて描いても、引き当てが空きを待たない）。
- どの接続にも `foreign_keys=ON`・`recursive_triggers=ON`（置き換えの insert が行を消す時も、消しを断る trigger が動く）・`busy_timeout` 5 秒・一時の物は memory・`synchronous=NORMAL`。
- commit では disk に書き切らない（`synchronous=NORMAL`）。書き切るのは server で、1 秒（`SYNC_EVERY`）ごとに、別の書き切る接続（1 本）で `PRAGMA wal_checkpoint(PASSIVE)` を流して DB の本体へ写し（書き手も読み手も待たせない）、続けて WAL の file を fsync する。長い読み（バックアップの `VACUUM INTO`・重い読み）が開いている間は checkpoint が写せない回があり、その回は SQLite が WAL を書き切らないので、WAL の fsync は写せたかに依らずにする。commit ごとに書き切ると、書く接続に並んだ書き手の待ちが「書き切る長さ × 並んだ数」になり、disk が遅い時に 2 秒を越えて 503 になった（AI-69）。
- WAL が 1000 page を越えた時は、書く接続の commit も書き切る（SQLite の自動 checkpoint。1 秒ごとに写すので、ふだんは届かない）。
- castlist の process だけが落ちても何も失わない。VM・host が急に落ちた時は、直前 1 秒ほどの記録を失いうる（DB は壊れない）。その時に返したセッションの名（`<接頭辞>.<n>`）は、起き直した後の登録にもう一度配られうる（消えた行の n を、次の登録が取る。id は UUID なので重ならない）。
- 書く接続を 2 秒・読む接続を 3 秒待っても空かなければ、API は 503「混んでいる」（`Unavailable`）で返す。
- 起きる時に、移行を当て（後のバージョンが書いた DB なら、当てずに止まる）、その後で `PRAGMA foreign_key_check` を流す。崩れた行が 1 つでもあれば、表と rowid を出して起きない。

## 足すだけ

台帳は足すだけで、書き替えも消しもしない。

- どの表にも、`before update` と `before delete` の trigger があり、`raise(abort, 'append-only: <表>')` で断る。`update`・`delete`・`insert or replace`・`on conflict do update` のどれも、この trigger で落ちる。
- Rust の source には、行を書き替える・消す SQL を書かない。`ci/check-sql.sh` が見張り、CI で流す（`ci/testdata/bad-sql.rs` で、見張りが当てることも見る）。
- 知らない model・effort の名は `insert … on conflict(name) do nothing` で足す（あれば何もしない）。

## 時刻と順

| 欄 | 中身 |
|---|---|
| `seq` | 受けた順の番号（`integer primary key autoincrement`）。master の表には無い |
| `sent_at` | 送り手の時刻。送り手（今は roster）が送る時に付けた、送り手の時計の時刻。UTC の RFC 3339 に直して残す（秒の下は要る桁だけ）。0.4.x から移した行は、送られた字のまま（時差の付いた字もある。読む所が UTC に直す）。送り手の時計がずれていれば、この値もずれる |
| `received_at` | castlist の時計（UTC・ミリ秒まで・24 字）。書く transaction の中で、今と、どの表の最新の `received_at` の遅い方にする。戻らない |
| `clock_skew` | `sent_at` と `received_at` が 5 分より離れていれば 1。受けはする |

- 「最新」は `seq`（大きい方）だけで決める。送り手の時計がずれていても、`sent_at` では決めない。ただし、セッションの最後の待ち（`waits`）は、送り手の通し番号 `n` の大きい方で決める（送り直しで受けた順が前後しても、前の待ちに戻らない）。
- 時刻の窓で探すのは `received_at`。ただし使用量（`usage`）は区間の終わりの `to_at`、仕事の出来事（`work`）は起きた時刻の `occurred_at`、リクエストの間隔と cache（`request_intervals`）はリクエストの時刻の `at`、道具の呼び（`tool_events`）は出来事の時刻の `at` で探す。

## 表

表 `sessions` の 1 行が、セッション 1 つ。表・列・view の名は、5.0.0 の移行 0009（`0009_sessions.sql`）で、前の名（「アクター」）から今の名に替えた: 表 `actors` を `sessions` に、列 `actor_id` を `session_id` に、`from_actor`・`to_actor` を `from_session`・`to_session` に、view `actor_state`・`actor_current_settings`・`actor_current_bindings` を `session_state`・`session_current_settings`・`session_current_bindings` に。`tool_events` の会話の id（Claude Code の session id）の列は、`session_id` と紛れないよう `claude_session_id` にした（前は `session_id`）。名に前の名の付く索引と足すだけの trigger と view は、新しい名で付け直した。行と中身は替えていない。0009 に戻す移行は無い。戻す時は、上げる前に取ったバックアップからリストアする（[動かす](run.md) の「バージョンを上げる」）。

外のキーは `create table` の中に書き、消す・替える時は断る（`on delete restrict on update restrict`）。連れて消す（cascade）・空にする（set null）は使わない。どの表も `strict`。

<figure>
<svg viewBox="0 0 760 680" width="100%" role="img" aria-label="castlist の表と外のキーの ER 図" style="max-width:760px">
<defs><marker id="er-fk" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0,0L10,5L0,10z" style="fill:var(--icons)"/></marker></defs>
<g font-size="13" style="fill:var(--fg)">
<g style="stroke:var(--icons);stroke-width:1.5;fill:none">
<line data-fk="labels.session_id->sessions.id" x1="210" y1="44" x2="278" y2="160" marker-end="url(#er-fk)"/>
<line data-fk="bindings.session_id->sessions.id" x1="210" y1="164" x2="278" y2="190" marker-end="url(#er-fk)"/>
<line data-fk="events.session_id->sessions.id" x1="210" y1="304" x2="278" y2="250" marker-end="url(#er-fk)"/>
<line data-fk="links.from_session->sessions.id" x1="550" y1="62" x2="482" y2="160" marker-end="url(#er-fk)"/>
<line data-fk="links.to_session->sessions.id" x1="550" y1="80" x2="482" y2="176" marker-end="url(#er-fk)"/>
<line data-fk="settings.session_id->sessions.id" x1="550" y1="184" x2="482" y2="214" marker-end="url(#er-fk)"/>
<line data-fk="settings.model_id->models.id" x1="590" y1="262" x2="530" y2="318" marker-end="url(#er-fk)"/>
<line data-fk="settings.effort_id->efforts.id" x1="680" y1="262" x2="680" y2="318" marker-end="url(#er-fk)"/>
<line data-fk="usage.session_id->sessions.id" x1="320" y1="410" x2="360" y2="262" marker-end="url(#er-fk)"/>
<line data-fk="usage.model_id->models.id" x1="430" y1="440" x2="480" y2="388" marker-end="url(#er-fk)"/>
<polyline data-fk="usage.effort_id->efforts.id" points="430,500 505,500 505,400 640,400 640,388" marker-end="url(#er-fk)"/>
<line data-fk="work.session_id->sessions.id" x1="196" y1="410" x2="296" y2="262" marker-end="url(#er-fk)"/>
<line data-fk="request_intervals.session_id->sessions.id" x1="380" y1="114" x2="380" y2="138" marker-end="url(#er-fk)"/>
<polyline data-fk="waits.session_id->sessions.id" points="200,610 205,610 205,396 286,262" marker-end="url(#er-fk)"/>
</g>
<g data-table="sessions">
<rect x="280" y="140" width="200" height="120" rx="6" style="fill:var(--bg);stroke:var(--links);stroke-width:2"/>
<rect x="280" y="140" width="200" height="24" rx="6" style="fill:var(--table-header-bg);stroke:var(--links);stroke-width:2"/>
<text x="290" y="157" font-weight="bold">sessions（セッション）</text>
<text x="290" y="182">id　主キー</text>
<text x="290" y="200">issuer・name</text>
<text x="290" y="218">kind</text>
<text x="290" y="236">sent_at</text>
<text x="290" y="254">received_at</text>
</g>
<g data-table="labels">
<rect x="10" y="20" width="200" height="66" rx="6" style="fill:var(--bg);stroke:var(--table-border-color);stroke-width:2"/>
<rect x="10" y="20" width="200" height="24" rx="6" style="fill:var(--table-header-bg);stroke:var(--table-border-color);stroke-width:2"/>
<text x="20" y="37" font-weight="bold">labels（ラベル）</text>
<text x="20" y="62">session_id　外のキー</text>
<text x="20" y="80">key・value</text>
</g>
<g data-table="bindings">
<rect x="10" y="140" width="200" height="102" rx="6" style="fill:var(--bg);stroke:var(--table-border-color);stroke-width:2"/>
<rect x="10" y="140" width="200" height="24" rx="6" style="fill:var(--table-header-bg);stroke:var(--table-border-color);stroke-width:2"/>
<text x="20" y="157" font-weight="bold">bindings（付随する id）</text>
<text x="20" y="182">session_id　外のキー</text>
<text x="20" y="200">type・value</text>
<text x="20" y="218">is_key</text>
<text x="20" y="236">sent_at</text>
</g>
<g data-table="events">
<rect x="10" y="280" width="200" height="102" rx="6" style="fill:var(--bg);stroke:var(--table-border-color);stroke-width:2"/>
<rect x="10" y="280" width="200" height="24" rx="6" style="fill:var(--table-header-bg);stroke:var(--table-border-color);stroke-width:2"/>
<text x="20" y="297" font-weight="bold">events（出来事）</text>
<text x="20" y="322">session_id　外のキー</text>
<text x="20" y="340">id・type</text>
<text x="20" y="358">detail（JSON）</text>
<text x="20" y="376">sent_at</text>
</g>
<g data-table="links">
<rect x="550" y="20" width="200" height="102" rx="6" style="fill:var(--bg);stroke:var(--table-border-color);stroke-width:2"/>
<rect x="550" y="20" width="200" height="24" rx="6" style="fill:var(--table-header-bg);stroke:var(--table-border-color);stroke-width:2"/>
<text x="560" y="37" font-weight="bold">links（線）</text>
<text x="560" y="62">from_session　外のキー</text>
<text x="560" y="80">to_session　外のキー</text>
<text x="560" y="98">id・type</text>
<text x="560" y="116">sent_at</text>
</g>
<g data-table="settings">
<rect x="550" y="160" width="200" height="102" rx="6" style="fill:var(--bg);stroke:var(--table-border-color);stroke-width:2"/>
<rect x="550" y="160" width="200" height="24" rx="6" style="fill:var(--table-header-bg);stroke:var(--table-border-color);stroke-width:2"/>
<text x="560" y="177" font-weight="bold">settings（model と effort）</text>
<text x="560" y="202">session_id　外のキー</text>
<text x="560" y="220">model_id　外のキー</text>
<text x="560" y="238">effort_id　外のキー</text>
<text x="560" y="256">sent_at</text>
</g>
<g data-table="models">
<rect x="440" y="320" width="150" height="66" rx="6" style="fill:var(--bg);stroke:var(--table-border-color);stroke-width:2"/>
<rect x="440" y="320" width="150" height="24" rx="6" style="fill:var(--table-header-bg);stroke:var(--table-border-color);stroke-width:2"/>
<text x="450" y="337" font-weight="bold">models</text>
<text x="450" y="362">id　主キー</text>
<text x="450" y="380">name</text>
</g>
<g data-table="efforts">
<rect x="605" y="320" width="150" height="66" rx="6" style="fill:var(--bg);stroke:var(--table-border-color);stroke-width:2"/>
<rect x="605" y="320" width="150" height="24" rx="6" style="fill:var(--table-header-bg);stroke:var(--table-border-color);stroke-width:2"/>
<text x="615" y="337" font-weight="bold">efforts</text>
<text x="615" y="362">id　主キー</text>
<text x="615" y="380">name</text>
</g>
<g data-table="usage">
<rect x="210" y="410" width="220" height="120" rx="6" style="fill:var(--bg);stroke:var(--table-border-color);stroke-width:2"/>
<rect x="210" y="410" width="220" height="24" rx="6" style="fill:var(--table-header-bg);stroke:var(--table-border-color);stroke-width:2"/>
<text x="220" y="427" font-weight="bold">usage（トークンの使用量）</text>
<text x="220" y="452">session_id　外のキー</text>
<text x="220" y="470">model_id・effort_id　外のキー</text>
<text x="220" y="488">id・from_at・to_at</text>
<text x="220" y="506">数・buckets（JSON）</text>
<text x="220" y="524">sent_at</text>
</g>
<g data-table="work">
<rect x="10" y="410" width="190" height="120" rx="6" style="fill:var(--bg);stroke:var(--table-border-color);stroke-width:2"/>
<rect x="10" y="410" width="190" height="24" rx="6" style="fill:var(--table-header-bg);stroke:var(--table-border-color);stroke-width:2"/>
<text x="20" y="427" font-weight="bold">work（仕事の出来事）</text>
<text x="20" y="452">session_id　外のキー</text>
<text x="20" y="470">id・kind・key</text>
<text x="20" y="488">occurred_at</text>
<text x="20" y="506">種類ごとの欄</text>
<text x="20" y="524">sent_at</text>
</g>
<g data-table="waits">
<rect x="10" y="560" width="190" height="102" rx="6" style="fill:var(--bg);stroke:var(--table-border-color);stroke-width:2"/>
<rect x="10" y="560" width="190" height="24" rx="6" style="fill:var(--table-header-bg);stroke:var(--table-border-color);stroke-width:2"/>
<text x="20" y="577" font-weight="bold">waits（待ち）</text>
<text x="20" y="602">session_id　外のキー</text>
<text x="20" y="620">id・n・kind・text・hand</text>
<text x="20" y="638">changed_at</text>
<text x="20" y="656">sent_at</text>
</g>
<g data-table="request_intervals">
<rect x="290" y="10" width="180" height="104" rx="6" style="fill:var(--bg);stroke:var(--table-border-color);stroke-width:2"/>
<rect x="290" y="10" width="180" height="24" rx="6" style="fill:var(--table-header-bg);stroke:var(--table-border-color);stroke-width:2"/>
<text x="298" y="27" font-weight="bold">request_intervals</text>
<text x="300" y="52">session_id　外のキー</text>
<text x="300" y="70">id・at・model・agent</text>
<text x="300" y="88">間隔・token・結果・額</text>
<text x="300" y="106">sent_at</text>
</g>
<g data-table="tool_events">
<rect x="520" y="410" width="230" height="120" rx="6" style="fill:var(--bg);stroke:var(--table-border-color);stroke-width:2"/>
<rect x="520" y="410" width="230" height="24" rx="6" style="fill:var(--table-header-bg);stroke:var(--table-border-color);stroke-width:2"/>
<text x="530" y="427" font-weight="bold">tool_events（道具の呼び）</text>
<text x="530" y="452">claude_session_id</text>
<text x="530" y="470">event_seq・at・kind</text>
<text x="530" y="488">tool・from_code・success</text>
<text x="530" y="506">model・query_source</text>
<text x="530" y="524">received_at</text>
</g>
</g>
</svg>
<figcaption>表と外のキー（矢印の先が指される表）。どの表もセッション（<code>sessions</code>）を指し、<code>settings</code> は <code>models</code> と <code>efforts</code> も、<code>usage</code> は <code>models</code> と <code>efforts</code> も指す（<code>work</code> と <code>request_intervals</code> と <code>waits</code> はセッションだけ）。<code>links</code> は起こした側（<code>from_session</code>）と起こされた側（<code>to_session</code>）の 2 本。<code>tool_events</code> だけは外のキーを持たない（会話の id <code>claude_session_id</code> を、読む時に <code>bindings</code> の <code>claude.session</code> で引いてセッションに当てる）。主な列だけを描き、列の全部は下の「列」の章。</figcaption>
</figure>

図の箱（`data-table`）と線（`data-fk`）は、`crates/server/migrations/` の `0001_init.sql`・`0002_usage.sql`・`0003_usage_costs.sql`・`0004_usage_names.sql`・`0005_work.sql`・`0006_cache_gaps.sql`・`0007_tool_events.sql`・`0008_request_intervals.sql`・`0009_sessions.sql`・`0010_session_cli_usage_effort.sql`・`0011_waits.sql`・`0012_usage_long.sql`・`0013_waits_ceo.sql`・`0014_session_external_key.sql` の表と外のキーに合わせて描いてある（0.4.x の server にあった、図と移行した DB を突き合わせる試験は、まだ `crates/server/tests/` に無い）。表や外のキーを替える移行を足したら、図も直す。

| 表 | 中身 | 外のキー・決まり |
|---|---|---|
| `sessions` | セッション。`id`（UUID v7・castlist が出す）・`issuer`・`kind`（`ai`・`human`）・`prefix`・`n`・`name`（`<prefix>.<n>`） | `unique(issuer, name)`・`unique(issuer, prefix, n)`。`n` は同じ出し手と接頭辞のセッションの数 ＋ 1（書く transaction の中で数える。数を持つ行は作らない） |
| `labels` | ラベル（`key`・`value`）。登録の時に 1 度だけ書く | `session_id → sessions(id)`・`unique(session_id, key)` |
| `bindings` | 付随する id（`issuer`・`type`・`value`・`is_key`） | `session_id → sessions(id)`。鍵（`is_key = 1`）は `(issuer, type, value)` で 1 つだけ（部分の unique 索引）。鍵でない物は、そのセッションの同じ種類の最新と違う時だけ足す |
| `links` | 線（`launched`・`continued`）。`id` は送り手の id、`body_hash` は本文の写し | `from_session`・`to_session → sessions(id)`。`launched` は `to_session` ごとに 1 つ（部分の unique 索引） |
| `events` | 出来事（10 の種類）。`detail` は JSON の物 | `session_id → sessions(id)`。`type` と `detail` は CHECK で見る |
| `models`・`efforts` | 名の一覧（master）。`id`・`name`・`first_seen_at`。`efforts` は移行で low・medium・high・xhigh・max を入れる | `name` は unique で、形を CHECK で見る |
| `settings` | model と effort（`requested`・`observed`）。`id` は送り手の id（登録の時の物は null） | `session_id → sessions(id)`・`model_id → models(id)`・`effort_id → efforts(id)` |
| `usage` | トークンの使用量（2.1.0 から）。1 行は、セッション 1 つ（Claude Code か Codex CLI の session）の、時計の 1 時間（UTC の時）の内の区間（長さは送り手が決める。roster は 10 分）の、同じ種類（model・`agent`・`speed`・`service_tier`・effort）の API リクエストのまとめ。`id` は送り手の id、`body_hash` は本文の写し | `session_id → sessions(id)`・`model_id → models(id)`。数は `CHECK` で 0 以上（`api_request_count` は 1 以上）。同じセッション・同じ時・同じ種類の行は 2 つ以上在りうる（unique にしない）。**読む側は、数を足し、`peak_total_input_tokens` は大きい方を取る** |
| `work` | 仕事の出来事（3.1.0 から）。1 行は、セッション 1 つの、課題（`key`）の上の出来事 1 つ（`review`・`done`・`merged`・`incident`）。`id` は送り手の id、`body_hash` は本文の写し | `session_id → sessions(id)`。種類・答え・先の種類・件の種類の字と、種類ごとの欄の決まり（要る欄・付けない欄）は `CHECK` で見る |
| `request_intervals` | リクエストの間隔と cache（3.2.0 から。4.0.0 で表の名を `cache_gaps` から替えた）。1 行は、セッション 1 つの、リクエスト 1 つの、前のリクエストからの間隔と、prompt cache に当たったか外れたか。`id` は送り手の id、`body_hash` は本文の写し。`model` は送られた字のまま（`models` の表は引かない） | `session_id → sessions(id)`。結果の字（`hit`・`miss`）・数が 0 以上・`after_compaction` の 0・1 は `CHECK` で見る |
| `waits` | メンバーの待ち（6.2.0 から。t-5f7p）。1 行は、セッション 1 つの、待ちの 1 つの替わり（今何をしているか・何を待っているかの短い字）。`n` はセッションごとの通し番号（送り手が採る）で、最後の待ちは `n` のいちばん大きい行。`id` は送り手の id、`body_hash` は本文の写し | `session_id → sessions(id)`・`unique(session_id, n)`。種類の字・字の長さ・`hand` の 0・1 は `CHECK` で見る |
| `tool_events` | 道具の呼びとリクエスト（3.2.0 から）。1 行は、Claude Code が OTLP で送った出来事 1 つ（`tool_result` は `kind = 'tool'`、`api_request` は `kind = 'request'`）。受け口（`POST /v1/logs`）が、許した属性だけを決まった形に直して残す。送り手の id・本文の写し・送り手の時刻は持たない | 外のキーは無い（セッションは、読む時に `claude_session_id` を結び付き `claude.session` で引く）。`unique(claude_session_id, at, event_seq, kind)`（同じ出来事は 1 行）。種類・名の形・決まった語と、種類ごとに在る列と無い列は `CHECK` で見る |

## 列

表ごとの列（`pragma table_xinfo` の順）。型は SQLite の宣言の型で、どの表も `strict` なので、宣言と違う型の値は入らない（`INTEGER` は整数、`TEXT` は字。真偽は `INTEGER` の 0・1）。NULL の欄の「不可」は `not null` か主キー。中身の形のうち「API が見る」とある物は、DB の `CHECK` でなく API が受ける時に確かめる。この表は `0001_init.sql`・`0002_usage.sql`・`0003_usage_costs.sql`・`0004_usage_names.sql`・`0005_work.sql`・`0006_cache_gaps.sql`・`0007_tool_events.sql`・`0008_request_intervals.sql`・`0009_sessions.sql`・`0010_session_cli_usage_effort.sql`・`0011_waits.sql`・`0012_usage_long.sql`・`0013_waits_ceo.sql`・`0014_session_external_key.sql` の列（列・型・NULL・既定）に合わせて書いてある（突き合わせる試験は、図と同じく、まだ無い）。

### `sessions`

| 列 | 型 | NULL | 既定 | 決まり・中身の形 |
|---|---|---|---|---|
| `seq` | `INTEGER` | 不可 |  | 主キー（`autoincrement`）。受けた順の番号。1 から増え、使った番号は 2 度使わない |
| `id` | `TEXT` | 不可 |  | `unique`。castlist が出す UUID v7（小文字の 16 進とハイフンの 36 字） |
| `issuer` | `TEXT` | 不可 |  | 出し手（今は `tpm`）。英小文字・数字・`.`・`-` で 64 字まで（API が見る） |
| `kind` | `TEXT` | 不可 |  | `CHECK(kind in ('ai', 'human'))` |
| `prefix` | `TEXT` | 不可 |  | 名の接頭辞。英小文字・数字・`-` で 32 字まで（API が見る） |
| `n` | `INTEGER` | 不可 |  | `CHECK(n >= 1)`。同じ出し手と接頭辞のセッションの数 ＋ 1 |
| `name` | `TEXT` | 不可 |  | `<prefix>.<n>`（例 `se.3`）。`unique(issuer, name)`・`unique(issuer, prefix, n)` |
| `sent_at` | `TEXT` | 不可 |  | 送り手の時刻（送り手が送る時に付けた、送り手の時計の時刻）。UTC の RFC 3339（秒の下は要る桁だけ。例 `2026-11-22T04:00:00.123Z`）。0.4.x から移した行は送られた字のまま（例 `2026-11-22T13:00:00.123+09:00`） |
| `received_at` | `TEXT` | 不可 |  | castlist が受けた時刻。UTC・ミリ秒まで・24 字（`2026-11-22T04:00:00.123Z`）。字の順が時刻の順 |
| `clock_skew` | `INTEGER` | 不可 |  | `CHECK(clock_skew in (0, 1))`。`sent_at` と `received_at` が 5 分より離れていれば 1 |
| `cli` | `TEXT` | 可 |  | `0010_session_cli_usage_effort.sql`（6.1.0 から）。セッションを動かす CLI の名（例 `claude`・`codex`）。`CHECK`: NULL か、英小文字・数字・`.`・`-` で 1〜64 字。登録で送られた時だけ、作る時に書く。NULL の行は、読む時に鍵の結び付きの種類から引く（`claude.session` は `claude`、`codex.session` は `codex`。`crates/server/src/db.rs` の `cli_sql!`）。行は書き替えない |
| `external_key` | `TEXT` | 可 |  | `0014_session_external_key.sql`（7.3.0 から。t-ga44）。外へ書く課題の名（roster が git の branch の頭・PR の題に書く、Jira の `ABC-12` か GitHub の `owner/repo#12`。名簿の Key のラベル `tpm.key` とは別）。`CHECK`: NULL か、英字・数字・`_`・`.`・`/`・`#`・`-` で 1〜100 字（Jira・GitHub の Key の形は API が見る）。登録で送られた時だけ、作る時に書く（送られたまま。大文字・小文字も替えない）。NULL の行は、答えに欄ごと無い。行は書き替えない |

### `bindings`

| 列 | 型 | NULL | 既定 | 決まり・中身の形 |
|---|---|---|---|---|
| `seq` | `INTEGER` | 不可 |  | 主キー（`autoincrement`）。受けた順の番号。1 から増え、使った番号は 2 度使わない |
| `session_id` | `TEXT` | 不可 |  | `sessions(id)` を指す外のキー |
| `issuer` | `TEXT` | 不可 |  | 出し手（今は `tpm`）。英小文字・数字・`.`・`-` で 64 字まで（API が見る） |
| `type` | `TEXT` | 不可 |  | 付随する id の種類（例 `claude.session`）。英小文字・数字・`.`・`-` で 64 字まで（API が見る） |
| `value` | `TEXT` | 不可 |  | 値。制御文字の無い 256 字まで（API が見る） |
| `is_key` | `INTEGER` | 不可 |  | `CHECK(is_key in (0, 1))`。1 は鍵（登録の初めの物）で、`(issuer, type, value)` で 1 つだけ |
| `sent_at` | `TEXT` | 不可 |  | 送り手の時刻（送り手が送る時に付けた、送り手の時計の時刻）。UTC の RFC 3339（秒の下は要る桁だけ。例 `2026-11-22T04:00:00.123Z`）。0.4.x から移した行は送られた字のまま（例 `2026-11-22T13:00:00.123+09:00`） |
| `received_at` | `TEXT` | 不可 |  | castlist が受けた時刻。UTC・ミリ秒まで・24 字（`2026-11-22T04:00:00.123Z`）。字の順が時刻の順 |

### `efforts`

| 列 | 型 | NULL | 既定 | 決まり・中身の形 |
|---|---|---|---|---|
| `id` | `INTEGER` | 不可 |  | 主キー（`autoincrement`）。`settings.effort_id` が指す |
| `name` | `TEXT` | 不可 |  | `unique`。`CHECK`: 1〜64 字で、英小文字・数字・`.`・`-` だけ |
| `first_seen_at` | `TEXT` | 不可 |  | 初めて来た時の `received_at`（UTC・ミリ秒まで・24 字）。移行が入れた effort は移行を当てた時刻 |

### `events`

| 列 | 型 | NULL | 既定 | 決まり・中身の形 |
|---|---|---|---|---|
| `seq` | `INTEGER` | 不可 |  | 主キー（`autoincrement`）。受けた順の番号。1 から増え、使った番号は 2 度使わない |
| `id` | `TEXT` | 不可 |  | `unique`。送り手が付ける id（英数字と記号で 128 字まで） |
| `session_id` | `TEXT` | 不可 |  | `sessions(id)` を指す外のキー |
| `type` | `TEXT` | 不可 |  | `CHECK`: `entered`・`reentered`・`forked`・`compacted`・`cleared`・`exited`・`closed`・`reported_in`・`model_unreadable`・`retracted` のどれか |
| `detail` | `TEXT` | 不可 | `'{}'` | `CHECK`: JSON の物（`json_valid` で、`json_type` が `object`） |
| `sent_at` | `TEXT` | 不可 |  | 送り手の時刻（送り手が送る時に付けた、送り手の時計の時刻）。UTC の RFC 3339（秒の下は要る桁だけ。例 `2026-11-22T04:00:00.123Z`）。0.4.x から移した行は送られた字のまま（例 `2026-11-22T13:00:00.123+09:00`） |
| `received_at` | `TEXT` | 不可 |  | castlist が受けた時刻。UTC・ミリ秒まで・24 字（`2026-11-22T04:00:00.123Z`）。字の順が時刻の順 |
| `clock_skew` | `INTEGER` | 不可 |  | `CHECK(clock_skew in (0, 1))`。`sent_at` と `received_at` が 5 分より離れていれば 1 |
| `body_hash` | `TEXT` | 不可 |  | 本文の写し（SHA-256 の 16 進・64 字）。同じ `id` で違う本文なら 409 |

### `labels`

| 列 | 型 | NULL | 既定 | 決まり・中身の形 |
|---|---|---|---|---|
| `seq` | `INTEGER` | 不可 |  | 主キー（`autoincrement`）。受けた順の番号。1 から増え、使った番号は 2 度使わない |
| `session_id` | `TEXT` | 不可 |  | `sessions(id)` を指す外のキー |
| `key` | `TEXT` | 不可 |  | 鍵。英小文字・数字・`.`・`-` で 64 字まで（API が見る）。`unique(session_id, key)` |
| `value` | `TEXT` | 不可 |  | 値。制御文字の無い 256 字まで（API が見る） |
| `received_at` | `TEXT` | 不可 |  | castlist が受けた時刻。UTC・ミリ秒まで・24 字（`2026-11-22T04:00:00.123Z`）。字の順が時刻の順 |

### `links`

| 列 | 型 | NULL | 既定 | 決まり・中身の形 |
|---|---|---|---|---|
| `seq` | `INTEGER` | 不可 |  | 主キー（`autoincrement`）。受けた順の番号。1 から増え、使った番号は 2 度使わない |
| `id` | `TEXT` | 不可 |  | `unique`。送り手が付ける id（英数字と記号で 128 字まで） |
| `type` | `TEXT` | 不可 |  | `CHECK(type in ('launched', 'continued'))` |
| `from_session` | `TEXT` | 不可 |  | `sessions(id)` を指す外のキー（起こした・引き継がせたセッション） |
| `to_session` | `TEXT` | 不可 |  | `sessions(id)` を指す外のキー（起こされた・引き継いだセッション） |
| `sent_at` | `TEXT` | 不可 |  | 送り手の時刻（送り手が送る時に付けた、送り手の時計の時刻）。UTC の RFC 3339（秒の下は要る桁だけ。例 `2026-11-22T04:00:00.123Z`）。0.4.x から移した行は送られた字のまま（例 `2026-11-22T13:00:00.123+09:00`） |
| `received_at` | `TEXT` | 不可 |  | castlist が受けた時刻。UTC・ミリ秒まで・24 字（`2026-11-22T04:00:00.123Z`）。字の順が時刻の順 |
| `clock_skew` | `INTEGER` | 不可 |  | `CHECK(clock_skew in (0, 1))`。`sent_at` と `received_at` が 5 分より離れていれば 1 |
| `body_hash` | `TEXT` | 不可 |  | 本文の写し（SHA-256 の 16 進・64 字）。同じ `id` で違う本文なら 409 |

### `models`

| 列 | 型 | NULL | 既定 | 決まり・中身の形 |
|---|---|---|---|---|
| `id` | `INTEGER` | 不可 |  | 主キー（`autoincrement`）。`settings.model_id`・`usage.model_id` が指す |
| `name` | `TEXT` | 不可 |  | `unique`。`CHECK`: 1〜64 字で、英小文字・数字・`.`・`-` だけ |
| `first_seen_at` | `TEXT` | 不可 |  | 初めて来た時の `received_at`（UTC・ミリ秒まで・24 字） |

### `settings`

| 列 | 型 | NULL | 既定 | 決まり・中身の形 |
|---|---|---|---|---|
| `seq` | `INTEGER` | 不可 |  | 主キー（`autoincrement`）。受けた順の番号。1 から増え、使った番号は 2 度使わない |
| `id` | `TEXT` | 可 |  | `unique`。送り手が付ける id（英数字と記号で 128 字まで）。登録の時に頼んだ物（`requested`）には無い |
| `session_id` | `TEXT` | 不可 |  | `sessions(id)` を指す外のキー |
| `model_id` | `INTEGER` | 不可 |  | `models(id)` を指す外のキー |
| `effort_id` | `INTEGER` | 不可 |  | `efforts(id)` を指す外のキー |
| `source` | `TEXT` | 不可 |  | `CHECK(source in ('requested', 'observed'))` |
| `sent_at` | `TEXT` | 不可 |  | 送り手の時刻（送り手が送る時に付けた、送り手の時計の時刻）。UTC の RFC 3339（秒の下は要る桁だけ。例 `2026-11-22T04:00:00.123Z`）。0.4.x から移した行は送られた字のまま（例 `2026-11-22T13:00:00.123+09:00`） |
| `received_at` | `TEXT` | 不可 |  | castlist が受けた時刻。UTC・ミリ秒まで・24 字（`2026-11-22T04:00:00.123Z`）。字の順が時刻の順 |
| `clock_skew` | `INTEGER` | 不可 |  | `CHECK(clock_skew in (0, 1))`。`sent_at` と `received_at` が 5 分より離れていれば 1 |
| `body_hash` | `TEXT` | 可 |  | 本文の写し（SHA-256 の 16 進・64 字）。`id` のある物だけ |

### `usage`

`0002_usage.sql`（2.1.0 から）。額の内訳の 5 列（`…_cost_micro_usd`）は `0003_usage_costs.sql` が足す（列を足すだけ。前の行は NULL のまま）。`0004_usage_names.sql`（3.0.0 から。t-m4kv）が、列 `turns`・`max_context` を `api_request_count`・`peak_total_input_tokens` にし、`buckets` の JSON の鍵 `turns` を `apiRequestCount` にする（前の行を書き替えるため、足すだけの trigger `usage_no_update` を 1 度外して付け直す。本文の写し `body_hash` は書き替えない。当てた後は 2.5.0 までの image で開けない）。同じセッション・同じ時（UTC の年月日と時）・同じ種類（`model_id`・`agent`・`speed`・`service_tier`）の行は、2 つ以上在りうる（送り手が、増えた分を新しい行で送る）。**読む側は、数（`api_request_count`・`…_tokens`・`web_…_requests`・`cost_micro_usd`・`buckets` の段ごとの数）を足し、`peak_total_input_tokens` は大きい方を取る。**

| 列 | 型 | NULL | 既定 | 決まり・中身の形 |
|---|---|---|---|---|
| `seq` | `INTEGER` | 不可 |  | 主キー（`autoincrement`）。受けた順の番号。1 から増え、使った番号は 2 度使わない |
| `id` | `TEXT` | 不可 |  | `unique`。送り手が付ける id（英数字と記号で 128 字まで） |
| `session_id` | `TEXT` | 不可 |  | `sessions(id)` を指す外のキー |
| `model_id` | `INTEGER` | 不可 |  | `models(id)` を指す外のキー |
| `agent` | `TEXT` | 可 |  | subagent の agent type。main の API リクエストなら NULL。`CHECK`: NULL か、1 字以上（制御文字の無い 256 字までは API が見る） |
| `speed` | `TEXT` | 不可 |  | 速さの種類の名（例 `standard`）。`CHECK`: 1 字以上（制御文字の無い 256 字までは API が見る） |
| `service_tier` | `TEXT` | 不可 |  | service tier の名（例 `standard`）。`CHECK`: 1 字以上（制御文字の無い 256 字までは API が見る） |
| `from_at` | `TEXT` | 不可 |  | 区間の初めの API リクエストの時刻（送り手の時計）。`received_at` と同じ形（UTC・ミリ秒まで・24 字。字の順が時刻の順） |
| `to_at` | `TEXT` | 不可 |  | 区間の終わりの API リクエストの時刻。形は `from_at` と同じ。`from_at` より前でなく、同じ UTC の時（初めの 13 字が同じ）の内（API が見る）。読む口の窓（`from ≤ to_at < to`）は、この列で切る |
| `api_request_count` | `INTEGER` | 不可 |  | `CHECK(api_request_count >= 1)`。API リクエストの数（API の `apiRequestCount`。3.0.0 の移行 0004 より前の名は `turns`） |
| `input_tokens` | `INTEGER` | 不可 |  | `CHECK(input_tokens >= 0)` |
| `output_tokens` | `INTEGER` | 不可 |  | `CHECK(output_tokens >= 0)` |
| `cache_read_tokens` | `INTEGER` | 不可 |  | `CHECK(cache_read_tokens >= 0)` |
| `cache_write_5m_tokens` | `INTEGER` | 不可 |  | `CHECK(cache_write_5m_tokens >= 0)`。5 分の cache に書いたトークンの数 |
| `cache_write_1h_tokens` | `INTEGER` | 不可 |  | `CHECK(cache_write_1h_tokens >= 0)`。1 時間の cache に書いたトークンの数 |
| `web_search_requests` | `INTEGER` | 不可 |  | `CHECK(web_search_requests >= 0)`。web の検索の回数 |
| `web_fetch_requests` | `INTEGER` | 不可 |  | `CHECK(web_fetch_requests >= 0)`。web の取得の回数 |
| `cost_micro_usd` | `INTEGER` | 不可 |  | `CHECK(cost_micro_usd >= 0)`。額（100 万分の 1 ドル） |
| `peak_total_input_tokens` | `INTEGER` | 不可 |  | `CHECK(peak_total_input_tokens >= 0)`。区間で最大の total input tokens（API の `peakTotalInputTokens`。移行 0004 より前の名は `max_context`） |
| `buckets` | `TEXT` | 不可 |  | `CHECK`: JSON の配列（`json_valid` で、`json_type` が `array`）。total input tokens の段ごとの数を、`[{"apiRequestCount":1,"bucket":1,"costMicroUsd":50000}]` の形で `bucket` の順に（鍵は字の順。移行 0004 より前の鍵は `turns`）。`bucket` は 0〜40（n 段は n×25,000 以上 (n+1)×25,000 未満のトークン。40 は 1,000,000 以上）で、同じ段は 1 度だけ、`apiRequestCount`・`costMicroUsd` の和は行の `api_request_count`・`cost_micro_usd` と合う（API が見る） |
| `sent_at` | `TEXT` | 不可 |  | 送り手の時刻（送り手が送る時に付けた、送り手の時計の時刻）。UTC の RFC 3339（秒の下は要る桁だけ。例 `2026-11-22T04:00:00.123Z`） |
| `received_at` | `TEXT` | 不可 |  | castlist が受けた時刻。UTC・ミリ秒まで・24 字（`2026-11-22T04:00:00.123Z`）。字の順が時刻の順 |
| `clock_skew` | `INTEGER` | 不可 |  | `CHECK(clock_skew in (0, 1))`。`sent_at` と `received_at` が 5 分より離れていれば 1 |
| `body_hash` | `TEXT` | 不可 |  | 本文の写し（SHA-256 の 16 進・64 字）。同じ `id` で違う本文なら 409 |
| `input_cost_micro_usd` | `INTEGER` | 可 |  | `CHECK(input_cost_micro_usd >= 0)`。額の内訳の 1 つ（input のトークンの額。100 万分の 1 ドル）。額の内訳の 5 列は、みな在るか、みな NULL で、在れば和が `cost_micro_usd` と合う（API が見る）。送り手が内訳を送らなかった行と、`0003_usage_costs.sql` の前に受けた行は NULL |
| `output_cost_micro_usd` | `INTEGER` | 可 |  | `CHECK(output_cost_micro_usd >= 0)`。output のトークンの額 |
| `cache_read_cost_micro_usd` | `INTEGER` | 可 |  | `CHECK(cache_read_cost_micro_usd >= 0)`。cache から読んだトークンの額 |
| `cache_write_5m_cost_micro_usd` | `INTEGER` | 可 |  | `CHECK(cache_write_5m_cost_micro_usd >= 0)`。5 分の cache に書いたトークンの額 |
| `cache_write_1h_cost_micro_usd` | `INTEGER` | 可 |  | `CHECK(cache_write_1h_cost_micro_usd >= 0)`。1 時間の cache に書いたトークンの額 |
| `effort_id` | `INTEGER` | 可 |  | `0010_session_cli_usage_effort.sql`（6.1.0 から）。`efforts(id)` を指す外のキー。送り手が effort を送らなかった行と、0010 の前に受けた行は NULL |
| `long_request_count` | `INTEGER` | 可 |  | `0012_usage_long.sql`（6.4.0 から。t-6pqc）。`CHECK`: NULL か、0 以上で `api_request_count` 以下。長い入力の割増の値段で数えた API リクエストの数（送り手の値段の表で数えた物）。`long_extra_cost_micro_usd` と、2 つとも在るか、2 つとも NULL（API が見る）。送り手が送らなかった行と、0012 の前に受けた行は NULL |
| `long_extra_cost_micro_usd` | `INTEGER` | 可 |  | `0012_usage_long.sql`（6.4.0 から）。`CHECK`: NULL か、0 以上で `cost_micro_usd` 以下。割増で余分になった額（100 万分の 1 ドル）。`long_request_count` が 0 なら 0（API が見る） |
| `long_threshold_tokens` | `INTEGER` | 可 |  | `0012_usage_long.sql`（6.4.0 から）。`CHECK`: NULL か 1 以上。その行の model の割増の境（total input tokens）。境の無い model の行は NULL。`long_request_count` が在る時だけ在り、`long_request_count` が 1 以上なら要る（API が見る） |

### `work`

`0005_work.sql`（3.1.0 から。t-ytmq）。1 行は、セッション 1 つの、課題（`key`）の上の仕事の出来事 1 つ。種類（`kind`）ごとに付ける列が決まっていて、表の `CHECK` も見る: `verdict` は `review` に要り、ほかでは NULL。`round`・`light` は `review` だけ。`target` は `review`・`merged` だけ。`target_kind` は `target` と一緒にだけ。`incident_type` は `incident` に要り、ほかでは NULL。`tags` は `incident` だけ。

| 列 | 型 | NULL | 既定 | 決まり・中身の形 |
|---|---|---|---|---|
| `seq` | `INTEGER` | 不可 |  | 主キー（`autoincrement`）。受けた順の番号 |
| `id` | `TEXT` | 不可 |  | `unique`。送り手が付ける id（英数字と記号で 128 字まで） |
| `issuer` | `TEXT` | 不可 |  | 出し手（`by` を引いた出し手）。`CHECK`: 1 字以上（名の形は API が見る） |
| `session_id` | `TEXT` | 不可 |  | `sessions(id)` を指す外のキー |
| `kind` | `TEXT` | 不可 |  | `CHECK`: `review`・`done`・`merged`・`incident` のどれか |
| `occurred_at` | `TEXT` | 不可 |  | 出来事の起きた時刻（送り手の時計）。`received_at` と同じ形（UTC・ミリ秒まで・24 字。字の順が時刻の順）。`received_at` から 5 分より後でない（API が見る）。読む口の窓（`from ≤ occurred_at < to`）は、この列で切る |
| `key` | `TEXT` | 不可 |  | 課題の Key。`CHECK`: 1 字以上（制御文字の無い 256 字までは API が見る） |
| `verdict` | `TEXT` | 可 |  | レビューの答え。`CHECK`: NULL か、`approve`・`concerns`・`reject`・`not-assessed` のどれか |
| `round` | `INTEGER` | 可 |  | 何回目のレビューか。`CHECK`: NULL か、1 以上 |
| `light` | `INTEGER` | 可 |  | 軽いレビューか（真偽）。`CHECK`: NULL か、0・1 |
| `target` | `TEXT` | 可 |  | 出来事の先の URL。`CHECK`: NULL か、1 字以上 |
| `target_kind` | `TEXT` | 可 |  | `target` の種類。`CHECK`: NULL か、`page`・`pr` |
| `incident_type` | `TEXT` | 可 |  | 件の種類。`CHECK`: NULL か、`reliability`・`safety`・`efficiency` |
| `tags` | `TEXT` | 可 |  | 件の印。`CHECK`: NULL か、JSON の配列（`json_valid` で、`json_type` が `array`）。字の配列を送られた並びで（`["guard","ci"]`。1〜32 個で、どれも 1 字以上は API が見る） |
| `sent_at` | `TEXT` | 不可 |  | 送り手の時刻。UTC の RFC 3339（秒の下は要る桁だけ） |
| `received_at` | `TEXT` | 不可 |  | castlist が受けた時刻。UTC・ミリ秒まで・24 字 |
| `clock_skew` | `INTEGER` | 不可 |  | `CHECK(clock_skew in (0, 1))`。`sent_at` と `received_at` が 5 分より離れていれば 1 |
| `body_hash` | `TEXT` | 不可 |  | 本文の写し（SHA-256 の 16 進・64 字）。同じ `id` で違う本文なら 409 |

### `waits`

`0011_waits.sql`（6.2.0 から。t-5f7p）。`0013_waits_ceo.sql`（6.5.0 から。t-pdu8）が、種類の `CHECK` に `ceo` を足すため作り直した（列・行・索引・trigger は同じ）。1 行は、セッション 1 つの、待ちの 1 つの替わり（roster の `roster wait` などが替える、今何をしているか・何を待っているかの短い字）。読むのは一覧（`ListSessions`）に `include=wait` を付けた時だけで、セッションごとに `n` のいちばん大きい行を返す（受けた順の `seq` ではないので、送り直しで古い待ちが後から届いても前に戻らない）。

| 列 | 型 | NULL | 既定 | 決まり・中身の形 |
|---|---|---|---|---|
| `seq` | `INTEGER` | 不可 |  | 主キー（`autoincrement`）。受けた順の番号 |
| `id` | `TEXT` | 不可 |  | `unique`。送り手が付ける id（英数字と記号で 128 字まで。roster は待ちを替える時に作る UUID） |
| `issuer` | `TEXT` | 不可 |  | 出し手（`by` を引いた出し手）。`CHECK`: 1 字以上（名の形は API が見る） |
| `session_id` | `TEXT` | 不可 |  | `sessions(id)` を指す外のキー |
| `n` | `INTEGER` | 不可 |  | セッションごとの待ちの通し番号（送り手が採る）。`CHECK`: 1 以上。`unique(session_id, n)`（同じ番号が別の id で来れば 409） |
| `kind` | `TEXT` | 不可 |  | `CHECK`: `work`・`pm`・`ceo`・`tpm`・`review`・`lead`・`other` のどれか（`ceo` は 6.5.0 から。`pm` はその前の名で、行の字は替えない） |
| `text` | `TEXT` | 可 |  | 待ちの字。`CHECK`: NULL か、1〜256 字（制御文字の無いことは API が見る）。種類だけの待ちは NULL |
| `hand` | `INTEGER` | 不可 |  | HUMAN の手を待っているか（真偽）。`CHECK`: 0・1 |
| `changed_at` | `TEXT` | 不可 |  | 送り手が待ちを替えた時刻（送り手の時計）。`received_at` と同じ形（UTC・ミリ秒まで・24 字）。先の時刻も受ける。`received_at` から 5 分より後なら、読む時に `skewed` を立てる |
| `sent_at` | `TEXT` | 不可 |  | 送り手の時刻。UTC の RFC 3339（秒の下は要る桁だけ） |
| `received_at` | `TEXT` | 不可 |  | castlist が受けた時刻。UTC・ミリ秒まで・24 字 |
| `clock_skew` | `INTEGER` | 不可 |  | `CHECK(clock_skew in (0, 1))`。`sent_at` と `received_at` が 5 分より離れていれば 1（送り直しの遅れも入る） |
| `body_hash` | `TEXT` | 不可 |  | 本文の写し（SHA-256 の 16 進・64 字）。同じ `id` で違う本文なら 409 |

### `request_intervals`

`0006_cache_gaps.sql`（3.2.0 から。AI-75）で `cache_gaps` として作り、`0008_request_intervals.sql`（4.0.0 から。t-wbzy）で表の名を `request_intervals`・列 `gap_ms` を `interval_ms` に替え、索引と足すだけの trigger を新しい名で作り直した（行と `body_hash` はそのまま）。1 行は、セッション 1 つの、リクエスト 1 つの、前のリクエストからの間隔と、prompt cache に当たったか外れたか。時刻の列は `received_at` のほかに、リクエストの時刻の `at` を持つ（`tool_events` も `at` を持つ）。

| 列 | 型 | NULL | 既定 | 決まり・中身の形 |
|---|---|---|---|---|
| `seq` | `INTEGER` | 不可 |  | 主キー（`autoincrement`）。受けた順の番号 |
| `id` | `TEXT` | 不可 |  | `unique`。送り手が付ける id（英数字と記号で 128 字まで） |
| `issuer` | `TEXT` | 不可 |  | 出し手（`by` を引いた出し手）。`CHECK`: 1 字以上（名の形は API が見る） |
| `session_id` | `TEXT` | 不可 |  | `sessions(id)` を指す外のキー |
| `at` | `TEXT` | 不可 |  | リクエストの時刻（送り手の時計）。`received_at` と同じ形（UTC・ミリ秒まで・24 字。字の順が時刻の順）。`received_at` から 5 分より後でない（API が見る）。読む口の窓（`from ≤ at < to`）は、この列で切る |
| `model` | `TEXT` | 不可 |  | model の名（送られた字のまま）。`CHECK`: 1 字以上 |
| `agent` | `TEXT` | 可 |  | subagent の種類の名。本会話は NULL。`CHECK`: NULL か、1 字以上 |
| `interval_ms` | `INTEGER` | 不可 |  | 前のリクエストからの間隔（ミリ秒）。`CHECK`: 0 以上 |
| `context_tokens` | `INTEGER` | 不可 |  | 文脈の大きさ: 同じ model の 1 つ前のリクエストが cache から読んだ token と書いた token（5 分・1 時間）の和。`CHECK`: 0 以上 |
| `cache_read_tokens` | `INTEGER` | 不可 |  | cache から読んだ token の数。`CHECK`: 0 以上 |
| `cache_write_5m_tokens` | `INTEGER` | 不可 |  | 5 分の cache に書いた token の数。`CHECK`: 0 以上 |
| `cache_write_1h_tokens` | `INTEGER` | 不可 |  | 1 時間の cache に書いた token の数。`CHECK`: 0 以上 |
| `result` | `TEXT` | 不可 |  | `CHECK`: `hit`（cache を読めた）・`miss`（書き直した）のどちらか |
| `after_compaction` | `INTEGER` | 不可 |  | 圧縮の直後のリクエストか（真偽）。`CHECK`: 0・1 |
| `write_cost_micro_usd` | `INTEGER` | 不可 |  | cache を書いた額（100 万分の 1 USD）。`CHECK`: 0 以上 |
| `sent_at` | `TEXT` | 不可 |  | 送り手の時刻。UTC の RFC 3339（秒の下は要る桁だけ） |
| `received_at` | `TEXT` | 不可 |  | castlist が受けた時刻。UTC・ミリ秒まで・24 字 |
| `clock_skew` | `INTEGER` | 不可 |  | `CHECK(clock_skew in (0, 1))`。`sent_at` と `received_at` が 5 分より離れていれば 1 |
| `body_hash` | `TEXT` | 不可 |  | 本文の写し（SHA-256 の 16 進・64 字。鍵は前の名の `gapMs` で組む。[API](api.md) の「データ」）。同じ `id` で違う本文なら 409 |

### `tool_events`

`0007_tool_events.sql`（3.2.0 から。AI-60）。1 行は、Claude Code が OTLP で送った出来事 1 つ（道具の呼びかリクエスト）。受け口（`POST /v1/logs`）が許した属性だけを、決まった形に直して残す（会話の中身・命令・path・アカウント・id は残さない）。ほかの表と違い、外のキー・送り手の id（`id`）・送り手の時刻（`sent_at`・`clock_skew`）・本文の写し（`body_hash`）を持たない。同じ出来事は `unique(claude_session_id, at, event_seq, kind)` で見分け、2 度来ても 1 行にする（`insert … on conflict do nothing`）。

| 列 | 型 | NULL | 既定 | 決まり・中身の形 |
|---|---|---|---|---|
| `seq` | `INTEGER` | 不可 |  | 主キー（`autoincrement`）。受けた順の番号 |
| `claude_session_id` | `TEXT` | 不可 |  | 会話の id（Claude Code の `session.id`）。5.0.0 の移行 0009 より前の名は `session_id`。`CHECK`: 英数字と `-` の 1〜128 字。読む時に、結び付き `claude.session` の鍵でこの値を初めに持ったセッションに当てる |
| `event_seq` | `INTEGER` | 不可 |  | 送り手の process の中の通し番号（`event.sequence`）。`CHECK`: 0 以上 |
| `at` | `TEXT` | 不可 |  | 出来事の時刻（送り手の時計）。`received_at` と同じ形（UTC・ミリ秒まで・24 字）。`CHECK`: 24 字。`received_at` から 5 分より後でない（受け口が見る）。frame の口の窓（`from ≤ at < to`）は、この列で切る |
| `kind` | `TEXT` | 不可 |  | `CHECK`: `tool`（道具の呼び）・`request`（リクエスト）のどちらか |
| `tool` | `TEXT` | 可 |  | 道具の名。`mcp__` で始まる物は `mcp`、形に合わない物は `other`。`CHECK`: NULL か、英数字と `_` の 1〜64 字 |
| `from_code` | `INTEGER` | 可 |  | JavaScript の中の呼びか（呼びの id の頭が `repl_` か `toolu_cc_`。id は残さない）。`CHECK`: NULL か 0・1 |
| `success` | `INTEGER` | 可 |  | 呼びが出来たか。`CHECK`: NULL か 0・1 |
| `duration_ms` | `INTEGER` | 可 |  | 長さ（ミリ秒）。どちらの種類にも在りうる。`CHECK`: NULL か 0 以上 |
| `input_bytes` | `INTEGER` | 可 |  | 道具の入りの大きさ（byte）。`CHECK`: NULL か 0 以上 |
| `result_bytes` | `INTEGER` | 可 |  | 道具の結果の大きさ（byte）。`CHECK`: NULL か 0 以上 |
| `model` | `TEXT` | 可 |  | model の名（形に合わない物は `other`。`models` の表は引かない）。`CHECK`: NULL か、英数字と `.`・`_`・`-`・`[`・`]` の 1〜64 字 |
| `query_source` | `TEXT` | 可 |  | リクエストの出どころ。`CHECK`: NULL か `main`・`subagent`・`compact`・`auxiliary`・`other` |
| `effort` | `TEXT` | 可 |  | `CHECK`: NULL か `low`・`medium`・`high`・`xhigh`・`max`・`other`（`efforts` の表は引かない） |
| `speed` | `TEXT` | 可 |  | `CHECK`: NULL か `normal`・`fast`・`other` |
| `received_at` | `TEXT` | 不可 |  | castlist が受けた時刻。UTC・ミリ秒まで・24 字 |

種類ごとの決まり（`CHECK`）: `tool` の行は `tool`・`from_code`・`success` が在り、`model`・`query_source`・`effort`・`speed` が無い。`request` の行は `model`・`query_source` が在り、`tool`・`from_code`・`success`・`input_bytes`・`result_bytes` が無い（`effort`・`speed` は無くてもよい）。

## view

どれも、セッション 1 つごとの「`order by seq desc limit 1`」の副問い合わせで書く（索引で引けるように）。

| view | 中身 |
|---|---|
| `session_state` | セッションごとに、状態（稼働中・停止）を替える出来事（`entered`・`reentered`・`forked`・`cleared`・`exited`・`closed`）の最新の種類（`presence`）と、稼働中か（`present`。初めの 3 つなら 1）・初めの `entered` の `received_at`（`entered_at`）・最後の退場の `received_at`（`exited_at`） |
| `session_current_settings` | セッションごとの settings の最新を、model と effort の名で |
| `session_current_bindings` | セッションと種類ごとの、付随する id の最新 |

## 索引

`events(session_id, type, seq)`・`events(type, received_at)`・`settings(session_id, seq)`・`settings(model_id, received_at)`・`settings(effort_id, received_at)`・`bindings(session_id, type, seq)`・`bindings(type, value, received_at)`・`links(to_session, type)`・`links(from_session, type, seq)`・`labels(key, value, session_id)`・`sessions(received_at, id)`。

監査の検索のための索引（0.4.x の `0002_search.sql` の物。`0001_init.sql` の後ろの方）:

| 索引 | 使う所 |
|---|---|
| `sessions(clock_skew)`・`events(clock_skew)`・`settings(clock_skew)` | `skewed=true`（時刻ずれのある行を持つセッション・出来事・model と effort）。後ろに seq が付くので、受けた順にも引ける |
| `events(received_at)`・`settings(received_at)` | `from`・`to` の窓だけで引く出来事と model と effort（「T から後に起きた物」） |

トークンの使用量（`0002_usage.sql`）:

| 索引 | 使う所 |
|---|---|
| `usage(to_at)` | 読む口（`ListUsage`）の窓（`from ≤ to_at < to`）。ラベルで絞る時も、この索引で窓の中の行だけを読む（表は増え続けるが、窓は 31 日まで） |
| `usage(session_id, seq)` | セッションを名指した時（`sessionId`）。そのセッションの行を、受けた順に |

使用量の frame の列 `agent` の値の解説に足す名の agent（`<種類>:<名>`。`USAGE_FRAME_NAMED_AGENTS`）だけは、索引を使わず表を端から読む（窓に依らない名の集まりが要るため。7.2.0 から）。読むのは process が起きた後の初めの 1 度だけで、後は `PutUsage` が足した行の名を memory に足す（`Db::named_agents`）。この SQL は `LOOKUPS` に入れていない（下の試験は見ない）。

仕事の出来事（`0005_work.sql`）:

| 索引 | 使う所 |
|---|---|
| `work(occurred_at)` | 読む口（`ListWork`）の窓（`from ≤ occurred_at < to`）。ラベル・種類で絞る時も、この索引で窓の中の行だけを読む（窓は 31 日まで） |
| `work(session_id, seq)` | セッションを名指した時（`sessionId`）。そのセッションの行を、受けた順に |

リクエストの間隔と cache（`0006_cache_gaps.sql`。4.0.0 の `0008_request_intervals.sql` で名を替えた）:

| 索引 | 使う所 |
|---|---|
| `request_intervals(at)` | frame の口（`GetRequestIntervalFrame`）の窓（`from ≤ at < to`）。新しい順に、frame に入りうる行の数まで読む（窓は 31 日まで） |
| `request_intervals(session_id, seq)` | セッションごとの行を、受けた順に（ほかの表の `(session_id, seq)` と同じ。3.2.0 の読む口は使わない） |

道具の呼び（`0007_tool_events.sql`）:

| 索引 | 使う所 |
|---|---|
| `tool_events(at)` | frame の口（`GetToolUseFrame`）の窓（`from ≤ at < to`）。窓の中の行だけを読み、セッション × 1 時間に束ねる（窓は 31 日まで）。会話の id からセッションを引くのは `bindings(type, value, received_at)` |
| `tool_events(claude_session_id, at, event_seq, kind)` | `unique` の自動の索引（`sqlite_autoindex_tool_events_1`）。受け口が、同じ出来事を 2 度足さないために使う。頭の `(claude_session_id, at)` は、会話ごとに時刻で引く索引も兼ねる |

待ち（`0011_waits.sql`。`0013_waits_ceo.sql` が同じ名で付け直す）:

| 索引 | 使う所 |
|---|---|
| `waits(session_id, n)` | `unique` の自動の索引（`sqlite_autoindex_waits_2`）。同じセッションの同じ番号を 2 度足さないためと、一覧のページのセッションごとに、`n` のいちばん大きい待ちを引くため。最後に道具を呼んだ時刻（`lastActiveAt`）は、`bindings(session_id, type, seq)` で鍵の `claude.session` を引き、`tool_events(claude_session_id, at, event_seq, kind)` で引く |

ほかの検索の条件は、上の索引で引く: ラベル（`labels(key, value, session_id)`）・時刻での付随する id（`bindings(type, value, received_at)`）・稼働した期間の窓（`events(type, received_at)`）・セッションごとの最初の登場と最後の退場（`events(session_id, type, seq)`）・起動したセッションと線の上下（`links(from_session, type, seq)`・`links(to_session, type)`）・model と effort の名（`settings(model_id, received_at)`・`settings(effort_id, received_at)`）・その時の model と effort（`settings(session_id, seq)`）。

引き当てと見る SQL（`crates/server/src/db.rs` の `LOOKUPS`）と、図の SQL（`crates/server/src/graph.rs` の `LOOKUPS`）と、検索の SQL（`crates/server/src/search.rs` の `plans()`。条件ごとと、全部を重ねた物）は、試験が `EXPLAIN QUERY PLAN` で、大きな表を端から読まないことを見る（`crates/server/tests/` の `db.rs`・`graph.rs`・`search_sessions.rs`・`search_rows.rs`・`usage.rs`・`work.rs`・`request_intervals.rs`・`tool_events.rs`・`waits.rs`）。

## バックアップ

`GET /api/backup` は、重い読みの接続で `VACUUM INTO` を流し、DB の隣の一時の file に揃ったバックアップを作って返す（書く接続も、軽い読みの接続も塞がない）。
