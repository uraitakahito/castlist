# 動かす

Apple Container（`container` CLI）で、release の image を動かす。host（castlist を動かす環境）の `127.0.0.1` だけに出し、LAN にもインターネットにも開かない。

> [!WARNING]
> castlist の container を起こす・止める・消すのと、data の volume（`castlist-data-v1`）を消すのは、**HUMAN だけ**がする。この章の命令は、HUMAN が自分の terminal で直に打つ。
>
> AI のメンバーは、この章の命令を打てない（repo の `.claude/roles/config.jsonc` の `infra.castlist` は `human-only` で、`--name castlist.box`・`container start castlist.box`・`container stop castlist.box` などに当たる命令は、どのメンバーにも断られる）。メンバーは、打ってほしい 1 行を確認のページに書いて、`roster ask human` で HUMAN に送る。

| 物 | 値 |
|---|---|
| image | `ghcr.io/uraitakahito/castlist:v<version>`（[release](https://github.com/uraitakahito/castlist/releases) に digest がある。arm64） |
| container | `castlist.box`（`127.0.0.1:8802` → 中の 8080。メモリは Apple Container の下限の 200 MiB、CPU は 1） |
| URL | host の roster からは `http://127.0.0.1:8802/`（[API](api.md) は `/api/`。画面は無い: 2.0.0 から、画面は lightboard の `http://127.0.0.1:8803/`）。同じ network の container（画面の lightboard・置き場の artifact-shelf・メッセージの記録の message-records など）からは `http://castlist.box:8080/` |
| DB | 名前つきの volume `castlist-data-v1`（中の `/data/castlist.db`。1.0.0 から）。host の folder は mount しない |
| 記録 | 同じ volume の `/data/logs/`（0.3.0 から。合わせて 4 MiB と 64 KiB まで）。下の「落ちた後に調べる」 |
| 設定 | 環境変数 `CASTLIST_DB`（既定 `/data/castlist.db`）・`CASTLIST_LISTEN`（既定 `0.0.0.0:8080`）。image の既定のままでよい。frame に足す設定 3 つ（任意）は、下の「frame に足す設定」 |

## container の名と、届く所

- 名は `castlist.box`。Apple Container は、名の `.` の後ろ（`box`）を DNS の domain として、同じ network（`default`）の container に名で答える。置き場（artifact-shelf）とメッセージの記録（message-records）は、この名で castlist に聞く（`ARTIFACT_SHELF_CASTLIST_URL`・`MESSAGE_RECORDS_CASTLIST_URL` に `http://castlist.box:8080`）。番地は起こし直すと替わりうるので、番地では書かない。
- domain `box` は、host に前からある物を使う（`container system dns list` に出る）。無い host では、HUMAN が `sudo container system dns create box` で作る。
- 0.1.0 までの docs は名を `castlist` としていた。その名で動かしている時は、下の「バージョンを上げる」の時に、新しい名で起こし直す（volume はそのまま付く）。

### 同じ network の container からは届く

network `default` の container は、`Host: 127.0.0.1` を付ければ castlist に読み書きできる（置き場はそうして聞く）。container の中で `0.0.0.0:8080` で待つため。

道具の呼びと、リクエストの間隔と cache（どちらも 3.2.0 から）の行き来:

- Claude Code は、OTLP の logs を `http://127.0.0.1:8802/v1/logs` に送る（host の上の process なので `Host` は `127.0.0.1`。送らせる環境変数は roster が Claude Code を起こす時に付ける）。castlist の側で設定は要らない。受け口の決まりは [API](api.md) の「操作」の手の道。
- heptascope は、`http://castlist.box:8080/api/frames/tool-use` を外のデータソース `tool-use` として読む（`Host: 127.0.0.1` を付ける）。frame の形は [API](api.md) の「道具の呼び」。
- heptascope は、`http://castlist.box:8080/api/frames/request-intervals` を外のデータソース `request-intervals` として読む（`Host: 127.0.0.1` を付ける。4.0.0 から。3.3.x までは `/api/frames/cache-gaps` の `castlist-cache`）。frame の形は [API](api.md) の「リクエストの間隔と cache」。roster は、行を `PUT http://127.0.0.1:8802/api/request-intervals/{intervalId}` で送る。

castlist が 403 で断るのは、`Host` が `127.0.0.1`・`localhost` でない要求と、`Origin` の付いた書く要求。browser で開いたほかのページが castlist に書く・読む（DNS rebinding など）のを断る物。host の外（LAN・インターネット）からは、`-p 127.0.0.1:…` で出すので、そもそも届かない。

## frame に足す設定

使用量・出来事・仕事の frame（[API](api.md) の `GetUsageFrame`）に、用語集の項・値からの link・値の解説を足す設定（5.1.0 から。どれも任意）。castlist は行き先を知らず、用語集と link は設定の値のまま frame に書く。解説は、設定の URL の file を castlist が読み、中身を frame に添える（5.2.0 から。下の「値の解説の file」）。起こす時に `container run` の `-e` で渡す。roster を使う環境では、roster の命令が渡す。

| 環境変数 | 値の形 | 例 |
|---|---|---|
| `CASTLIST_FRAME_GLOSSARY_URL` | 用語集の道具の URL。`http(s)://<host>[:<port>]`（host は小文字。path・終わりの `/`・利用者の名は書かない） | `http://127.0.0.1:8808` |
| `CASTLIST_FRAME_LINKS` | 列の id を鍵に、link の項（1 つから 4 つ）の配列を値にした JSON の object。項は `url`（小文字の `http(s)://` で始まる絶対 URL。置き字 `{列の id}` は path・query・fragment にだけ置ける）・`label`（`ja`・`en`）・`except`（link を出さない値。15 まで） | `{"key":[{"url":"https://tracker.example/browse/{key}","label":{"ja":"課題","en":"Issue"}}]}` |
| `CASTLIST_FRAME_AGENT_DOCS_URL` | 解説の JSON の URL。`https://<host>/<path>`（host は小文字。path は英数字と `/` `-` `_` `.` `~`。http は、手元の試しの `127.0.0.1`・`localhost` に port を書いた時だけ） | `https://docs.example/agents.json` |

- 空の値（空白だけも）は、無いのと同じ。
- `CASTLIST_FRAME_GLOSSARY_URL` の先は、用語集の項の頁（`<URL>/glossary/<項>`）を返す画面。手元の共有の環境では、前の用語集の道具 OpenMetadata の口（`http://127.0.0.1:8808`）を指したままにしてある（2027-01 に用語集の正本は glossary-server に替わった）。OpenMetadata を止めた後は、用語集の画面ができて値を替えるまで、この link は開けない。
- **形の違う値では起きない**（`castlist: CASTLIST_FRAME_LINKS は …` と訳を出して終わる。書き違いに、起こした時に気づくため）。`CASTLIST_FRAME_LINKS` は、表に無い列・同じ列の 2 度書き・項の知らない鍵・置き字が名の項目（字か整数）の列でない時も断る。
- 置き字の列は、link を書く列を持つ表のどれにも在る列だけ（例: `session` の link の `{sessionId}`、`key` の link の `{key}`）。

### 値の解説の file

`CASTLIST_FRAME_AGENT_DOCS_URL` を渡すと、castlist はその URL の file を読み、使用量の表の列 `agent` に、値ごとの解説（`valueNotes`）を添える（5.2.0 から）。**5.1.x で設定を渡していた環境では、バージョンを上げるだけで、castlist がその URL を読みに行く**（外へ出さない環境では、設定を外す。外さなくても、読めないことが記録に残るだけで、起動と答えは変わらない）。

```json
{
  "version": 1,
  "page": "https://docs.example/agents/",
  "items": {
    "Explore": { "text": { "ja": "コードを探す。", "en": "Searches the code." }, "url": "https://docs.example/agents/#explore" }
  }
}
```

- `items` の鍵は、列 `agent` の値。`page` と `url` は無くてよく、`text` は `ja` か `en` の片方だけでもよい。知らない欄は読み飛ばす。`version` が 1 でない file・`items` の無い file・項が在るのに 1 件も形の合わない file は使わない（下の「読めない時」と同じ）。
- **読む時**: 起きた時に 1 度、その後は 10 分ごと（替わっていなければ、中身は送られない。`ETag` と `If-None-Match`）。読めなければ 1 分後にまた読む。API の問いでは読みに行かず、起動も答えも待たせない。1 度の読みは 10 秒で諦め、転送（3xx）には従わない。
- **読めない時**: 前に読めた解説を使い続ける。1 度も読めていなければ、解説を添えない。記録（`container logs`）には、読めなくなった時と、また読めた時に 1 行ずつ出す。読んだ物は memory にだけ持つので、起こし直すと読み直す。
- **上限**: file は 256 KiB・200 件・添える形で 64 KiB まで。超えた file は使わない（読めない時と同じ）。解説は 1 行にして、200 字で切る。
- 字の無い項・形の違う項は、その項だけを捨てる。`page` と `url` は、file と同じ origin の物だけを使う（違えば link だけを捨てる）。

## 初めて起こす

```sh
container system dns list                    # domain box が出るか（出なければ、次の 1 行。管理者のパスワードを聞かれる）
sudo container system dns create box         # 無い host でだけ
container image pull ghcr.io/uraitakahito/castlist:v7.4.0
container image inspect ghcr.io/uraitakahito/castlist:v7.4.0 | grep -o '"digest" *: *"sha256:[0-9a-f]*"'   # release の digest がこの中にあるか
container volume create castlist-data-v1
container run -d --name castlist.box -p 127.0.0.1:8802:8080 -v castlist-data-v1:/data -m 200M -c 1 ghcr.io/uraitakahito/castlist:v7.4.0
```

- domain `box` が無いと、castlist は `127.0.0.1` では答えるが、同じ network の container（置き場の artifact-shelf・メッセージの記録の message-records・画面の lightboard）からは名 `castlist.box` で引けない（時間切れになる。上の「container の名と、届く所」）。
- roster を使う環境なら、roster の `roster setup`（[運用の「新しい環境の準備」](https://uraitakahito.github.io/roster/operations/#新しい環境の準備roster-setup)）が、domain `box` から順に、castlist と roster の要るほかの container も作る（打つのは HUMAN。管理者のパスワードを聞くのは box が無い時だけ）。
- digest の見方: `container image list` に出る digest は、Apple Container が付ける別の値。release の digest は、`container image inspect` の `variants` の中の `digest` に出る。
- `container volume create` は初めての時だけ。2 度目からは、volume はもうある。
- 起きる時に、まだ当てていない移行の SQL（`crates/server/migrations/`）を DB に当てる。

> [!WARNING]
> `-p` には必ず `127.0.0.1:` を書く。`-p 8802:8080` と書くと LAN に開く。

## 止める・起こし直す

```sh
container stop castlist.box
container start castlist.box
```

- host を起こし直すと止まったままになる。`container system start` の後に `container start castlist.box` を打ち、「確かめる」をする。

## 確かめる

1. `container list` で `castlist.box` が `running`。
2. `curl -s http://127.0.0.1:8802/healthz` が `{"status":"ok","version":"<version>","now":"…"}` を返す（`version` が起こしたバージョン）。
3. `lsof -nP -iTCP:8802 -sTCP:LISTEN` が `127.0.0.1:8802` だけを出す（`*:` で始まる行があれば LAN に開いている）。
4. `container logs castlist.box` の頭の 2 行が、前回の終わり方（`previous: …`。下の「落ちた後に調べる」）と、`castlist <version> listen=0.0.0.0:8080 db=/data/castlist.db` で終わる行（0.3.0 から、どの行も頭に時刻と `INFO` などの重さが付く）。
5. `curl -s -o /dev/null -w '%{http_code}\n' 'http://127.0.0.1:8802/api/timeline?from=9000-01-01T00:00:00Z'` が `200` を返す（API が答える）。画面は castlist に無いので、セッションは lightboard の時系列の画面（`http://127.0.0.1:8803/timeline`）で見る。
6. ほかの container から名 `castlist.box` が引ける（Apple Container の時。名で呼ぶ artifact-shelf・message-records・lightboard などのため）。起こし直した後は、host の port が戻っても、DNS が新しい IP を答えるまで 1 分を超えることがある（2026-12-25 に、ほかの container の起こし直しで約 76 秒）。下の 2 行目が、`container list` に出る `castlist.box` の IP を返せば引けた。何も返らない・前の IP が返る間は、10 秒ほど置いて打ち直す。3 分を過ぎても返らなければ、バージョンは戻さない（作り直すと同じ待ちがまた起きる）。`container system dns list` に `box` が在るかと、名で呼ぶ側がつながるかを見て、つながらなければ落ちとして知らせる（roster を使う host では `roster ask tpm`）。

   ```sh
   container network inspect default | grep ipv4Gateway   # DNS の番地（status.ipv4Gateway）
   dig +short @<dns-address> castlist.box
   ```

## 落ちた後に調べる

0.3.0 から、castlist は自分の終わり方と、時刻つきの記録を volume の `/data/logs/` に残す。`container logs` は container を起こし直すと頭から書き直されるが、こちらは起こし直しても、バージョンを上げても残る。

| file | 中身 | 上限 |
|---|---|---|
| `server.log`・`server.log.1`〜`server.log.3` | 時刻（UTC）つきの行。`container logs` に出る行と、問い合わせごとの 1 行（method・path・status・かかった時間） | 1 つ 1 MiB、合わせて 4 MiB。超える前に回し、一番古い物を消す |
| `runs.log` | 終わり方の印。起きた・止める合図を受けた・閉じ終えた・panic・誤りで終わった、を 1 行ずつ | 64 KiB。超える前に、古い半分を落とす |
| `alive` | 生きている印の時刻。30 秒ごとに上書きする | 数十 byte |

読むのは `curl -s http://127.0.0.1:8802/api/logs`（止めなくてよい。印と記録を、古い順の字で返す。[API](api.md) の「操作」の手の道）。これは AI のメンバーも打てる。

castlist が起きない時は、止めたまま、volume を別の container に付けて読む（volume は、動いている container と同時には付けられない）:

```sh
container run --rm -v castlist-data-v1:/data docker.io/library/rust:1.100.0-alpine sh -c 'cat /data/logs/runs.log; tail -n 200 /data/logs/server.log'
```

起きるたびに、前回の終わり方を 1 行で出す（`container logs castlist.box` の頭と、`server.log`）。

| 行 | 前回に起きたこと | 次に見る所 |
|---|---|---|
| `previous: none (first start)` | 印が無い。初めて起きた | — |
| `previous: stopped cleanly (…)` | 止める合図を受けて、走っていた問い合わせを終え、閉じ終えた | 誰が止めたかは、castlist からは見えない。host の側の記録を見る |
| `previous: got a stop signal but did not finish (…)` | 止める合図は受けたが、閉じ終える前に切られた | 同じ |
| `previous: panicked (…)` | castlist の中の誤り。行に、場所（file と行の番号）と文が入る | その場所と、`server.log` のその時刻の前の行 |
| `previous: failed (…)` | 起きられずに終わった（DB を開けない・移行に落ちた・待ち受けられない）。行に訳が入る | 行の訳 |
| `previous: no stop mark (…; last alive …)` | 合図も来ず、何も書けずに終わった（SIGKILL・メモリ不足・VM ごと切られた）。`last alive` は最後に生きていた時刻で、落ちたのはその後の 30 秒の内 | `server.log` のその時刻の前の行と、host の側の記録 |

- 4 MiB に入るのは、問い合わせの行でおよそ 2 万行。
- 記録を書けない時（volume が満ちた、など）も castlist は動く。行は捨て、`container logs` には、書けなくなった時と戻った時に 1 行ずつ出る。
- DB のバックアップに、記録は入らない。

## DB のバックアップを取る

**バージョンを上げる前と、volume に触る前**に取る。動かしたまま取れる（[API](api.md) の「操作」の手の道 `GET /api/backup`）。

```sh
mkdir -p -m 700 ~/castlist-backups
B=~/castlist-backups/castlist-backup-$(date +%Y%m%d-%H%M).db
(umask 077 && curl -fsS -o "$B" http://127.0.0.1:8802/api/backup)
sqlite3 "$B" 'select count(*) from events'    # 開けて、件数が合うか（表 events は、どのバージョンでも同じ名）
```

- 置き場は `~/castlist-backups/`（無ければ本人だけが入れる 700 で作る）。file は `umask 077` で、作る時から本人だけが読める 600 にする（中身はメンバーの作業の記録）。roster の `roster castlist upgrade` が取る写しも、同じ置き場に 600 で作る。
- 名に日時を入れるのは、バックアップを取り直した時に前の物を上書きしないため。
- バックアップには台帳のすべて（セッション・付随する id・出来事・線・model と effort）が入る。この repo にも CI にも置かない（`.gitignore` と `.dockerignore` が `*.db` を外す）。

## バージョンを上げる

roster で動かす環境では、roster の DevOps Engineer メンバーが `roster castlist upgrade` で上げる（下の 2〜5 を命令がする。移行が足されたバージョンは TPM メンバーに相談してから `--migrate`。手順は roster の docs の「[castlist のバージョンを上げる](https://uraitakahito.github.io/roster/operations/#castlist-のバージョンを上げる)」）。手で上げる時と、命令が戻せずに止まった時は、下のとおり。

1. [CHANGELOG.md](https://github.com/uraitakahito/castlist/blob/main/CHANGELOG.md) で、API と移行の SQL が変わるかを見る（移行が足されたバージョンは、当てた後に前のバージョンへ戻せない）。
2. 新しいバージョンの image を pull し、digest を release の値と見比べる（「初めて起こす」の初めの 2 行のバージョンを替えて打つ）。
3. 「DB のバックアップを取る」をする。移行が足されたバージョンなら、取ったバックアップの写しで新しいバージョンを先に試す（写しを別の folder に置き、新しいバージョンの binary か image を別の口で、その写しを `CASTLIST_DB` にして起こす。移行が流れて起き、数が前と同じかを見る。試しの物は消す）。
4. 止めて、container を消し、新しいバージョンで起こす。volume はそのまま付くので、data は残る。

   ```sh
   container stop castlist.box
   container rm castlist.box
   container run -d --name castlist.box -p 127.0.0.1:8802:8080 -v castlist-data-v1:/data -m 200M -c 1 ghcr.io/uraitakahito/castlist:v<新しいバージョン>@sha256:<release の digest>
   ```

   image は tag と digest を並べて名指す（2 で見比べた後に tag が別の image へ動いても、digest の合わない image では起きない。roster の `roster setup --check` が出す 1 行と同じ形）。

   0.1.0 の docs の名（`castlist`）で動かしていた時は、初めの 2 行の名を `castlist.box` でなく前の名にして打つ（止めて消すのは前の名の container）。3 行目からは新しい名。

   作り直した container の名 `castlist.box` が、ほかの container から引ける DNS に新しい IP で載るまで、1 分ほど、長いと 1 分を超えてかかる（2026-12-05 に 2 度とも約 1 分。台帳 #1061）。その間、castlist を名で呼ぶ置き場（artifact-shelf）は castlist につながらず、roster の `page put`・`ask review` が 503 で止まる。5 の「確かめる」の 6 で、名が新しい IP を返すまで待つ。

5. 「確かめる」をする。駄目なら、`container stop castlist.box`・`container rm castlist.box` の後、前のバージョンで `container run` を打つ（移行が足されていなければ、同じ volume で起きる。足されていたら、3 のバックアップからリストアする）。1.0.0 より前のバージョンへは戻せない（[release を出す](release.md) の「切り替え（済み）」）。
6. 古い image は `container image delete` で消す。

## バックアップからリストアする

volume を失った・DB が壊れた時。リストアする間、castlist は答えない。

```sh
container stop castlist.box
container run --rm -v castlist-data-v1:/data -v "$HOME/castlist-backups:/in:ro" docker.io/library/rust:1.100.0-alpine sh -c 'rm -f /data/castlist.db-wal /data/castlist.db-shm && cp /in/castlist-backup-<日時>.db /data/castlist.db'
container start castlist.box
```

- 動かす image は空で `cp` も無いので、file を volume に入れる時だけ、shell のある image を借りる（上は `Containerfile` の build の段と同じ物。何でもよい）。
- 起こしたら「確かめる」をする。

## volume を消す

> [!CAUTION]
> `container volume delete castlist-data-v1` は、**台帳（セッション・出来事・線・model と effort のすべて）を消す**。足すだけの記録なので、ほかに控えは無い。リストアできるのは、前に取ったバックアップからだけ。
>
> volume を消すのは HUMAN だけで、消す前に「DB のバックアップを取る」をする。AI のメンバーは消さない（`human-only` で断られる）。
