<!-- glossary: castlist.session 版 1.3 sha256:0b49c588dcaf（書き出した物。直すのは OpenMetadata で） -->
## セッション {#session}

castlist の台帳に載る、動き手の 1 つ。AI のセッションは Claude Code の session 1 つ（起動 1 回）で、`/clear` と fork で新しいセッションに替わり、resume（続きから開く）では同じセッションが続く。人（Product Manager）も 1 つのセッション。本当の id（UUID）と名（接頭辞と番号を `.` でつないだ形。例: `se.1`・`pm.1`）は castlist が出す。英語は session。

- **メンバー 1 人が、いくつものセッションをこなす**: roster が起こして役割を 1 つ受け持つ [メンバー](https://uraitakahito.github.io/roster/glossary/#member)は、`/clear` や起こし直しのたびに新しいセッションになる。だから 1 人のメンバーの仕事は、時とともにいくつものセッションに分かれて台帳に載る。
- **替わった時は線でつなぐ**: `/clear` と fork の後の新しいセッションには、前のセッションから「引き継いだ」（`continued`）の線が引かれる。roster は、引き継いだセッションにも同じ課題・同じ役割のラベルを付けて登録するので、ラベルでまとめて引ける。
- **役割とは別**: 役割（Software Engineer など）はセッションのラベルの 1 つ。同じ役割のセッションが、同時にいくつも居ることがある（例: `se.1`・`se.2`）。
- **subagent は分けない**: Claude Code が起こす subagent は、親のセッションの中で動く。subagent が送った [API リクエスト](#api-request)も、親のセッションの行に入る（行は [agent type](#agent-type) で分かれる）。
- **付随する id は別の物**: Claude Code の session id や cmux の workspace は、セッションに「付随する id」で、セッションそのものではない。

| 語 | 英語 | 指す物 |
|---|---|---|
| セッション | session | 台帳に載る動き手の 1 つ（Claude Code の session 1 つか、人 1 人） |
| メンバー | member | roster が起こし、役割を 1 つ受け持つ Claude Code。時とともにいくつものセッションをこなす（roster の語） |
| 役割 | role | セッションのラベルの 1 つ（Software Engineer など） |
| subagent | subagent | Claude Code がセッションの中で起こす子。セッションを分けない |
