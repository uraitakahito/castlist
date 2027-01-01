-- セッションの外へ書く課題の名（roster の t-ga44。castlist 7.3.0 から）。0009_sessions.sql の表に、列を足すだけ（前の行は NULL のまま。行は書き替えない）。
-- sessions.external_key: roster が git の branch の頭・PR の題に書く課題の名（Jira の `ABC-12` か GitHub の `owner/repo#12`）。
--   名簿の Key（ラベル `tpm.key`。例 `local-12`）とは別に持つ。登録で送られた時だけ、新しく作る時に書く（ラベル・cli と同じ）。
--   形は API が見る（定義の ExternalKey）。ここでは長さと字の種類だけを見る。
-- view（0009_sessions.sql）は列を名指すので、作り直さない。足すだけの trigger（sessions_no_update・sessions_no_delete）も、前のまま。
-- 当てた後は、7.2.x までの image は、この DB を断る（後のバージョンの移行を当てた DB）。
alter table sessions add column external_key text check(external_key is null or (length(external_key) between 1 and 100 and external_key not glob '*[^A-Za-z0-9_./#-]*'));
