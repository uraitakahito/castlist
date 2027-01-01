# castlist

AI と人の「セッション」の台帳のサーバー。Claude Code の session 1 つ（起動 1 回）ごとに、本当の id と名を出し、登場・退場と、誰が誰を起動したかを足すだけの記録で残す。図（lightboard の時系列の画面）の元の値と、監査のための検索を、API で返す。

v7.4.0 を出した（image は `ghcr.io/uraitakahito/castlist:v7.4.0`。リクエストの間隔と cache・道具の呼びの frame を、行を切らずにページに分けて続きの印 `next` を返すようにしたバージョン。読み手は `next` が無くなるまで読む（heptascope は辿る）。DB の移行は無い。セッションの外へ書く課題の名（`externalKey`）は 7.3.0 から（DB の移行 0014。当てた後は 7.2.x の image で開けない）。道具の呼びの frame の初めの時の行の時刻は 7.2.0 から問いの窓に入る。セッションの行の `url` は 7.1.0 から lightboard の時系列の画面の path `/timeline?session=<id>`。frame の列のまとめ方の欄の名は 7.0.0 から `aggregate`（heptascope 0.40.0 以上が読む））。セッションの登録・出来事・線・model と effort・トークンの使用量・仕事の出来事・リクエストの間隔と cache・道具の呼び・引き当て・図の点と線・タイムラインの元の値・監査の検索・DB のバックアップの API（Smithy の定義 `model/` から作る。`/api/` の下）がある。**画面は持たない**（2.0.0 で外した。セッションの画面（時系列。セッションの盤も）は、画面のサーバー [lightboard](https://github.com/uraitakahito/lightboard) が、この API を通して出す）。変えたことは [CHANGELOG.md](CHANGELOG.md)。

- 本: https://uraitakahito.github.io/castlist/ （release の後に出る。原文は [docs/src/](docs/src/)）
- API: [docs/src/api.md](docs/src/api.md)・DB: [docs/src/db.md](docs/src/db.md)・画面: lightboard の docs の「[画面](https://uraitakahito.github.io/lightboard/screens.html)」
- 動かす（HUMAN だけ）: [docs/src/run.md](docs/src/run.md)・release を出す: [docs/src/release.md](docs/src/release.md)
- 開発のしかた: [docs/src/development.md](docs/src/development.md)
- license: MIT（[LICENSE](LICENSE)）
