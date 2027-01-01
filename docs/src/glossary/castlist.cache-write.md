<!-- glossary: castlist.cache-write 版 1.2 sha256:94c80c0a7e2f（書き出した物。直すのは glossary-server の提案で） -->
## cache-write {#cache-write}

[図](#fig-call)の真ん中の分。1 つの API リクエストで、Claude Code が model に送った会話のうち、cache に無かった新しい分（ふつうは前のレスポンスのメッセージと、命令の結果）を、次のリクエストのために cache に入れた分のトークン。cache に置いておく長さが 5 分の物と 1 時間の物があり、単価が違う。API の `cacheWrite5mTokens`（5 分）・`cacheWrite1hTokens`（1 時間）。

別名: cacheWrite1hTokens・cacheWrite5mTokens
