# castlist

AI と人の「アクター」の台帳のサーバー。

- Claude Code の session 1 つ（起動 1 回）を、1 つのアクターとする。`/clear` と fork で新しいアクターに替わり、resume では同じアクターが続く。人（Product Manager）も 1 つのアクター。
- 本当の id と名は castlist だけが出す。Claude Code の session の id や cmux の workspace は、それに「付随する id」。
- 登場・退場と、誰が誰を起動したかを、足すだけの記録（書き替えも消しもしない）で残す。
- 図（タイムライン・相関図）の元の値と、監査のための検索を、API で返す。

v3.2.0 を出した（image は `ghcr.io/uraitakahito/castlist:v3.2.0`。prompt の cache（取り置き）の間の操作 `PutCacheGap`・`GetCacheGapFrame`（hexascope の frame で返す）と表 `cache_gaps`、Claude Code の計測の出来事の受け口 `POST /v1/logs` と道具の呼びの操作 `GetToolUseFrame`（hexascope の frame で返す）と表 `tool_events` を足した版。DB の移行 0006 と 0007 で表を足した（当てた後は 3.1.0 の image へ同じ volume で戻せない）。前からある操作と欄は変えていない）。**2.0.0 から、castlist は画面を持たない。**アクターの一覧・プロフィール・タイムライン・相関図は、この API を通して [callboard](https://uraitakahito.github.io/callboard/) が出す（前の画面の URL `http://127.0.0.1:8802/…` は 404）。

API とデータに出る語（total input tokens など）の意味は [用語集](glossary.md)。

## 守り

- host（castlist を動かす機械）の外からは届かない（`127.0.0.1` だけに出す）。`Host` が `127.0.0.1`・`localhost` でない要求と、`Origin` の付いた書く要求は 403（browser で開いたほかのページからの読み書きを断る物。同じ network の container からは届く。[動かす](run.md) の「同じ network の container からは届く」）。
- 画面（HTML）の答えは無い（2.0.0 から）。どの答えにも、型の推し量りを止める印（`X-Content-Type-Options: nosniff`）と、referrer を送らせない印を付ける。
- container を起こす・止める・data の volume を消すのは Product Manager だけ（repo の設定の `infra.castlist` は `pm-only`。[動かす](run.md)）。
