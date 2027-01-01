# release を出す

image は public で、だれでも取って中を見られる。**出すのは release の workflow（`.github/workflows/release.yml`）だけ**で、手元から `push` しない（手元の build には、commit していない file と、自分の home の path が入りうる）。castlist に CLI は無いので、release に付ける file も無い。

1. `Cargo.toml` の `[workspace.package]` の `version` を上げ、`CHANGELOG.md` に `## <version>` の節を足す PR を merge する。同じ PR で、出すバージョンを書き写した所も新しいバージョンにする（rc の時は替えない。下の「rc」）:
   - `README.md` と [はじめに](index.md) の「`v<version> を出した`（image は `ghcr.io/uraitakahito/castlist:v<version>`。…）」の 1 文（バージョンと、どういうバージョンかの一言）
   - [動かす](run.md) の「初めて起こす」の `container image pull`・`container image inspect`・`container run` の 3 行の image のバージョン

   書き写し忘れは、CI（job `test`）と `roster push` の確かめの `ci/check-docs-version.sh` が落とす（`castlist:v<バージョン>` と、行の頭の `v<バージョン> を出した` のバージョンが、みな `Cargo.toml` のバージョンと同じか・README.md と index.md に `v<バージョン> を出した` の 1 文が在るか。`v<version>` のような置き字は見ない）。本（GitHub Pages）は release の workflow が image を置けた時にだけ公開する（下の 6）ので、merge から tag までの間、公開した本は前のバージョンを指したまま（README.md は merge の時から新しいバージョンを書く）。
2. main のその commit に tag を打って push する: `git tag v<version>` を打ち、別の回に `roster push --tag v<version>` で push する（roster のメンバーは素の `git push` を打たない。`roster push --tag` は tag の commit が origin の main に在る時だけ push する）。HUMAN が自分の terminal で打つ時は `git push origin v<version>`。
3. workflow の `check`（書き込みの権限が無い）が、tag が `Cargo.toml` の初めの `version = "…"` と合い CHANGELOG.md にその節があるか（`ci/check-release-version.sh`）・tag が main の上にあるか・image の中身の一覧・設定・秘密の走査（下の「image に入る物」）・動くか（`ci/smoke-image.sh`）を見る。**1 つでも落ちれば、`push` は動かず、image は出ない。**
4. `push`（`packages: write` と、release を書くための `contents: write`）が、確かめたその image（作り直さない）を `ghcr.io/uraitakahito/castlist:v<version>` に置き、release に digest と中身の一覧を書く。置くのは、同じ tag が ghcr.io に無いと確かに分かった時だけ（`ci/check-image-absent.sh`）。もうあれば止め、あるか無いかを聞けない時も、3 度聞いてから何も置かずに止める。
5. release の中身の一覧が「`castlist-server`・空の `data`・`licenses`（file 5 つ。下の「image に入る物」）だけ」であることを見る（この時、image はもう public。違っていたら、すぐ下の「機微な物が出てしまった時」をする）。
6. `push` が通ると、release の workflow の job `docs` が docs の workflow（`.github/workflows/docs.yml`）を呼び、tag の commit の本を GitHub Pages（https://uraitakahito.github.io/castlist/）に出す。出たのを見る: release の run で job `docs / deploy` が skipped でなく通ったこと（結びが誤って deploy の if が偽になると、job は skipped で run は緑になる）と、[動かす](run.md) が新しいバージョンを指すこと。`check` か `push` が落ちれば `docs` は動かず、公開した本は前のバージョンを指したまま（出ていない image を指す [動かす](run.md) を出さない）。tag の push だけでは、docs の workflow は本を出さない。
   - `push` が、同じ tag の image が「在るか無いかを決められない」で落ちた時は、まだ何も置いていない。ghcr.io が戻ってから、`gh run rerun <release の run の id> --failed` で落ちた job から流し直す。
   - image を ghcr.io に置けたのに本が出なかった時（`docs` だけが落ちた・`push` が image を置いた後の段（digest で取り直す・release を書く）で落ちた）は、本を出し直す:
     - 落ちたのが `docs` だけなら、`gh run rerun <release の run の id> --failed` で落ちた job だけを流し直す（通った `push` は流し直されず、どの run で本を出したかが run に残る）。
     - image を置いた後に `push` が落ちた時は、run を流し直さない（`push` は「同じ tag がもうある」で必ず落ちる）。本は `gh workflow run docs.yml --ref v<version>` で tag の本を出す（日が経って run を流し直せない時も、これ）。release を書けていなければ、書くのは別の手（HUMAN に知らせる）。
     - GitHub Pages の環境は、`main` と tag `v*` からの公開を許している。`--ref main` で出すと、tag の後に main へ入った文も出る。
   - tag を続けて打つ時は、前の release の run が終わってから打つ（本は release の run の終わりに出るので、先に打ったバージョンの run が後で終わると、古いバージョンの本が残る）。
7. roster で、`.castlist-version` と、それを名指す試験を新しいバージョンにする PR を出す（定義が替わったバージョンなら、同じ PR で定義の留めを替えて client を作り直す）。API を使う lightboard（`ci/gen.sh` と `ci/upstream.env`）・artifact-shelf と message-records（`ci/gen.sh`）は、呼ぶ側が使う所（呼ぶ操作・読む欄の形と意味）か `common.smithy`（`ai.common`）が替わったバージョンの時だけ留め直す（`common.smithy` は、ほかの定義と合わないと呼ぶ側の `smithy build` が落ちる。定義が替わっても、呼ぶ側が使わない所だけなら留めたままにする。たとえば 3.3.0 は `url` の値を替えたが、どれも `url` を読まないので留めたまま）。heptascope は castlist の定義を持たず、frame の受け渡しの名と JSON Schema だけに依るので、留め直す物は無い（受け渡しの名を替えるバージョンでは、先に heptascope を上げる）。roster は、castlist が止まっていて container も無い時に、このバージョンで `container run` の 1 行を出すので、上げ忘れると古いバージョンを起こす 1 行が出る（roster の docs の「開発」の「castlist を上げる時」）。
8. 起こす: 初めて起こすのは HUMAN で、[動かす](run.md) の「初めて起こす」の 1 行を送る。2 度目からバージョンを上げるのは、roster で動かす環境では、roster の DevOps Engineer メンバーが `roster castlist upgrade` で上げる（TPM メンバーに、バージョン・digest・移行の有無を知らせて頼む。移行の足されたバージョンは TPM メンバーに相談してから `--migrate`。[動かす](run.md) の「バージョンを上げる」）。

- 出した tag は打ち直さない（digest が変わり、書き留めた値と合わなくなる）。直す時は、次のバージョンを出す。
- **rc**: tag に `-rc.` の付く物（`v<バージョン>-rc.<n>`。`Cargo.toml` のバージョンも `CHANGELOG.md` の節も `<バージョン>-rc.<n>`）は、GitHub の pre-release にする。作り方と確かめは、ほかの tag と同じ。README.md・index.md・run.md のバージョンは替えない（HUMAN が起こす、前に出したバージョンを指したままにする。`Cargo.toml` のバージョンが pre-release の間、`ci/check-docs-version.sh` は、書き写したバージョンがみな同じで、pre-release でも、これから出すバージョンでもないことを見る）。
- image は `Containerfile` で作る（server の crate `crates/server`（package `castlist`）の binary `castlist-server` を `/castlist-server` に置く）。確かめは `ci/smoke-image.sh <image>`。
- **0.4.x は、もう出さない**: 0.4.x の server の code は消したので、直して出す道は無い。直しが要れば、`crates/server` で直して次のバージョンを出す。
- **機微な物が出てしまった時**: GitHub の package の画面で、そのバージョンを消す。秘密なら、すぐ替える（消しても、pull した人の手元には残る前提で動く）。直して次のバージョンを出し、`ci/` の決まりに、同じ物を止める形を足す。
- **置いた時から public**: この repo は public で、image に repo を指す label を付けて置くので、package は初めの release から、だれでも pull できる（pagetray の v0.2.0 で確かめた。private の間に人が見る、という段は無い）。人が見られるのは、tag を打つ前だけ。だから、3 の確かめを push の前に置いてあり、決まりを緩める PR（`ci/` の file・`.dockerignore`・`Containerfile`）は、よく見てから merge する。

## 切り替え（済み）

1.0.0 で、0.4.x の server から、Smithy の定義から作る server（`crates/server`。API も DB の移行の SQL もみな替わった）に切り替えた（AI-36）。

- 0.4.x の server の `GET /v1/backup` で写しを取り、v1.0.0 の image の `migrate` で新しい volume `castlist-data-v1` に移し、その volume で 1.0.0 を起こした。`migrate` は、写した後に表ごとの行の数・中身の digest・seq の続き・外のキー・id の形を照らし、1 つでも合わなければ何も足さずに 1 で終わる。
- 切り替えの前の volume `castlist-data` は 2026-11-26 に消した。1.0.0 より前に戻す道は無い。

## image に入る物

image は外に出す物なので、入ってよい物を決めてあり、CI（job `image` と release の `check`。どちらも `ci/check-image.sh`）が毎回確かめる。1 つでも違えば落ちる。

| 見る物 | 決まり | 書いてある所 |
|---|---|---|
| build の中に入る物 | 名指した source だけ（履歴・CI の設定・試験・手元の file は入れない） | `.dockerignore` |
| image の file | binary 1 つ（`castlist-server`）・空の `/data`・許しの文の `/licenses`（file 5 つ）だけ。layer は 3 枚 | `ci/image-contents.txt` |
| 許しの文（`/licenses`） | 第三者の crate の一覧 `castlist-server.third-party.txt`（cargo-about が build の段で `Cargo.lock` から作る）・Rust の std とその依存の `rust-std-COPYRIGHT.html`（toolchain の `COPYRIGHT-library.html`）・static に入る musl libc の `musl-COPYRIGHT`・LICENSE の file も authors も持たない crate の著作権の行の `third-party-holders.txt`・castlist の `castlist-LICENSE`。型どおりの文の crate が、みな authors か著作権の行を持つ | `about.toml`・`about.hbs`・`licenses/`・`ci/check-licenses.sh` |
| 設定 | 環境変数は DB の path と待ち受けの 2 つだけ。label は `org.opencontainers.image.source`・`version`・`revision` だけ。開ける port は 8080 だけ | `ci/check-image.sh` の頭 |
| binary の中の字 | home の path・mail の形・秘密の鍵や token の頭が無い。gitleaks も掛ける（source にも） | `ci/scan-binary.sh`・`ci/strings-deny.txt`・`ci/strings-allow.txt` |
| 動くか | 空の image の中で起き、外の Host と browser からの書き込みを断り（断る答えは restJson1 の形）、前の画面の道が 404 で、API（`/api`）で登録と出来事を書いて読み返し、止めて起こし直した後も書いた物が読める | `ci/smoke-image.sh <image>` |

- binary に、画面の template・CSS・script・外の library は入らない（2.0.0 で画面を外した）。
- 許しの文の一覧は、build の段で `cargo about generate --frozen --fail` が作る（cargo-about は release の binary を digest で確かめて取る）。許しの式を読めない crate・`about.toml` の clarify の checksum と違う file があれば、build が落ちる。`ci/check-licenses.sh` が落ちたら、その crate の LICENSE の file が crate の中に在れば `about.toml` に clarify を足し、無ければ upstream の LICENSE の著作権の行を `licenses/third-party-holders.txt` に足す。`deny.toml` に許しを足したら、`about.toml` の `accepted` にも足す。
- static に入る musl libc は、Rust の self-contained の musl（Rust のバージョンで決まる。Rust の source の `src/ci/docker/scripts/musl.sh` の `MUSL=`。今は 1.2.5）で、build の段の image（Alpine）の musl は link されない。Rust のバージョン（`rust-toolchain.toml` と build の段の image）を替える時は、そのバージョンの `musl.sh` を見るか、build の段で `cargo rustc --release --locked … -- --print link-args` を 1 度流して `crt1.o`・`-lc` が `…/lib/self-contained/` から来るのを見て、バージョンが替わっていれば `licenses/musl-COPYRIGHT` をそのバージョンの COPYRIGHT に替える。
- build に秘密は要らない。`Containerfile` に `ARG` を書かず、`--build-arg`・`--secret` を使わない。label は、release の workflow が `--label` で付ける 3 つだけ。
- 出どころの記録（provenance・SBOM）は付けない。付ける時は、中身を見てから。
- release の workflow は、確かめる job（書き込みの権限が無い）と、置く job（`packages: write`・`contents: write`）に分かれている。置く job は、確かめた image の file を受け取り、checksum を見てから、そのまま置く。
- 本物の DB やそのバックアップを、この repo にも CI にも置かない（`.gitignore` と `.dockerignore` が `*.db` を外す）。
- 決まりを変える時（file を足す・通す字を足す）は、PR で見える形で上の file を直す。
