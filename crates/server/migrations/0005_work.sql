-- 仕事の出来事（t-ytmq。castlist 3.1.0 から）。0001_init.sql の表と同じ決まり（足すだけ・seq・外のキーは restrict・strict）。
-- 1 行 = アクター 1 人の、課題（key）の上の仕事の出来事 1 つ。種類（kind）は review・done・merged・incident。
-- id は送り手の id で、body_hash は本文の写し（同じ id で違う本文なら 409）。issuer は出し手（by を引いた出し手）。
-- occurred_at は出来事の起きた時刻（送り手の時計）。received_at と同じ形（UTC・ミリ秒まで・24 字）で残すので、
-- 字の順が時刻の順になる。受けた時刻より 5 分を越えて後の物は、API が断る。
-- 種類ごとの欄の決まり（API も見る。表も断る）:
--   verdict は review に要り、ほかでは NULL。round・light は review だけ。target は review・merged だけ。
--   target_kind は target と一緒にだけ。incident_type は incident に要り、ほかでは NULL。tags は incident だけ。
-- light は真偽（0・1）。tags は印の JSON の配列の字（送られた並び）。
create table work(
  seq           integer primary key autoincrement,
  id            text not null unique,
  issuer        text not null check(length(issuer) >= 1),
  actor_id      text not null references actors(id) on delete restrict on update restrict,
  kind          text not null check(kind in ('review', 'done', 'merged', 'incident')),
  occurred_at   text not null,
  key           text not null check(length(key) >= 1),
  verdict       text check(verdict is null or verdict in ('approve', 'concerns', 'reject', 'not-assessed')),
  round         integer check(round is null or round >= 1),
  light         integer check(light is null or light in (0, 1)),
  target        text check(target is null or length(target) >= 1),
  target_kind   text check(target_kind is null or target_kind in ('page', 'pr')),
  incident_type text check(incident_type is null or incident_type in ('reliability', 'safety', 'efficiency')),
  tags          text check(tags is null or (json_valid(tags) and json_type(tags) = 'array')),
  sent_at       text not null,
  received_at   text not null,
  clock_skew    integer not null check(clock_skew in (0, 1)),
  body_hash     text not null,
  check((kind = 'review') = (verdict is not null)),
  check(kind = 'review' or (round is null and light is null)),
  check(kind in ('review', 'merged') or target is null),
  check(target is not null or target_kind is null),
  check((kind = 'incident') = (incident_type is not null)),
  check(kind = 'incident' or tags is null)
) strict;
-- アクターごとに、受けた順で引く。
create index work_actor on work(actor_id, seq);
-- 起きた時刻の窓（from <= occurred_at < to）で引く。
create index work_occurred on work(occurred_at);

-- 足すだけ（0001_init.sql の trigger と同じ）。
create trigger work_no_update before update on work begin select raise(abort, 'append-only: work'); end;
create trigger work_no_delete before delete on work begin select raise(abort, 'append-only: work'); end;
