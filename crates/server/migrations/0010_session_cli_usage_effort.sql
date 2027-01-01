-- セッションを動かす CLI と、トークンの使用量の effort（AI-82）。0009_sessions.sql の表に、列を足すだけ（前の行は NULL のまま。行は書き替えない）。
-- sessions.cli: セッションを動かす AI の CLI の名（`claude`・`codex` など。字の形は model・effort の名と同じ）。登録で送られた時だけ、新しく作る時に書く。
--   NULL の行（前に作った行・送られなかった行）は、読む時に鍵の付随する id の種類（`claude.session`・`codex.session`）から引く（db.rs の cli_sql!）。
-- usage.effort_id: その区間の API リクエストの effort（efforts の表を指す）。送り手が送らなかった行は NULL（画面では「記録なし」）。
-- view（0009_sessions.sql）は列を名指すので、作り直さない。足すだけの trigger（sessions_no_update・usage_no_update など）も、前のまま。
-- 当てた後は、6.0.x までの image は、この DB を断る（後のバージョンの移行を当てた DB）。
alter table sessions add column cli text check(cli is null or (length(cli) between 1 and 64 and cli not glob '*[^a-z0-9.-]*'));
alter table usage add column effort_id integer references efforts(id) on delete restrict on update restrict;
