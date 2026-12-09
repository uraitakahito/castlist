<!-- glossary: castlist.actor 版 0.9 sha256:3f9eef6c8aed（書き出した物。直すのは OpenMetadata で） -->
## アクター {#actor}

castlist の台帳に載る、動き手の 1 つ。AI のアクターは Claude Code の session 1 つ（起動 1 回）で、`/clear` と fork で新しいアクターに替わり、resume（続きから開く）では同じアクターが続く。人（Product Manager）も 1 つのアクター。本当の id（UUID）と名（接頭辞と番号を `.` でつないだ形。例: `se.1`・`pm.1`）は castlist が出す。英語は actor。

- **替わった時は線でつなぐ**: `/clear` と fork の後の新しいアクターには、前のアクターから「引き継いだ」（`continued`）の線が引かれる。roster は、引き継いだアクターにも同じ課題・同じ役割のラベルを付けて登録するので、ラベルでまとめて引ける。
- **役割とは別**: 役割（Software Engineer など）はアクターのラベルの 1 つ。同じ役割のアクターが、同時にいくつも居ることがある（例: `se.1`・`se.2`）。
- **subagent は分けない**: Claude Code が起こす subagent は、親のアクターの中で動く。subagent が送った [API リクエスト](#api-request)も、親のアクターの行に入る（行は [agent type](#agent-type) で分かれる）。
- **付随する id は別の物**: Claude Code の session の id や cmux の workspace は、アクターに「付随する id」で、アクターそのものではない。

| 語 | 英語 | 指す物 |
|---|---|---|
| アクター | actor | 台帳に載る動き手の 1 つ（Claude Code の session 1 つか、人 1 人） |
| 役割 | role | アクターのラベルの 1 つ（Software Engineer など） |
| subagent | subagent | Claude Code がアクターの中で起こす子。アクターを分けない |

別名: actor・actors
