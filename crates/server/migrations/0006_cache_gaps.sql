-- 取り置きの間（AI-75。castlist 3.2.0 から）。0001_init.sql の表と同じ決まり（足すだけ・seq・外のキーは restrict・strict）。
-- 1 行 = アクター 1 人の、要求 1 つの前の取り置き（prompt の cache）の間と、当たったか外れたか。
-- id は送り手の id で、body_hash は本文の写し（同じ id で違う本文なら 409）。issuer は出し手（by を引いた出し手）。
-- at は要求の時刻（送り手の時計）。received_at と同じ形（UTC・ミリ秒まで・24 字）で残すので、字の順が時刻の順になる。
-- 受けた時刻より 5 分を越えて後の物は、API が断る。
-- model は送られた model の名の字（models の表は引かない）。agent は subagent の種類の名で、本会話は NULL。
-- gap_ms は前の要求からの間（ミリ秒）。context_tokens は文脈の大きさ（同じ model の 1 つ前の要求が取り置きから読んだ token と書いた token（5 分・1 時間）の和）。cache_* は要求の答えの usage の数。
-- result は hit（取り置きを読めた）か miss（書き直した）。after_compaction は圧縮の直後の要求か（0・1）。
-- write_cost_micro_usd は取り置きを書いた額（100 万分の 1 USD）。
create table cache_gaps(
  seq                   integer primary key autoincrement,
  id                    text not null unique,
  issuer                text not null check(length(issuer) >= 1),
  actor_id              text not null references actors(id) on delete restrict on update restrict,
  at                    text not null,
  model                 text not null check(length(model) >= 1),
  agent                 text check(agent is null or length(agent) >= 1),
  gap_ms                integer not null check(gap_ms >= 0),
  context_tokens        integer not null check(context_tokens >= 0),
  cache_read_tokens     integer not null check(cache_read_tokens >= 0),
  cache_write_5m_tokens integer not null check(cache_write_5m_tokens >= 0),
  cache_write_1h_tokens integer not null check(cache_write_1h_tokens >= 0),
  result                text not null check(result in ('hit', 'miss')),
  after_compaction      integer not null check(after_compaction in (0, 1)),
  write_cost_micro_usd  integer not null check(write_cost_micro_usd >= 0),
  sent_at               text not null,
  received_at           text not null,
  clock_skew            integer not null check(clock_skew in (0, 1)),
  body_hash             text not null
) strict;
-- アクターごとに、受けた順で引く。
create index cache_gaps_actor on cache_gaps(actor_id, seq);
-- 要求の時刻の窓（from <= at < to）で引く。
create index cache_gaps_at on cache_gaps(at);

-- 足すだけ（0001_init.sql の trigger と同じ）。
create trigger cache_gaps_no_update before update on cache_gaps begin select raise(abort, 'append-only: cache_gaps'); end;
create trigger cache_gaps_no_delete before delete on cache_gaps begin select raise(abort, 'append-only: cache_gaps'); end;
