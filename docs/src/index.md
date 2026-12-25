# castlist

AI と人の「セッション」の台帳のサーバー。

- Claude Code の session 1 つ（起動 1 回）を、1 つのセッションとする。`/clear` と fork で新しいセッションに替わり、resume では同じセッションが続く。人（CEO）も 1 つのセッション。
- 本当の id と名は castlist だけが出す。Claude Code の session の id や herdr の terminal は、それに「付随する id」。
- 登場・退場と、誰が誰を起動したかを、足すだけの記録（書き替えも消しもしない）で残す。
- 図（タイムライン・相関図）の元の値と、監査のための検索を、API で返す。

v6.5.0 を出した（image は `ghcr.io/uraitakahito/castlist:v6.5.0`。待ちの種類に `ceo`（CEO の答え待ち）を足した版。`pm` も同じ意味の前の名として受け続ける。DB の移行 0013 が入る（表 `waits` を作り直す。行は替わらない。当てた DB は 6.4.x の image では開けない）。受ける値を足しただけで、前の呼ぶ側は壊れない）。**2.0.0 から、castlist は画面を持たない。**セッションの画面（相関図。セッションの盤も）は、この API を通して画面のサーバー [lightboard](https://github.com/uraitakahito/lightboard) が出す（前の画面の URL `http://127.0.0.1:8802/…` は 404）。

API とデータに出る語（total input tokens など）の意味は [用語集](glossary.md)。

## 守り

- host（castlist を動かす環境）の外からは届かない（`127.0.0.1` だけに出す）。`Host` が `127.0.0.1`・`localhost` でない要求と、`Origin` の付いた書く要求は 403（browser で開いたほかのページからの読み書きを断る物。同じ network の container からは届く。[動かす](run.md) の「同じ network の container からは届く」）。
- 画面（HTML）の答えは無い（2.0.0 から）。どの答えにも、型の推し量りを止める印（`X-Content-Type-Options: nosniff`）と、referrer を送らせない印を付ける。
- container を起こす・止める・data の volume を消すのは CEO だけ（repo の設定の `infra.castlist` は `pm-only`。[動かす](run.md)）。
