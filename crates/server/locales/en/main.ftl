# Messages castlist returns to callers (English). Keys are `<where>-<what>`. Japanese lives in ../ja/main.ftl
# (same keys and the same variable names; a test checks both). Wording follows callboard's glossary (docs/src/ui.md).

## Guard layer (src/guard.rs)

guard-host = Only Host 127.0.0.1 or localhost is accepted
guard-origin = Pages in the browser cannot write
guard-timeout-seconds = Took too long ({ $n } s). Wait a moment and send again
guard-timeout-ms = Took too long ({ $n } ms). Wait a moment and send again
guard-too-large = The body is limited to { $mib } MiB
guard-unreadable-body = Cannot read the body

## Errors common to every operation (src/errors.rs)

internal = castlist failed internally (see the log)
busy = Busy. Wait a moment and send again

## Sessions (src/session.rs, lineage.rs, session_settings.rs, register.rs)

session-not-found = Session { $id } does not exist
register-needs-binding = bindings needs at least one entry (the first one is the key)
setting-time-range = time must be a time between year 0001 and year 9999

## Time and filter arguments (src/lib.rs)

time-range = { $name } must be a time between year 0000 and year 9999
only-true = { $name } accepts only true (omit it to not filter)
query-name-removed = the query parameter { $old } was removed in 5.0.0 (old name); use { $new }
sent-at-out-of-range = sentAt is outside the supported time range

## Session search (src/list_sessions.rs)

sessions-need-filter = Give at least one filter (one of label, binding, activeFrom, activeTo, active=true, model, effort, launchedBy, skewed)
sessions-at-needs-binding = at must be given together with binding (to search by active period, use activeFrom and activeTo)
sessions-token-other-order = Pass a nextToken from an answer with the same sort and order

## Page tokens (src/token.rs). One message per search, because word order differs between languages

token-broken = Cannot read nextToken (pass the nextToken from the previous answer unchanged)
token-other-sessions = Cannot read nextToken (it is not a nextToken of the session search)
token-other-events = Cannot read nextToken (it is not a nextToken of the event search)
token-other-settings = Cannot read nextToken (it is not a nextToken of the model and effort search)
token-other-usage = Cannot read nextToken (it is not a nextToken of the usage search)
token-other-work = Cannot read nextToken (it is not a nextToken of the work event search)

## Putting events, links, model and effort, usage, work events (src/event.rs, db.rs, usage.rs, list_usage.rs, work.rs, list_work.rs)

event-detail-object = detail must be a JSON object ({"{"}…{"}"})
ref-not-found = The session in { $field } ({ $ref }) is not among the key bindings of issuer { $issuer }
conflict-event = An event with the same id ({ $id }) already exists with different content
conflict-link = A link with the same id ({ $id }) already exists with different content
conflict-setting = A model and effort record with the same id ({ $id }) already exists with different content
conflict-usage = A token usage record with the same id ({ $id }) already exists with different content
conflict-work = A work event with the same id ({ $id }) already exists with different content
link-same-session = from and to are the same session ({ $session })
link-already-launched = { $session } has already been launched by another link
usage-span-too-long = from and to must be at most 31 days apart
usage-from-after-to = fromAt ({ $fromAt }) must not be after toAt ({ $toAt })
usage-not-same-hour = fromAt ({ $fromAt }) and toAt ({ $toAt }) must be within the same UTC hour (same date and hour)
usage-bucket-twice = buckets has the same bucket ({ $bucket }) twice
usage-bucket-sum = The sum of { $name } in buckets ({ $sum }) does not match the row's { $name } ({ $row })
usage-cost-parts-partial = The cost parts (inputCostMicroUsd, outputCostMicroUsd, cacheReadCostMicroUsd, cacheWrite5mCostMicroUsd, cacheWrite1hCostMicroUsd) must be sent all together or not at all (missing: { $missing })
usage-cost-parts-sum = The sum of the cost parts ({ $sum }) does not match the row's costMicroUsd ({ $row })
usage-long-partial = The long input surcharge (longRequestCount, longExtraCostMicroUsd) must be sent both together or not at all (missing: { $missing })
usage-long-threshold-alone = longThresholdTokens may only be sent together with longRequestCount and longExtraCostMicroUsd
usage-long-over-row = { $name } ({ $value }) exceeds the row's { $rowName } ({ $row })
usage-long-extra-without-count = longExtraCostMicroUsd ({ $extra }) must be 0 when longRequestCount is 0
usage-long-threshold-missing = A row with longRequestCount of 1 or more ({ $count }) needs longThresholdTokens
work-span-too-long = from and to must be at most 31 days apart
work-field-required = A row of kind { $kind } needs { $field }
work-field-not-allowed = { $field } is only for rows of kind { $allowed } (this row is of kind { $kind })
work-target-kind-without-target = targetKind is only sent together with target
work-occurred-in-future = occurredAt ({ $occurredAt }) is more than 5 minutes after the time castlist received it ({ $receivedAt }); send the time it happened by the sender's clock, not a future time

## Cache gaps (PutRequestInterval, GetRequestIntervalFrame)
conflict-request-interval = A cache gap with the same id ({ $id }) already exists with different content
conflict-wait = A wait with the same id ({ $id }) already exists with different content
conflict-wait-n = The session { $by } already has wait number { $n } under another id
request-interval-at-in-future = at ({ $at }) is more than 5 minutes after the time castlist received it ({ $receivedAt }); send the time of the request by the sender's clock, not a future time
request-interval-span-too-long = from and to must be at most 31 days apart

## Usage, event and work frames (GetUsageFrame)
usage-frame-table-unknown = table must be one of usage, events, work
usage-frame-span-too-long = from and to must be at most 366 days apart
usage-frame-next-broken = Cannot read next (pass the next from the previous answer unchanged)
usage-frame-next-other = Cannot read next (it is not a next from an answer of the same table)

## Tool use (POST /v1/logs, GetToolUseFrame)
logs-unsupported-type = Only OTLP/HTTP JSON (Content-Type: application/json) is accepted, not protobuf
logs-unsupported-encoding = Compressed bodies are not accepted (Content-Encoding must be identity)
logs-unreadable-json = The body cannot be read as OTLP JSON (ExportLogsServiceRequest)
logs-rejected = { $count } records were not added: unreadable, or more than 5 minutes after the time castlist received them
tool-use-span-too-long = from and to must be at most 31 days apart
frame-next-broken = Cannot read next (pass the next from the previous answer unchanged)
frame-next-other = Cannot read next (it is not a next from an answer of the same frame with the same from and to)
frame-next-changed = The columns or counts of the window (label keys, unboundRows) changed while reading. Read again from the start without next
frame-too-wide = The fields and the first row alone exceed the answer limit (3.5 MiB). Narrow the window

## Hand-written routes (src/hand.rs)

backup-from-page = Backups are not served to pages in the browser

## The binary (src/main.rs). There is no request, so it follows the environment (LC_ALL, then LC_MESSAGES, then LANG)

usage = Usage: castlist-server (starts from the environment variables CASTLIST_DB and CASTLIST_LISTEN)
