<!-- glossary: castlist.api-request 版 2.4 sha256:9e0ee31b28cc（書き出した物。直すのは glossary-server の提案で） -->
## API リクエスト {#api-request}

Claude Code が Anthropic の API（model を動かすサーバーの窓口）へ送る頼み 1 つ（1 回の呼び出し）。英語は API request で、略して「リクエスト」と書く。API はリクエスト 1 つにレスポンスを 1 つ返し、そのリクエストで使ったトークンの数（usage）はレスポンスに付く。castlist の数（トークン・額・total input tokens）は、このレスポンスの数をリクエストごとに数えて、行にまとめる。前の名は「回」（「model の呼び出し 1 つ」「答え 1 つ」とも書いた）。API の `apiRequestCount`（DB の列 `api_request_count`）は、行にまとめた API リクエストの数（3.0.0 から。前の名は `turns`）。

- **リクエストで送る物**: 決まり（system。Claude Code と skill の指示）・使える道具（命令）の一覧・それまでの会話のすべて（[プロンプト](#prompt)・前のレスポンス・命令の結果を、頭から）・設定（model の名・レスポンスの長さの上限・考える量など）。
- **レスポンスで返る物**: メッセージ 1 つ（考え・人への字・命令の頼みのどれか、またはいくつか）と、使ったトークンの数。命令を動かすのは Claude Code で、model は命令を頼むだけ。Claude Code は頼まれた命令を動かし、結果を会話に足して次のリクエストを送る。
- **プロンプト 1 つは、API リクエスト 1 つではない**: Claude Code は、人の頼み（プロンプト）1 つを片付ける間に、リクエストを何度も送る。メッセージが「この file を読む」「この命令を動かす」なら、Claude Code はそれを動かし、結果を会話に足してまた送る。メッセージが命令の無い字だけになるまでくり返すので、プロンプト 1 つでリクエストが数十になることもある（[下の図](#fig-request)）。
- **subagent のリクエストも数える**: Claude Code が起こした subagent が送ったリクエストも、1 つずつ数える（行は [agent type](#agent-type)（欄 `agent`）で分かれる）。subagent は Claude Code の session の中で動き、自分の会話でリクエストを送る。castlist の行はセッション（Claude Code の session 1 つ）ごとで、subagent の分も同じセッションの行に入る。ふつうの subagent は Claude Code の本体の会話（main）を受け継がず、任された仕事の字から自分の会話を始めるので、subagent のリクエストの total input tokens は main のものより小さいことが多い（fork で起こした subagent（agent type `fork`）は main の会話を受け継ぐので、初めから main と同じほど大きい）。
- **記録の行の数ではない**: メッセージ 1 つは、Claude Code の会話の記録の中で、考え・人への字・命令ごとに何行かに分かれる。roster はメッセージの id（`message.id`）で 1 つにして、1 つのリクエストと数える。命令の結果の行（`user` の行）や、そのほかの行は数えない。
- **数えるのは、記録にメッセージとして残った物**: roster が見るのは会話の記録だけなので、記録にメッセージとして残らないリクエストは数えない。Claude Code が裏で送るリクエスト（会話の題を付けるなど）はレスポンスが返っても記録に残らないので、その分のトークンと額は入らない。Claude Code が中で出し直した、落ちたリクエストも記録に残らず、数えない。
- **前の名 `turns`**: 英語の turn は、文書によって人の頼み 1 つ・API リクエスト 1 つ・会話の 1 発言のどれも指すので、castlist の字では使わない。API と DB の欄の名も、3.0.0 で `turns` から `apiRequestCount`・`api_request_count` に替えた。

| 語 | 英語 | 指す物 |
|---|---|---|
| API リクエスト（リクエスト） | API request | Claude Code が送る頼み 1 つ（1 回の呼び出し）。castlist が数える単位（使ったトークンの数はレスポンスに付く） |
| レスポンス | response | model が返す側 |
| メッセージ | message | レスポンスの中身の物（考え・字・命令）。id は `message.id` |
| プロンプト | prompt | 人の頼み 1 つ。片付ける間に、リクエストがいくつも送られる |

別名: API request・request・リクエスト・回
