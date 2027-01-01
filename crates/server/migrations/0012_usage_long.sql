-- 長い入力の割増（t-6pqc）。0002_usage.sql の表 usage に、列を足すだけ（前の行は NULL のまま。行は書き替えない）。
-- usage.long_request_count: その区間の API リクエストのうち、長い入力の割増の値段で数えた数（送り手の値段の表で数えた物）。
-- usage.long_extra_cost_micro_usd: 割増で余分になった額（割増の額 − 割増でない値段の額。100 万分の 1 ドル）。
-- usage.long_threshold_tokens: その行の model の割増の境（total input tokens がこれを越えると割増）。境の無い model は NULL。
--   数と額は、2 つとも在るか、2 つとも無い。数は行の数以下、額は行の額以下、数が 0 なら額も 0。境は数が在る時だけ在り、数が 1 以上なら要る。
--   送り手が送らなかった行（0012 より前の行も）は、3 つとも NULL（画面では段から数える）。
-- view（0009_sessions.sql）は列を名指すので、作り直さない。足すだけの trigger（usage_no_update など）も、前のまま。
-- 当てた後は、6.3.x までの image は、この DB を断る（後のバージョンの移行を当てた DB）。
alter table usage add column long_request_count integer
    check(long_request_count is null or (long_request_count >= 0 and long_request_count <= api_request_count));
alter table usage add column long_extra_cost_micro_usd integer
    check(long_extra_cost_micro_usd is null or (long_extra_cost_micro_usd >= 0 and long_extra_cost_micro_usd <= cost_micro_usd));
alter table usage add column long_threshold_tokens integer
    check(long_threshold_tokens is null or long_threshold_tokens >= 1);
