-- 道具の呼びとリクエスト（AI-60。castlist 3.2.0 から）。0001_init.sql の表と同じ決まり（足すだけ・seq・strict）。
-- 1 行 = Claude Code が OTLP で送った出来事 1 つ（tool_result は kind = 'tool'、api_request は kind = 'request'）。
-- 受け口（POST /v1/logs）が、許した属性だけを、決まった形に直して残す。会話の中身・命令・path・アカウント・id は残さない。
-- session_id は会話の id。アクターは持たず、読む時に結び付き claude.session（その値を初めに持ったアクター）で引く。
-- event_seq は送り手の process の中の通し番号。at は出来事の時刻（UTC・ミリ秒まで・24 字）。
-- 同じ出来事は (session_id, at, event_seq, kind) で見分け、2 度来ても 1 行にする（insert … on conflict do nothing）。
-- tool の行: tool は道具の名（英数字と _ の 64 字まで。mcp__ で始まる物は mcp、形に合わない物は other）。
--   from_code は呼びの id の頭が repl_ か toolu_cc_ か（JavaScript の中の呼び。id は残さない）。
--   success は出来たか。input_bytes・result_bytes は入りと結果の大きさ（byte）。
-- request の行: model は model の名（英数字と . _ - [ ] の 64 字まで。合わない物は other）。
--   query_source・effort・speed は決まった語に畳んだ物。
-- duration_ms は長さ（ミリ秒）。どちらの行にも在りうる。
create table tool_events(
  seq          integer primary key autoincrement,
  session_id   text not null check(length(session_id) between 1 and 128 and session_id not glob '*[^A-Za-z0-9-]*'),
  event_seq    integer not null check(event_seq >= 0),
  at           text not null check(length(at) = 24),
  kind         text not null check(kind in ('tool', 'request')),
  tool         text check(tool is null
                          or (length(tool) between 1 and 64 and tool not glob '*[^A-Za-z0-9_]*')),
  from_code    integer check(from_code is null or from_code in (0, 1)),
  success      integer check(success is null or success in (0, 1)),
  duration_ms  integer check(duration_ms is null or duration_ms >= 0),
  input_bytes  integer check(input_bytes is null or input_bytes >= 0),
  result_bytes integer check(result_bytes is null or result_bytes >= 0),
  model        text check(model is null
                          or (length(model) between 1 and 64 and model not glob '*[^]A-Za-z0-9._[-]*')),
  query_source text check(query_source is null
                          or query_source in ('main', 'subagent', 'compact', 'auxiliary', 'other')),
  effort       text check(effort is null
                          or effort in ('low', 'medium', 'high', 'xhigh', 'max', 'other')),
  speed        text check(speed is null or speed in ('normal', 'fast', 'other')),
  received_at  text not null,
  -- 種類ごとに、在る列と無い列。
  check(kind != 'tool' or (tool is not null and from_code is not null and success is not null
                           and model is null and query_source is null and effort is null and speed is null)),
  check(kind != 'request' or (model is not null and query_source is not null
                              and tool is null and from_code is null and success is null
                              and input_bytes is null and result_bytes is null)),
  -- 同じ出来事の鍵。頭の (session_id, at) は、会話ごとに時刻で引く索引も兼ねる。
  unique(session_id, at, event_seq, kind)
) strict;
-- 出来事の時刻の窓（from <= at < to）で引く。
create index tool_events_at on tool_events(at);

-- 足すだけ（0001_init.sql の trigger と同じ）。
create trigger tool_events_no_update before update on tool_events begin select raise(abort, 'append-only: tool_events'); end;
create trigger tool_events_no_delete before delete on tool_events begin select raise(abort, 'append-only: tool_events'); end;
