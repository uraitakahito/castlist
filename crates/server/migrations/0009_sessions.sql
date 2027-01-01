-- 表と列の名を、API の名（5.0.0 からセッション。前の名は「アクター」）にそろえる（t-2gjz）。
-- 1. tool_events の列 session_id（Claude Code の会話の id）を claude_session_id にする（同じ出来事の鍵 unique(…) と列の CHECK の字も一緒に替わる）。
--    3 で、ほかの表のセッションの列を session_id にするので、同じ名が 2 つの意味にならないよう、先に替える。
-- 2. view（actor_state・actor_current_settings・actor_current_bindings）と、名に actor の付く索引と trigger を外す。
--    ALTER TABLE … RENAME は view と trigger の中の名を書き替えるが、view の列の別名と索引の名は替えないので、外して付け直す。
-- 3. 表 actors を sessions に、列 actor_id を session_id に（labels・bindings・events・settings・usage・work・request_intervals）、
--    links の列 from_actor・to_actor を from_session・to_session にする（列の名替えは SQLite 3.25 から、表の名替えでほかの表の外のキーまで書き替わるのは 3.26 から。外のキー・残す索引・CHECK の字も一緒に替わる）。
-- 4. 同じ形の索引・trigger・view を、新しい名で付け直す（0001〜0008 の最新と同じ字。名と trigger の誤りの字・view の列の別名だけが替わる）。
-- 行は書き替えない。本文の写し（body_hash）は列と別の字なので、前に受けた行の送り直しは 200 のまま。
-- sqlx は移行 1 つを 1 つの transaction で流し、server は移行を流し終えてから口を開く（main.rs）ので、この間に新しい行は来ない。
-- 落ちれば transaction ごと戻る（DB は 0008 の形のまま）。当てた後は、4.x までの image は、この DB を断る（後のバージョンの移行を当てた DB）。
alter table tool_events rename column session_id to claude_session_id;

drop view actor_state;
drop view actor_current_settings;
drop view actor_current_bindings;
drop trigger actors_no_update;
drop trigger actors_no_delete;
drop index actors_received;
drop index actors_skew;
drop index bindings_actor_type;
drop index events_actor_type;
drop index settings_actor;
drop index usage_actor;
drop index work_actor;
drop index request_intervals_actor;

alter table actors rename to sessions;
alter table labels rename column actor_id to session_id;
alter table bindings rename column actor_id to session_id;
alter table links rename column from_actor to from_session;
alter table links rename column to_actor to to_session;
alter table events rename column actor_id to session_id;
alter table settings rename column actor_id to session_id;
alter table usage rename column actor_id to session_id;
alter table work rename column actor_id to session_id;
alter table request_intervals rename column actor_id to session_id;

-- 索引（0001・0002・0005・0008 と同じ字）。
create index sessions_received on sessions(received_at, id);
create index sessions_skew on sessions(clock_skew);
create index bindings_session_type on bindings(session_id, type, seq);
create index events_session_type on events(session_id, type, seq);
create index settings_session on settings(session_id, seq);
-- セッションごとに、受けた順で引く。
create index usage_session on usage(session_id, seq);
create index work_session on work(session_id, seq);
create index request_intervals_session on request_intervals(session_id, seq);

-- 足すだけ（0001_init.sql の trigger と同じ）。
create trigger sessions_no_update before update on sessions begin select raise(abort, 'append-only: sessions'); end;
create trigger sessions_no_delete before delete on sessions begin select raise(abort, 'append-only: sessions'); end;

-- 居るか: 居る・居ないを替える出来事の最新（seq で）。
-- entered・reentered・forked なら居る。cleared・exited・closed なら居ない。
-- 索引を使うよう、どれもセッション 1 つごとの「order by seq desc limit 1」で書く。
create view session_state as
select session_id, presence,
       coalesce(presence in ('entered', 'reentered', 'forked'), 0) as present,
       entered_at, exited_at
from (
  select a.id as session_id,
         (select e.type from events e
          where e.session_id = a.id
            and e.type in ('entered', 'reentered', 'forked', 'cleared', 'exited', 'closed')
          order by e.seq desc limit 1) as presence,
         (select e.received_at from events e
          where e.session_id = a.id and e.type = 'entered'
          order by e.seq limit 1) as entered_at,
         (select e.received_at from events e
          where e.session_id = a.id and e.type in ('cleared', 'exited', 'closed')
          order by e.seq desc limit 1) as exited_at
  from sessions a
);

-- 今の model と effort: セッションごとの settings の最新（seq で）。
create view session_current_settings as
select a.id as session_id, s.seq, m.name as model, f.name as effort, s.source, s.sent_at, s.received_at
from sessions a
join settings s on s.seq = (select s2.seq from settings s2 where s2.session_id = a.id order by s2.seq desc limit 1)
join models m on m.id = s.model_id
join efforts f on f.id = s.effort_id;

-- 今の付随する id: セッションと種類ごとの最新（seq で）。
create view session_current_bindings as
select b.session_id, b.issuer, b.type, b.value, b.is_key, b.sent_at, b.received_at, b.seq
from bindings b
where b.seq = (select b2.seq from bindings b2
               where b2.session_id = b.session_id and b2.type = b.type
               order by b2.seq desc limit 1);
