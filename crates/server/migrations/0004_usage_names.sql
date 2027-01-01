-- トークンの使用量の列の名を、API の名（3.0.0 から apiRequestCount・peakTotalInputTokens）にそろえる（t-m4kv）。
-- 1. 列 turns を api_request_count に、max_context を peak_total_input_tokens にする（SQLite 3.25 から。列の CHECK の字も一緒に替わる）。
-- 2. buckets の JSON の中の鍵 turns を apiRequestCount にする（段ごとに {"apiRequestCount":…,"bucket":…,"costMicroUsd":…}。
--    鍵の順は今と同じく字の順で、server が新しく足す行の字（body::canonical）と同じ。並びは bucket の順を名指す（SQLite 3.44 から））。
--    前の行を書き替えるので、足すだけの trigger usage_no_update を 1 度外し、同じ字で付け直す（Product Manager の答え: t-m4kv confirm-1 の項目 2 の c）。
--    usage_no_delete には触らない。本文の写し（body_hash）は列と別の字なので、書き替えない（前に受けた行の送り直しは 200 のまま）。
-- sqlx は移行 1 つを 1 つの transaction で流し、server は移行を流し終えてから口を開く（main.rs）ので、この間に新しい行は来ない。
-- 落ちれば transaction ごと戻る（DB は 0003 の形のまま）。当てた後は、2.5.0 までの image は、この DB を断る（後のバージョンの移行を当てた DB）。
drop trigger usage_no_update;
alter table usage rename column turns to api_request_count;
alter table usage rename column max_context to peak_total_input_tokens;
update usage set buckets = (
  select json_group_array(
    json_object(
      'apiRequestCount', json_extract(e.value, '$.turns'),
      'bucket', json_extract(e.value, '$.bucket'),
      'costMicroUsd', json_extract(e.value, '$.costMicroUsd')
    ) order by json_extract(e.value, '$.bucket')
  )
  from json_each(usage.buckets) as e
);
create trigger usage_no_update before update on usage begin select raise(abort, 'append-only: usage'); end;
