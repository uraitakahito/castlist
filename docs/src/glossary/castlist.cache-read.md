<!-- glossary: castlist.cache-read 版 0.6 sha256:e6474055d1df（書き出した物。直すのは OpenMetadata で） -->
## cache 読み {#cache-read}

[図](#fig-call)の左の分。1 つの API リクエストで、Claude Code が model に送った会話のうち、前のリクエストまでに送って model の側の cache（取り置き）に入っていた分のトークン。Claude Code はリクエストを送るたびに会話を頭からみな送り直すが、cache にある分は model の側が取り置きから読むだけで済むので、単価は入力よりずっと安い。ふつうは、前のリクエストで送った分（前のリクエストの cache 読み ＋ cache 書き）とほぼ同じ。API の `cacheReadTokens`。

別名: cacheReadTokens
