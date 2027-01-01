<!-- glossary: castlist.cache-read 版 1.5 sha256:6ab29170afd5（書き出した物。直すのは glossary-server の提案で） -->
## cache-read {#cache-read}

[図](#fig-call)の左の分。1 つの API リクエストで、Claude Code が model に送った会話のうち、前のリクエストまでに送って model の側の cache に入っていた分のトークン。Claude Code はリクエストを送るたびに会話を頭からみな送り直すが、cache にある分は model の側が cache から読むだけで済むので、単価は input-tokens よりずっと安い。ふつうは、前のリクエストで送った分（前のリクエストの cache-read ＋ cache-write）とほぼ同じ。API の `cacheReadTokens`。

別名: cacheReadTokens
