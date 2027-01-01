# castlist

AI と人の「セッション」の台帳のサーバー。

- Claude Code の session 1 つ（起動 1 回）を、1 つのセッションとする。`/clear` と fork で新しいセッションに替わり、resume では同じセッションが続く。人（HUMAN）も 1 つのセッション。
- 本当の id と名は castlist だけが出す。Claude Code の session の id や herdr の terminal は、それに「付随する id」。
- 登場・退場と、誰が誰を起動したかを、足すだけの記録（書き替えも消しもしない）で残す。
- 図（lightboard の時系列の画面）の元の値と、監査のための検索を、API で返す。

v7.4.0 を出した（image は `ghcr.io/uraitakahito/castlist:v7.4.0`。リクエストの間隔と cache・道具の呼びの frame を、行を切らずにページに分けて続きの印 `next` を返すようにしたバージョン。読み手は `next` が無くなるまで読む（heptascope は辿る）。DB の移行は無い。セッションの外へ書く課題の名（`externalKey`）は 7.3.0 から（DB の移行 0014。当てた後は 7.2.x の image で開けない）。道具の呼びの frame の初めの時の行の時刻は 7.2.0 から問いの窓に入る。セッションの行の `url` は 7.1.0 から lightboard の時系列の画面の path `/timeline?session=<id>`。frame の列のまとめ方の欄の名は 7.0.0 から `aggregate`（heptascope 0.40.0 以上が読む））。**2.0.0 から、castlist は画面を持たない。**セッションの画面（時系列。セッションの盤も）は、この API を通して画面のサーバー [lightboard](https://github.com/uraitakahito/lightboard) が出す（前の画面の URL `http://127.0.0.1:8802/…` は 404）。

API とデータに出る語（total input tokens など）の意味は [用語集](glossary.md)。

## 守り

- host（castlist を動かす環境）の外からは届かない（`127.0.0.1` だけに出す）。`Host` が `127.0.0.1`・`localhost` でない要求と、`Origin` の付いた書く要求は 403（browser で開いたほかのページからの読み書きを断る物。同じ network の container からは届く。[動かす](run.md) の「同じ network の container からは届く」）。
- 画面（HTML）の答えは無い（2.0.0 から）。どの答えにも、型の推し量りを止める印（`X-Content-Type-Options: nosniff`）と、referrer を送らせない印を付ける。
- container を起こす・止める・data の volume を消すのは HUMAN だけ（repo の設定の `infra.castlist` は `human-only`。[動かす](run.md)）。
