# 開発

## 道具

Rust は `rustup` で入れる（Homebrew の `rust` は `rust-toolchain.toml` を読まない）。バージョンは `rust-toolchain.toml` が決め、この repo の中で `cargo` を打つと、そのバージョンが入って使われる。

Rust のバージョンを上げる時は、`Containerfile` の build の段の image（`rust:<バージョン>-alpine`）の tag と digest も一緒に替える。この image は、Docker Hub でなく ECR Public（`public.ecr.aws/docker/library/rust`。Docker の公式の image の写し）から取る。digest は `docker buildx imagetools inspect public.ecr.aws/docker/library/rust:<バージョン>-alpine` の `Digest`。CI の job `image` と release の `check` は、この image を `ci/pull-base-image.sh` で先に取る。registry との通信が切れたら 4 分まで間を空けて取り直し、ECR Public が `toomanyrequests: Data limit exceeded`（送り元の IP の月の上限。login 無しで 500 GB。GitHub の runner は IP を共用する）で断った時と、取り直しを使い切った時は、同じ digest を予備の `mirror.gcr.io/library/rust`（Google の、Docker Hub の公式の image の写し）から取り、`--build-context` で FROM を差し替えて build する（AI-123）。予備は写し（cache）で、古い digest やまだ写していない digest を持たないことがあるので、バージョンを上げたら `docker buildx imagetools inspect mirror.gcr.io/library/rust@<digest>` が同じ digest を返すかも見る。

CI の job `advisories` の cargo-deny は、release の binary をバージョンと checksum で固定して置く。上げる時は `.github/workflows/ci.yml` の `CARGO_DENY_VERSION` と `CARGO_DENY_SHA256` を一緒に替える（checksum は、[cargo-deny の release](https://github.com/EmbarkStudios/cargo-deny/releases) に付いている `…-x86_64-unknown-linux-musl.tar.gz.sha256` の値）。どちらも自動では上がらない（この repo は Dependabot を使っていない）。

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked -p castlist_sdk                                 # 定義の例から作った、生成した骨の中の試験（protocol の試験）
ci/check-sql.sh                                                    # 行を書き替える・消す SQL が無いか
ci/test-check-release-version.sh                                   # release の tag とバージョンの突き合わせの試験
ci/test-check-image-absent.sh                                      # 同じ tag の image が無いかの確かめの試験（偽の docker で打つ）
ci/check-docs-version.sh                                           # README.md・index.md・run.md に書き写したバージョンが Cargo.toml のバージョンと同じか
ci/test-check-docs-version.sh                                      # その確かめの試験
ci/test-docs-build.sh --with-mdbook                                # 本の作りの検査（ci/docs-build.sh）の試験（偽の mdbook と、本物の mdbook で欠けた本の写し）
cargo test --locked --release -p castlist --test load -- --ignored --nocapture   # 負荷の試験（50 の客で 10 秒）
CASTLIST_LISTEN=127.0.0.1:18802 CASTLIST_DB=/tmp/castlist-dev.db cargo run --bin castlist-server   # 手元で起こす（本物の castlist の 8802 とは別の port・別の DB）
ci/docs-build.sh                                                   # この本を作る（mdbook build docs。ERROR・WARN の行が出たら落とす）
ci/gen.sh                                                          # 定義（model/）から server の骨（crates/castlist-sdk/）を作り直す
ci/gen.sh --check                                                  # 作り直した物と入れてある物が同じか（CI の job model）
ci/gen.sh --diff                                                   # 定義が、定義の入った最新の release から壊す形に変わっていないか（CI の job model）
ci/test-gen-diff.sh                                                # その確かめが、壊す変わり 3 つ（必須の項目を足す・型を替える・操作を外す）を止めるか（CI の job model）
ci/gen.sh --lock                                                   # 生成器とその依存の jar の一覧（model/smithy-lock.json）を作り直す（model/smithy-build.json の Maven の物か取り先を替えた時。gen.sh はこの一覧の jar を取って sha1 を見、Smithy の CLI に Maven で依存を解かせない）
```

手元で起こすのは、試しの castlist だけにする。本物の castlist の container を起こす・止める・volume を消すのは HUMAN だけ。

## main を守る決まり

GitHub の ruleset「main: CI が通らないと merge できない」（Settings → Rules → Rulesets）が、`main` への変更に、CI の `test`・`model`・`load`・`image`・`advisories`・`docs` の 6 つが通っていることを求める。PR は、6 つが通るまで merge できない（`roster pr merge` も、通るまで断られる）。この ruleset には bypass できる人がいない（repo の admin も）ので、`main` への直の push も、6 つが通った commit でなければ止まる。workflow の job の名を変えた・PR で流れる job を足したら、ruleset の check の名も合わせて直す（合わないと、PR がいつまでも merge できない）。

workflow のどの job にも、時間の上限（`timeout-minutes`）を付ける。付けないと、runner が固まった job は落ちず、GitHub の既定の 6 時間まで「動いている」と出続ける。値は、ふだんの長さに余裕を足して決める。step でなく job に付ける（step の上限は runner が数えるので、runner ごと固まると効かない）。

急ぎで通したい時（CI の外の障害で必須の check が通らない など）は、HUMAN が自分の terminal で ruleset を一時に止め、通したい 1 本を merge したら、すぐ戻す（止めている間は、どの PR も check 無しで merge できる）。戻したら、3 行目で `active` が出るのを見る。メンバーは打たない。

```sh
gh api -X PUT repos/uraitakahito/castlist/rulesets/28760200 -f enforcement=disabled   # 止める
gh api -X PUT repos/uraitakahito/castlist/rulesets/28760200 -f enforcement=active     # 戻す
gh api repos/uraitakahito/castlist/rulesets/28760200 --jq .enforcement               # 戻ったか（active）
```

## 定義と生成

server は `crates/server`（package `castlist`・binary `castlist-server`）の 1 つで、API は Smithy の定義から作った骨（`crates/castlist-sdk/`）に処理を入れる。

- 定義は `model/model/*.smithy`。`ai.common`（`common.smithy`）は artifact-shelf・message-records（前の名 pagetray）と共に使う形（誤り・時刻・ページ送り）で、artifact-shelf・message-records・lightboard と roster は、この repo の release の tag で固めて取る。
- 骨（`crates/castlist-sdk/`）は `ci/gen.sh` が作る。**手で直さない**。定義を替えたら `ci/gen.sh` を流し、作り直した物も同じ commit に入れる。workspace の member だが、既定の命令（`default-members`）の外で clippy は掛けない（server の crate が引くので `cargo clippy` も骨を見るが、`ci/gen.sh` が骨の `lib.rs` の頭に `#![allow(clippy::all)]` を足す）。中の protocol の試験は `cargo test --locked -p castlist_sdk` で流す。fmt は生成器が `rust-toolchain.toml` の rustfmt で整えた物を、`cargo fmt --all --check` が見る。
- 生成器のバージョンは `model/smithy-build.json`（Maven の物）と `ci/gen.sh`（Smithy の CLI と digest）に書く。CLI と trait の package のバージョンは揃える。`smithy-build.json` に名指した Maven の物は、公開から 2 日たっていなければ `ci/gen.sh` が断る（名指した物が引く物は見ない）。
- 生成器とその依存の jar は、`model/smithy-lock.json`（`smithy lock` が書く一覧と sha1）のとおりに `ci/gen.sh` が取って確かめ、Smithy の CLI に classpath で渡す（Smithy の CLI に Maven で依存を解かせない）。`smithy-build.json` の Maven の物か取り先を替えたら、`ci/gen.sh --lock` で一覧を作り直し、一緒に commit する。
- Maven の物（pom の見出しと jar）の取り先は、`model/smithy-build.json` の `maven.repositories` の並び（1 番目が Google の Maven Central のミラー、2 番目が Maven Central）。`ci/gen.sh` はこの順に聞く。ミラーは Maven Central のような 429 を返さないが、写しが数時間遅れるので、まだ無い物（404）は Maven Central から取る。404 のほかで落ちた取り先は、その run の間はもう聞かない。jar の sha1 が一覧と違えば、次の取り先へは進まずに止まる。`ci/gen.sh` は終わりに、取り先ごとに取った jar の数を出す（t-24ys）。
- `ci/gen.sh --diff` は、定義の入った最新の release（バージョンの後ろに `-` の付く pre-release（rc など）を除く）と比べる。pre-release の間は、まだ誰も使っていない形なので比べない。わざと壊す時は、同じ PR で `Cargo.toml` のバージョンの大きい数（0.x の間は 2 つ目の数）を上げる（上げていれば比べずに通す）。
- server の試験は `crates/server/tests/`。定義に書く例（`@httpRequestTests`・`@httpResponseTests`）は wire の形を止める試験で、生成した骨の試験になる（試験用の handler を使うので、処理の正しさは見ない）。型が `Document` の任意の欄（`FrameField` の `aggregate`・`decimals`）は、例の `params` に書かないと生成器が `null` を入れた値で試験を組み、本文に `"<欄>":null` が出て例と合わずに落ちる。だから、例の列には `Document` の欄をみな書く。処理を引っ張る試験は、本物の handler を入れた Router に要求を通す振る舞いの試験で、処理より先に書く（下の節）。
- 生成した service は `crates/server/src/generated.rs` の包みで axum の Router の fallback に入れ、守りの層をその前に掛ける。

## 用語集

[用語集](glossary.md)の語の文の正本は、用語集の server glossary-server（手元の `127.0.0.1:8815`。用語集 `castlist`。2027-01 に OpenMetadata から切り替えた）。この repo は、[glossary](https://github.com/uraitakahito/glossary) の repo が書き出した断片を、バージョンを決めて引いて使う（glossary の docs の「用語を書き出す・引く」）。

- 断片は `docs/src/glossary/castlist.<name>.md`。**手で直さない**（直すのは glossary-server の提案で、HUMAN の承認の後に glossary の repo が書き出し、バージョンの tag を出す）。`glossary.md` は前書き・目印・図・例の節を手で持ち、語の文を `\{{#include glossary/castlist.<name>.md}}` で並べる。
- input-tokens・cache-read・cache-write・output-tokens の項の小さな図は、`docs/src/figures/call-mini.svg` の 1 つを include し、`glossary.md` の `<style>` で項の分を青くする。1 回の内訳の図（`fig-call`）の分を足す・分ける・替える時は、小さな図と `<style>` も一緒に直す（`ci/check-glossary-figures.sh` が、分の鍵と名・青くする selector・置いた項が合うかを見る）。
- 引く語とバージョンは `docs/glossary.json`。バージョンを上げる時は、`version` を替えて glossary の clone の `bin/pull` をこの repo の root で打ち、`.github/workflows/glossary.yml` の `uses:` の commit の SHA も、そのバージョンの tag の commit に替える。
- CI の `glossary`（`.github/workflows/glossary.yml`）が、断片が指定のバージョンの物のままか・一覧の語が全て在るかを見る。新しいバージョンがあれば警告を出す（落とさない）。
- 新しい項を引く時は、`docs/glossary.json` の `terms` に足すだけでなく、`glossary.md` にも `\{{#include glossary/castlist.<name>.md}}` で include する（正本の説明の中の項へのリンクは、glossary の書き出しが本の中の `#<name>` に書き戻すので、本に無い項を指すと届かない）。
- 正本の説明が URL で指す本の物（`glossary.md` の名（本のページの名）・その中の印 `fig-call`・`fig-request`・`prompt`・`api.md` の `PutUsage` の節の見出し）を替える時は、glossary の repo の `glossaries.txt` の本のページの URL と、正本の説明の中の本への URL も直す（glossary の repo の写し `terms/castlist.json` で `uraitakahito.github.io/castlist/` を探す）。替えても CI は落ちず、項の頁のリンクが黙って届かなくなる。

## 外に出す文

API の誤りの `message` と、使い方の 1 行は、コードに字で書かず、言語ごとの file（`crates/server/locales/en/main.ftl`・`ja/main.ftl`。[Fluent](https://projectfluent.org/)）に置き、鍵で引く（`crates/server/src/i18n.rs` の `text("鍵")`・`text_with("鍵", &[("名", &値)])`）。

- **文を足す**: 日本語と英語の 2 つの file に、同じ鍵と同じ値の名（`{ $名 }`）で 1 行ずつ足し、コードから `text(…)` で引く。鍵は `<所>-<中身>`（英小文字・数字・`-`）。どの操作にも共通の物（`internal`・`busy`）と使い方の行（`usage`）は、頭を付けない。鍵は、`text(` のすぐ後ろに字でじかに書く（試験が、コードの鍵と file の鍵を突き合わせる）。`{`・`}` の字は `{"{"}`・`{"}"}` と書く。
- **言語**: 頼みの `Accept-Language` から決めた言語が、その頼みを捌く間だけ届く（tokio の `task_local`）。だから、文を作る所でそのまま `text(…)` を呼べばよい。決まりは 1 つ: **答えを返す前に字にする**。
- **名詞を埋めて文を組まない**: 言語で語順が違うので、「{検索}の nextToken ではない」のような文は、種類ごとに文を分ける（`token.rs` の `Search`・`db.rs` の `Stored`）。欄の名・id・時刻・数は、値として埋めてよい（数も字にして入れる。桁の区切りは付けない）。
- **日本語の字を替えない**: roster は、誤りの文をメンバーにそのまま出す。日本語の字を替える時は、`crates/server/tests/locales.rs` の写しの表（`JA`）と CHANGELOG を一緒に直す。
- **記録（log）に、頼みの言語の字を書かない**: 記録は英語の決まった字で書く（要る時は `text_in(Lang::En, …)`）。
- **試験**: `tests/locales.rs`（日英の鍵と値の名のそろい・英語の文にかなと漢字が無い・コードが引く鍵が在り使わない鍵が無い・日本語の字の写し）と、`tests/i18n.rs`（言語の決まり）。ほかの試験の共通の送り方（`tests/common` の `App::send`）は日本語を頼む。言語を付けない頼みを見る時は `App::send_raw`。
- **言語を足す**: `locales/<言語>/main.ftl` を足し、`i18n.rs` の `Lang` と `negotiate` に足す。

## 試験を先に書く

どの PR も、先に試験だけの commit を作り、落ちることを見てから、通る実装を足す。

1. 試験だけの commit（`test: … を先に書く（まだ落ちる）`）。型と関数の形は先に置き、build が通らないだけの落ち方にしない（「期待と違う」で落ちるようにする）。
2. 通るまでの最小の実装を、次の commit にする。そのあと形を整える（試験は替えない）。
3. PR の本文に「先に書いた試験」の節を置き、落ちた写しと通った写しを載せる。

試験の層:

| 層 | 中身 | 在り処 |
|---|---|---|
| 受け入れ | 本物の binary を空いた port で起こし、HTTP で叩く | `crates/server/tests/server.rs`（守りの層の誤りの形・HEAD・本文の上限・backup も。道具は `crates/server/tests/common/server.rs`） |
| 道筋と DB | 試験ごとに一時の DB を作り、Router を直に呼ぶ。書く接続・読む接続を直に使って、DB の決まり（足すだけ・外のキー・索引）も見る | `crates/server/tests/` の `health.rs`・`register.rs`・`session.rs`・`sessions.rs`（セッションの操作の答えの形・前の名の路と引数を断ること）・`timeline.rs`（タイムラインの元の値）・`resolve.rs`・`events.rs`・`links.rs`・`settings.rs`・`usage.rs`（トークンの使用量）・`work.rs`（仕事の出来事）・`waits.rs`（メンバーの待ちと、一覧の `include=wait`）・`request_intervals.rs`（リクエストの間隔と cache と、その frame が heptascope の受け渡しの JSON Schema に合うこと）・`tool_events.rs`（`POST /v1/logs` の受け口と、道具の呼びの frame が同じ JSON Schema に合うこと）・`lineage.rs`・`search_sessions.rs`・`search_rows.rs`（監査の検索）・`graph.rs`・`db.rs`・`concurrency.rs`・`no_ui.rs`（前の画面の道が無いこと）・`guard.rs`（守りの層）・`backup.rs`（backup と logs の道）・`migrations.rs`（出した移行の file が替わっていない・後のバージョンが書いた DB を移行を当てずに断る・移行 0009 が表・列・view の名をセッションの名に替え、行を替えない・移行 0010 が列を足すだけ・移行 0011 が待ちの表を足すだけ）・4.1.x の client の試験（`tests/v4_clients.rs`）（道具は `crates/server/tests/common/mod.rs`・`common/sample.rs`） |
| 負荷 | 本物の binary を一時の DB で起こし、50 の客が 10 秒叩く（読む物の 2 割は監査の検索。ふだんは流さない）。CI では一時の DB を memory の上（`TMPDIR=/dev/shm`）に置く（CI の runner の disk の書き込みの詰まりを測らないため） | `crates/server/tests/load.rs`（CI の job `load`） |
| 単体 | DB に触らない純な関数 | 各 file の `#[cfg(test)]` |
| 終わり方と記録 | 本物の binary を、試験ごとの空の folder の DB で起こす。止める合図・合図なしの切断・DB を開けない、の後に起こし直して、前回の終わり方の行を見る。問い合わせの行が記録の file にだけ残ること・多く問い合わせた後の `logs/` の大きさが上限の内であること・読む道 `GET /api/logs` も見る | `crates/server/tests/runlog.rs`（書き手と印の単体は `crates/server/src/runlog.rs`） |
| image | 空の image の中で起き、断るべき物を断り、前の画面の道が 404 で、API で書いて読み返し、止めて起こし直した後も読めて、前回の終わり方を次の起動で出す | `ci/smoke-image.sh <image>`（CI の job `image` と release の `check`） |
| release のバージョン | tag と `Cargo.toml` のバージョン・`CHANGELOG.md` の節の突き合わせを、通る形と落ちる形で打つ | `ci/test-check-release-version.sh`（CI の job `test`） |
| 同じ tag の image が無いかの確かめ | release が image を置く前に使う `ci/check-image-absent.sh` を、偽の docker で打つ（無いと確かに分かった時だけ通り、もうある時と、あるか無いかを聞けない時は落ちる） | `ci/test-check-image-absent.sh`（CI の job `test`） |
| 元の image の取り | build の前に元の image を取る `ci/pull-base-image.sh` を、偽の docker で打つ（途中で落ちる・答えずに止まる時は取り直し、ECR Public の月の上限の断りと使い切りでは予備から取り、在らない image・digest と login の断りはすぐ落ちる） | `ci/test-pull-base-image.sh`（CI の job `test`） |
| 書き写したバージョン | README.md・index.md・run.md の `castlist:v<バージョン>` と行の頭の `v<バージョン> を出した` が `Cargo.toml` のバージョンと同じか（pre-release のバージョンの間は、全て同じで、pre-release でも、これから出すバージョンでもないか）。確かめ自身は、通る形と落ちる形で打つ | `ci/check-docs-version.sh`・`ci/test-check-docs-version.sh`（CI の job `test`） |
| 本の作り | この本を作る `ci/docs-build.sh`（mdbook は `\{{#include …}}` の先が無くても exit 0 で終わるので、ERROR・WARN の行が出たら落とす。SUMMARY.md の章の file が無い時は、`book.toml` の `create-missing = false` で mdbook が落ちる）を、偽の mdbook で打つ。`--with-mdbook` では、本物の mdbook で、この本の写し（そのまま・include の先が無い・章の file が無い）も作る | `ci/test-docs-build.sh`（CI の job `test`）・`ci/test-docs-build.sh --with-mdbook`（docs.yml と push の前の確かめ） |

heptascope の受け渡しの JSON Schema の写し（`crates/server/tests/heptascope-1.schema.json`）は、heptascope の受け渡しのバージョン（`heptascope/1` の数）が上がったら、heptascope の新しい tag の `docs/src/protocol/heptascope-1.schema.json` から写し直し、`crates/server/tests/request_intervals.rs` の頭の注の tag と commit を替える（`crates/server/tests/tool_events.rs` も同じ写しを読む）（バージョンが同じまま足された欄も、写し直してよい）。バージョンが同じままでも、欄の名が替わった・前の名を禁じた時は、写し直す（7.0.0 の `agg` → `aggregate`。前の名を禁じた写しが、書き残しを試験で見つける）。

## 待たせない書き方

並列に来る問い合わせを、互いに待たせない。

- handler はみな `async`。tokio の糸を塞ぐ呼び出し（`std::thread::sleep`・`std::fs` の読み書き・同期の `TcpStream::connect` など）は、`clippy.toml` の `disallowed-methods` で断る（`cargo clippy` が誤りにする）。代わりに `tokio::time`・`tokio::fs`・`tokio::net` を使う。
- 鍵を握ったままの `await`（`clippy::await_holding_lock`）も誤りにする。
- 試験の道具（`crates/server/tests/`）は同期で書くので、その file の頭で `disallowed_methods` の断りを外している。
- **`crates/server/src/` で断りを外すのは `crates/server/src/runlog.rs` だけ**（終わり方の印と、大きさで回す記録の file。[動かす](run.md) の「落ちた後に調べる」）。わざとの例外で、記録の 1 行を同期で書く。裏の糸に渡して書く形は、`panic = "abort"` では渡したままの行を落とすので、知りたい「落ちる直前の行」が残らない。1 行の write は短い。急がない物（生きている印・読む道）は `spawn_blocking` に出す。上限（`LOG_FILE_MAX`・`LOG_FILES`・`RUNS_MAX`）を変えたら、「落ちた後に調べる」の表も直す。log に出す新しい行は、英語の `名=値` の形で書く。
