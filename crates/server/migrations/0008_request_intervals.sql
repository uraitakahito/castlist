-- リクエストの間隔と cache の表の名を、API の名（4.0.0 から PutRequestInterval・intervalMs）にそろえる（t-wbzy）。
-- 1. 足すだけの trigger（cache_gaps_no_update・cache_gaps_no_delete）と索引（cache_gaps_actor・cache_gaps_at）を外す。
-- 2. 表 cache_gaps を request_intervals に、列 gap_ms を interval_ms にする（SQLite 3.25 から。列の CHECK の字も一緒に替わる）。
-- 3. 同じ形の索引と trigger を、新しい名で付け直す（0006 と同じ字。表の名と trigger の誤りの字だけが替わる）。
-- 行は書き替えない。本文の写し（body_hash）は列と別の字で、鍵は前の名（gapMs）のまま組む（body.rs）ので、
-- 前に受けた行の送り直しは 200 のまま。
-- sqlx は移行 1 つを 1 つの transaction で流し、server は移行を流し終えてから口を開く（main.rs）ので、この間に新しい行は来ない。
-- 落ちれば transaction ごと戻る（DB は 0007 の形のまま）。当てた後は、3.3.x までの image は、この DB を断る（後のバージョンの移行を当てた DB）。
drop trigger cache_gaps_no_update;
drop trigger cache_gaps_no_delete;
drop index cache_gaps_actor;
drop index cache_gaps_at;
alter table cache_gaps rename to request_intervals;
alter table request_intervals rename column gap_ms to interval_ms;
-- アクターごとに、受けた順で引く。
create index request_intervals_actor on request_intervals(actor_id, seq);
-- リクエストの時刻の窓（from <= at < to）で引く。
create index request_intervals_at on request_intervals(at);
-- 足すだけ（0001_init.sql の trigger と同じ）。
create trigger request_intervals_no_update before update on request_intervals begin select raise(abort, 'append-only: request_intervals'); end;
create trigger request_intervals_no_delete before delete on request_intervals begin select raise(abort, 'append-only: request_intervals'); end;
