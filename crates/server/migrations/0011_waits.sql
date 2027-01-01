-- メンバーの待ち（t-5f7p。castlist 6.2.0 から）。0001_init.sql の表と同じ決まり（足すだけ・seq・外のキーは restrict・strict）。前の表は替えない。
-- 1 行 = セッション 1 つの、待ちの 1 つの替わり（roster の `roster wait` などが替える、今何をしているか・何を待っているかの短い字）。
-- id は送り手の id で、body_hash は本文の写し（同じ id で違う本文なら 409）。issuer は出し手（by を引いた出し手）。
-- n はセッションごとの待ちの通し番号（送り手が採る）。セッションの最後の待ちは n のいちばん大きい行（受けた順の seq ではない）なので、
--   送り直しで古い待ちが後から届いても前に戻らない。同じセッションの同じ n は 1 行だけ（別の id なら 409）。
-- kind は待ちの種類（work・pm・tpm・review・lead・other）。text は待ちの字（1〜256 字。種類だけの時は NULL）。hand は手待ちか（0・1）。
-- changed_at は送り手が待ちを替えた時刻（送り手の時計）。received_at と同じ形（UTC・ミリ秒まで・24 字）で残す。先の時刻も受ける
--   （送り直しは長く遅れて届く）。受けた時刻より 5 分を越えて後の物は、読む時に skewed を立てる。
-- 当てた後は、6.1.x までの image は、この DB を断る（後のバージョンの移行を当てた DB）。
create table waits(
  seq         integer primary key autoincrement,
  id          text not null unique,
  issuer      text not null check(length(issuer) >= 1),
  session_id  text not null references sessions(id) on delete restrict on update restrict,
  n           integer not null check(n >= 1),
  kind        text not null check(kind in ('work', 'pm', 'tpm', 'review', 'lead', 'other')),
  text        text check(text is null or length(text) between 1 and 256),
  hand        integer not null check(hand in (0, 1)),
  changed_at  text not null,
  sent_at     text not null,
  received_at text not null,
  clock_skew  integer not null check(clock_skew in (0, 1)),
  body_hash   text not null,
  -- セッションごとに、n の大きい順で最後の待ちを引く索引も兼ねる。
  unique(session_id, n)
) strict;

-- 足すだけ（0001_init.sql の trigger と同じ）。
create trigger waits_no_update before update on waits begin select raise(abort, 'append-only: waits'); end;
create trigger waits_no_delete before delete on waits begin select raise(abort, 'append-only: waits'); end;
