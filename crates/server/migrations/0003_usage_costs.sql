-- トークンの使用量の額の内訳（t-p39f）。0002_usage.sql の表に、列を足すだけ（前の行は NULL のまま）。
-- 5 つの列は、行の額（cost_micro_usd）を、トークンの種類（input・output・cache の読み・5 分と 1 時間の cache の書き）ごとに分けた物（100 万分の 1 ドル）。
-- 5 つみな在るか、みな NULL か。在れば和が cost_micro_usd と合う（どちらも API が見る）。送り手が内訳を送らなかった行は NULL。
-- 足すだけの trigger（usage_no_update・usage_no_delete）は、0002_usage.sql の物のまま。
alter table usage add column input_cost_micro_usd integer check(input_cost_micro_usd >= 0);
alter table usage add column output_cost_micro_usd integer check(output_cost_micro_usd >= 0);
alter table usage add column cache_read_cost_micro_usd integer check(cache_read_cost_micro_usd >= 0);
alter table usage add column cache_write_5m_cost_micro_usd integer check(cache_write_5m_cost_micro_usd >= 0);
alter table usage add column cache_write_1h_cost_micro_usd integer check(cache_write_1h_cost_micro_usd >= 0);
