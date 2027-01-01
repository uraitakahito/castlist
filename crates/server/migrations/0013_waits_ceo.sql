-- 待ちの種類に ceo を足す（t-pdu8。castlist 6.5.0 から）。利用者の役職名を Product Manager から CEO に替える段 C1 で、
-- 送り手（roster）が C2 から送る ceo を受けるため。pm は同じ意味の前の名として受け続ける（行の値は替えない）。
-- SQLite は列の CHECK を替えられないので、表 waits を作り直して行を写す。
-- 1. 足すだけの trigger（waits_no_update・waits_no_delete）を外す（2 の名替えで中の表の名が替わり、前の表と一緒に消えるため）。
-- 2. 前の表の名を waits_old に替える（unique の自動の索引と sqlite_sequence の行の名も一緒に替わる）。waits を指す外のキーは無い。
-- 3. 0011_waits.sql と同じ字で waits を作る（違うのは kind の CHECK に 'ceo' を足した所だけ。名で作るので、
--    sqlite_master の字も 0011 の字と CHECK のほかは同じ）。
-- 4. 行を seq の順に、seq も id も n も時刻もそのまま写す。autoincrement の続き（sqlite_sequence）は前の表の値を引き継ぐ
--    （移しの後に足す行の seq は、前の表のどの seq よりも大きい）。
-- 5. 前の表を消し、足すだけの trigger を 0011 と同じ字で付け直す。
-- 本文の写し（body_hash）も写すので、前に受けた待ちの送り直しは 200 のまま。
-- sqlx は移行 1 つを 1 つの transaction で流し、server は移行を流し終えてから口を開く（main.rs）ので、この間に新しい行は来ない。
-- 落ちれば transaction ごと戻る（DB は 0012 の形のまま）。当てた後は、6.4.x までの image は、この DB を断る（後のバージョンの移行を当てた DB）。
drop trigger waits_no_update;
drop trigger waits_no_delete;

alter table waits rename to waits_old;

create table waits(
  seq         integer primary key autoincrement,
  id          text not null unique,
  issuer      text not null check(length(issuer) >= 1),
  session_id  text not null references sessions(id) on delete restrict on update restrict,
  n           integer not null check(n >= 1),
  kind        text not null check(kind in ('work', 'pm', 'ceo', 'tpm', 'review', 'lead', 'other')),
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

insert into waits(seq, id, issuer, session_id, n, kind, text, hand, changed_at, sent_at, received_at, clock_skew, body_hash)
select seq, id, issuer, session_id, n, kind, text, hand, changed_at, sent_at, received_at, clock_skew, body_hash
from waits_old order by seq;

-- 前の表に行を足したことが無ければ、どちらの行も無い（何もしない）。
update sqlite_sequence set seq = (select o.seq from sqlite_sequence o where o.name = 'waits_old')
where name = 'waits' and exists (select 1 from sqlite_sequence o where o.name = 'waits_old');

drop table waits_old;

-- 足すだけ（0001_init.sql の trigger と同じ）。
create trigger waits_no_update before update on waits begin select raise(abort, 'append-only: waits'); end;
create trigger waits_no_delete before delete on waits begin select raise(abort, 'append-only: waits'); end;
