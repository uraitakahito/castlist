//! DB の決まりの試験: 移行・足すだけ・外のキー・接続の設定。書く接続と読む接続を直に使う。
mod common;

use castlist::db::{Db, LOOKUPS};
use common::{App, ai, at, remove_db, temp_db};
use serde_json::json;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection};

/// どの表にも 1 行以上ある DB を作る（線と出来事とトークンの使用量と仕事の出来事は、直に置く）。
async fn filled() -> (App, String) {
    let app = App::start().await;
    let mut body = ai("se", "s-1");
    body["settings"] = json!({ "model": "claude-opus-5-5", "effort": "high" });
    let se1 = app.register(&body).await;
    let pm = app.register(&common::human("pm")).await;
    let id = se1["session"]["id"].as_str().expect("id").to_owned();
    let now = at(0);
    app.execute(&format!(
        "insert into links(id, type, from_session, to_session, sent_at, received_at, clock_skew, body_hash)
         values('l-1', 'launched', '{}', '{id}', '{now}', '{now}', 0, 'x')",
        pm["session"]["id"].as_str().unwrap()
    ))
    .await;
    app.execute(&format!(
        "insert into events(id, session_id, type, sent_at, received_at, clock_skew, body_hash)
         values('e-1', '{id}', 'entered', '{now}', '{now}', 0, 'x')"
    ))
    .await;
    app.usage_at("u-1", &id, "2026-11-24T10:00:00.000Z", &castlist::db::now())
        .await;
    app.work_at("w-1", &id, "2026-11-24T10:00:00.000Z", &castlist::db::now())
        .await;
    app.request_interval_at("g-1", &id, "2026-11-24T10:00:00.000Z", &castlist::db::now())
        .await;
    app.tool_event_at("s-1", 1, "2026-11-24T10:00:00.000Z", &castlist::db::now())
        .await;
    app.execute(&format!(
        "insert into waits(id, issuer, session_id, n, kind, text, hand, changed_at, sent_at, received_at, clock_skew, body_hash)
         values('a-1', 'tpm', '{id}', 1, 'work', '作業中', 0, '{now}', '{now}', '{now}', 0, 'x')"
    ))
    .await;
    (app, id)
}

/// 表と、1 行を指す列と、書き替えを試す列。
const TABLES: &[(&str, &str, &str)] = &[
    ("sessions", "seq", "sent_at"),
    ("labels", "seq", "value"),
    ("bindings", "seq", "value"),
    ("links", "seq", "sent_at"),
    ("events", "seq", "sent_at"),
    ("settings", "seq", "sent_at"),
    ("usage", "seq", "sent_at"),
    ("work", "seq", "sent_at"),
    ("request_intervals", "seq", "sent_at"),
    ("tool_events", "seq", "tool"),
    ("waits", "seq", "sent_at"),
    ("models", "id", "name"),
    ("efforts", "id", "name"),
];

#[tokio::test]
async fn the_migration_makes_the_tables_and_views_of_the_ledger() {
    let app = App::start().await;
    let objects: Vec<String> = app
        .column(
            "select type || ' ' || name from sqlite_schema
             where type in ('table', 'view') and name not like 'sqlite_%' and name != '_sqlx_migrations'
             order by type, name",
        )
        .await;
    assert_eq!(
        objects,
        vec![
            "table bindings",
            "table efforts",
            "table events",
            "table labels",
            "table links",
            "table models",
            "table request_intervals",
            "table sessions",
            "table settings",
            "table tool_events",
            "table usage",
            "table waits",
            "table work",
            "view session_current_bindings",
            "view session_current_settings",
            "view session_state",
        ]
    );
    // 送り手の時刻の列は sent_at（0.4.x の server の 0003 の後の形）。送り手の時刻の at の列は無い
    // （request_intervals の at はリクエストの時刻で、送り手の時刻は sent_at）。
    for table in [
        "sessions", "bindings", "links", "events", "settings", "usage", "work", "waits",
    ] {
        let columns: Vec<String> = app
            .column(&format!("select name from pragma_table_info('{table}')"))
            .await;
        assert!(
            columns.contains(&"sent_at".to_owned()),
            "{table}: {columns:?}"
        );
        assert!(!columns.contains(&"at".to_owned()), "{table}: {columns:?}");
    }
    let columns: Vec<String> = app
        .column("select name from pragma_table_info('request_intervals')")
        .await;
    assert!(
        columns.contains(&"sent_at".to_owned()) && columns.contains(&"at".to_owned()),
        "request_intervals: {columns:?}"
    );
    // 足すだけの trigger は、表ごとに書き替えと消しの 2 つ。
    let triggers: Vec<String> = app
        .column("select name from sqlite_schema where type = 'trigger' order by name")
        .await;
    let mut want: Vec<String> = TABLES
        .iter()
        .flat_map(|(t, _, _)| [format!("{t}_no_delete"), format!("{t}_no_update")])
        .collect();
    want.sort();
    assert_eq!(triggers, want);
}

#[tokio::test]
async fn every_table_refuses_update_and_delete() {
    let (app, _) = filled().await;
    for (table, pk, column) in TABLES {
        let before = app.count(table).await;
        assert!(before > 0, "{table} に行が無い");
        let one = format!("{pk} = (select min({pk}) from {table})");
        let attempts = [
            format!("update {table} set {column} = {column} where {one}"),
            format!("delete from {table} where {one}"),
            format!("insert or replace into {table} select * from {table} where {one}"),
            format!("replace into {table} select * from {table} where {one}"),
            format!(
                "insert into {table} select * from {table} where {one} on conflict do update set {column} = excluded.{column}"
            ),
        ];
        for sql in attempts {
            let refused = sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
                .execute(app.db.write())
                .await
                .expect_err(&format!("断らない: {sql}"));
            assert!(
                refused
                    .to_string()
                    .contains(&format!("append-only: {table}")),
                "{sql}: {refused}"
            );
        }
        assert_eq!(app.count(table).await, before, "{table}");
    }
}

#[tokio::test]
async fn every_connection_has_foreign_keys_wal_busy_timeout_recursive_triggers_and_normal_sync() {
    let app = App::start().await;
    let mut held = Vec::new();
    for _ in 0..castlist::db::READS {
        held.push(app.db.read().acquire().await.expect("読む接続"));
    }
    for _ in 0..castlist::db::HEAVY_READS {
        held.push(app.db.heavy().acquire().await.expect("重い読みの接続"));
    }
    held.push(app.db.write().acquire().await.expect("書く接続"));
    held.push(app.db.sync_pool().acquire().await.expect("書き切る接続"));
    for conn in &mut held {
        let mut got = Vec::new();
        for pragma in [
            "foreign_keys",
            "recursive_triggers",
            "busy_timeout",
            "temp_store",
            "synchronous",
        ] {
            let value: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("pragma {pragma}")))
                .fetch_one(&mut **conn)
                .await
                .unwrap();
            got.push(value);
        }
        let journal: String = sqlx::query_scalar("pragma journal_mode")
            .fetch_one(&mut **conn)
            .await
            .unwrap();
        // temp_store の 2 は MEMORY。synchronous の 1 は NORMAL（commit では書き切らない。AI-69）。
        assert_eq!((got, journal.as_str()), (vec![1, 1, 5000, 2, 1], "wal"));
    }
    // 読む接続（軽い・重い）は書けない。
    for i in [0, castlist::db::READS as usize] {
        let refused = sqlx::query("insert into models(name, first_seen_at) values('x', 'y')")
            .execute(&mut *held[i])
            .await
            .expect_err("読む接続で書けた");
        assert!(refused.to_string().contains("readonly"), "{refused}");
    }
}

#[tokio::test]
async fn every_foreign_key_refuses_a_missing_parent() {
    let (app, id) = filled().await;
    let now = at(0);
    let cases = [
        (
            "labels.session_id",
            "insert into labels(session_id, key, value, received_at) values('missing', 'k', 'v', ?2)",
        ),
        (
            "bindings.session_id",
            "insert into bindings(session_id, issuer, type, value, is_key, sent_at, received_at) values('missing', 'tpm', 't', 'v', 0, ?2, ?2)",
        ),
        (
            "links.from_session",
            "insert into links(id, type, from_session, to_session, sent_at, received_at, clock_skew, body_hash) values('fk-1', 'continued', 'missing', ?1, ?2, ?2, 0, 'x')",
        ),
        (
            "links.to_session",
            "insert into links(id, type, from_session, to_session, sent_at, received_at, clock_skew, body_hash) values('fk-2', 'continued', ?1, 'missing', ?2, ?2, 0, 'x')",
        ),
        (
            "events.session_id",
            "insert into events(id, session_id, type, sent_at, received_at, clock_skew, body_hash) values('fk-3', 'missing', 'entered', ?2, ?2, 0, 'x')",
        ),
        (
            "settings.session_id",
            "insert into settings(session_id, model_id, effort_id, source, sent_at, received_at, clock_skew) values('missing', (select min(id) from models), (select min(id) from efforts), 'observed', ?2, ?2, 0)",
        ),
        (
            "settings.model_id",
            "insert into settings(session_id, model_id, effort_id, source, sent_at, received_at, clock_skew) values(?1, 999999, (select min(id) from efforts), 'observed', ?2, ?2, 0)",
        ),
        (
            "settings.effort_id",
            "insert into settings(session_id, model_id, effort_id, source, sent_at, received_at, clock_skew) values(?1, (select min(id) from models), 999999, 'observed', ?2, ?2, 0)",
        ),
        (
            "usage.session_id",
            "insert into usage(id, session_id, model_id, speed, service_tier, from_at, to_at, api_request_count, input_tokens, output_tokens, cache_read_tokens, cache_write_5m_tokens, cache_write_1h_tokens, web_search_requests, web_fetch_requests, cost_micro_usd, peak_total_input_tokens, buckets, sent_at, received_at, clock_skew, body_hash) values('fk-4', 'missing', (select min(id) from models), 's', 's', ?2, ?2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, '[]', ?2, ?2, 0, 'x')",
        ),
        (
            "usage.model_id",
            "insert into usage(id, session_id, model_id, speed, service_tier, from_at, to_at, api_request_count, input_tokens, output_tokens, cache_read_tokens, cache_write_5m_tokens, cache_write_1h_tokens, web_search_requests, web_fetch_requests, cost_micro_usd, peak_total_input_tokens, buckets, sent_at, received_at, clock_skew, body_hash) values('fk-5', ?1, 999999, 's', 's', ?2, ?2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, '[]', ?2, ?2, 0, 'x')",
        ),
        (
            "work.session_id",
            "insert into work(id, issuer, session_id, kind, occurred_at, key, sent_at, received_at, clock_skew, body_hash) values('fk-6', 'tpm', 'missing', 'done', ?2, 't-1', ?2, ?2, 0, 'x')",
        ),
        (
            "waits.session_id",
            "insert into waits(id, issuer, session_id, n, kind, text, hand, changed_at, sent_at, received_at, clock_skew, body_hash) values('fk-8', 'tpm', 'missing', 1, 'work', null, 0, ?2, ?2, ?2, 0, 'x')",
        ),
        (
            "request_intervals.session_id",
            "insert into request_intervals(id, issuer, session_id, at, model, interval_ms, context_tokens, cache_read_tokens, cache_write_5m_tokens, cache_write_1h_tokens, result, after_compaction, write_cost_micro_usd, sent_at, received_at, clock_skew, body_hash) values('fk-7', 'tpm', 'missing', ?2, 'm', 0, 0, 0, 0, 0, 'hit', 0, 0, ?2, ?2, 0, 'x')",
        ),
    ];
    for (column, sql) in cases {
        let refused = sqlx::query(sql)
            .bind(&id)
            .bind(&now)
            .execute(app.db.write())
            .await
            .expect_err(&format!("断らない: {column}"));
        assert!(
            refused.to_string().contains("FOREIGN KEY"),
            "{column}: {refused}"
        );
    }
    let broken: Vec<(String,)> = sqlx::query_as("select \"table\" from pragma_foreign_key_check")
        .fetch_all(app.db.read())
        .await
        .unwrap();
    assert!(broken.is_empty(), "{broken:?}");
}

#[tokio::test]
async fn a_db_with_broken_foreign_keys_is_not_opened() {
    let path = temp_db("broken");
    let db = Db::open(&path).await.expect("Db::open");
    db.close().await;
    // 外のキーを切った接続で、無いセッションを指す行を入れる。
    let mut conn = SqliteConnectOptions::new()
        .filename(&path)
        .foreign_keys(false)
        .connect()
        .await
        .unwrap();
    sqlx::query(
        "insert into labels(session_id, key, value, received_at) values('missing', 'k', 'v', '2026-01-01T00:00:00.000Z')",
    )
    .execute(&mut conn)
    .await
    .unwrap();
    conn.close().await.unwrap();
    let refused = Db::open(&path).await.err().expect("崩れた DB を開いた");
    let message = refused.to_string();
    assert!(message.contains("labels"), "{message}");
    remove_db(&path);
}

#[tokio::test]
async fn opening_again_keeps_the_rows_and_does_not_migrate_twice() {
    let path = temp_db("reopen");
    let db = Db::open(&path).await.expect("Db::open");
    let app = castlist::app(std::sync::Arc::new(db));
    let request = common::post("/api/sessions", &ai("se", "s-1"));
    let response = tower::ServiceExt::oneshot(app, request).await.unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::CREATED);
    let db = Db::open(&path).await.expect("2 度目の Db::open");
    let sessions: i64 = sqlx::query_scalar("select count(*) from sessions")
        .fetch_one(db.read())
        .await
        .unwrap();
    let migrations: i64 = sqlx::query_scalar("select count(*) from _sqlx_migrations")
        .fetch_one(db.read())
        .await
        .unwrap();
    // 移行は 0001_init.sql・0002_usage.sql・0003_usage_costs.sql・0004_usage_names.sql・0005_work.sql・
    // 0006_cache_gaps.sql・0007_tool_events.sql・0008_request_intervals.sql・0009_sessions.sql・
    // 0010_session_cli_usage_effort.sql・0011_waits.sql・0012_usage_long.sql・0013_waits_ceo.sql・
    // 0014_session_external_key.sql の 14 こ。
    assert_eq!((sessions, migrations), (1, 14));
    db.close().await;
    remove_db(&path);
}

#[tokio::test]
async fn lookups_use_an_index_and_do_not_scan_a_big_table() {
    let (app, _) = filled().await;
    let names: Vec<&str> = LOOKUPS.iter().map(|(name, _)| *name).collect();
    for want in [
        "resolve",
        "session",
        "labels",
        "bindings",
        "current_bindings",
        "events",
        "settings",
        "current_settings",
        "links_in",
        "links_out",
        "state",
        "event",
        "link",
        "setting",
        "latest_setting",
        "usage",
        "usage_hash",
        "work",
        "work_hash",
        "request_interval",
        "request_interval_hash",
        "request_interval_window",
        "tool_use_window",
        "wait",
        "wait_hash",
    ] {
        assert!(names.contains(&want), "{want} が LOOKUPS に無い: {names:?}");
    }
    for (name, sql) in LOOKUPS {
        let plan: Vec<(i64, i64, i64, String)> =
            sqlx::query_as(sqlx::AssertSqlSafe(format!("explain query plan {sql}")))
                .fetch_all(app.db.read())
                .await
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        let details: Vec<&str> = plan.iter().map(|row| row.3.as_str()).collect();
        // 計画の字は表の別名（a・e など）で出るので、端から読んでよい物の方を名指す:
        // 小さな master（models・efforts を別名なしで）と、束ねた途中の行（道具の呼びの「会話 × 1 時間」の CTE）だけ。
        let scans: Vec<&&str> = details
            .iter()
            .filter(|d| {
                d.strip_prefix("SCAN ")
                    .and_then(|rest| rest.split_whitespace().next())
                    .is_some_and(|target| {
                        ![
                            "models",
                            "efforts",
                            "CONSTANT",
                            "hour_session",
                            "hour_session_owner",
                        ]
                        .contains(&target)
                    })
            })
            .collect();
        assert!(scans.is_empty(), "{name} が端から読む: {details:?}\n{sql}");
    }
}

/// DB の本体の file（WAL を除く）だけを別の所に写して開き、model の名 `name` の行があるかを見る。
/// keep_synced が本体へ書いている最中に写すと、途中の写しになりうる。写しを開けない・読めない時は「まだ無い」と見る
/// （待つ輪が、次の回に写し直す）。
async fn in_body_file(db: &std::path::Path, name: &str) -> bool {
    let copy = temp_db("body");
    let found = async {
        tokio::fs::copy(db, &copy).await.ok()?;
        let mut conn = SqliteConnectOptions::new()
            .filename(&copy)
            .read_only(true)
            .connect()
            .await
            .ok()?;
        let rows: Option<i64> = sqlx::query_scalar("select count(*) from models where name = ?1")
            .bind(name)
            .fetch_one(&mut conn)
            .await
            .ok();
        let _ = conn.close().await;
        rows
    }
    .await;
    remove_db(&copy);
    found == Some(1)
}

/// commit は disk に書き切らない（WAL に残る）が、keep_synced が SYNC_EVERY ごとに書き切り、DB の本体へ写す（AI-69）。
/// 初めの回（起こしてすぐ）の後に書き、2 度目の回で本体に入ることを見る。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn keep_synced_writes_committed_rows_into_the_db_file_within_a_sync_interval() {
    let app = App::start().await;
    // 初めの回が、移行で作った表を本体の file に入れる。
    let synced = tokio::spawn(castlist::db::keep_synced(app.db.clone()));
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let started = std::time::Instant::now();
    app.execute("insert into models(name, first_seen_at) values('synced-later', '2026-12-04T00:00:00.000Z')")
        .await;
    assert!(
        !in_body_file(&app.path, "synced-later").await,
        "commit しただけで本体の file に入った（WAL に残るはず）"
    );
    // 2 度目の回は、起こしてから SYNC_EVERY の後（ここからは SYNC_EVERY − 200 ms ほど）。余裕は SYNC_EVERY より短く取り、
    // 間合いが SYNC_EVERY の 2 倍に延びたら落ちるようにする。
    let limit = castlist::db::SYNC_EVERY + std::time::Duration::from_millis(700);
    while !in_body_file(&app.path, "synced-later").await {
        assert!(
            started.elapsed() < limit,
            "{limit:?} のうちに書き切らなかった"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    synced.abort();
}

/// DB の path が symlink でも、書き切りは SQLite が辿った先の隣に置く WAL の file を fsync する（Db::sync が誤りにならず、
/// 辿った先の本体に写す）。
#[tokio::test]
async fn sync_follows_a_symlinked_db_path() {
    let real = temp_db("real");
    let link = temp_db("link");
    tokio::fs::symlink(&real, &link).await.expect("symlink");
    let db = Db::open(&link).await.expect("symlink の DB を開く");
    sqlx::query(
        "insert into models(name, first_seen_at) values('via-link', '2026-12-04T00:00:00.000Z')",
    )
    .execute(db.write())
    .await
    .unwrap();
    let mut wal = tokio::fs::canonicalize(&real)
        .await
        .unwrap()
        .into_os_string();
    wal.push("-wal");
    let wal = std::path::PathBuf::from(wal);
    // SQLite が書いた WAL は辿った先の隣にあり、書き切りもそれを指す（symlink の隣を指すと、無いので黙って飛ばしていた）。
    assert!(
        tokio::fs::try_exists(&wal).await.unwrap(),
        "辿った先の隣に WAL が無い"
    );
    assert_eq!(db.wal_path(), wal.as_path());
    db.sync().await.expect("書き切る");
    db.close().await;
    remove_db(&link);
    remove_db(&real);
}
