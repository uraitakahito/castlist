//! 移行（crates/server/migrations/）: 出した移行の file は替えず、後のバージョンが書いた DB は、移行を当てずに断る。
mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use castlist::db::Db;
use common::temp_db;
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

/// 出したバージョンが当てた移行の file と、その SHA-256。1 byte も替えない（替えると checksum が変わり、動いている DB
/// （`castlist-data-v1`）を sqlx の移行が「中身の違う移行」として断る）。直す時は新しい番号の file を足す。
const RELEASED: [(&str, &str); 13] = [
    (
        "0001_init.sql",
        "fa5a6f7ad5dbaf3669571346cf70d3b6ca5bb8167709f56c8c6cacc9227457a8",
    ),
    (
        "0002_usage.sql",
        "8965b173735677e449c17db18bf1e17493caa236eaad18ca36e012c1f1ef7453",
    ),
    (
        "0003_usage_costs.sql",
        "cde2e64f7d62f8d363410cd1fc97b6f0f4857adef8363b38cd56594903860359",
    ),
    (
        "0004_usage_names.sql",
        "8fd087a40baaac67962b7512ff59b7eaaa188a077ba0d40ecaab71eadec69e8f",
    ),
    (
        "0005_work.sql",
        "e26dcad61476d775790c64c5db61325629cfbe939e980289fb7527584ff57cdd",
    ),
    (
        "0006_cache_gaps.sql",
        "d6a62f7405ed4897c0ddfa1ab0cbab58831a35ce613378103eaf97e451da1425",
    ),
    (
        "0007_tool_events.sql",
        "1575e00403fa68ce20ff18b5fc21135d43ebad37402d37e15d45fa2dd422d25b",
    ),
    (
        "0008_request_intervals.sql",
        "79dab568f4f0e3581603f7d31d7403858fa54c9b7466618b58e6a1e28159e78f",
    ),
    (
        "0009_sessions.sql",
        "b983c45a819cd48134bef90df7c16514f10328521b4f857c083765074b9c98a3",
    ),
    (
        "0010_session_cli_usage_effort.sql",
        "a73b249c504b032000c6d7ddbde65fcc051753a735676baaef8aeeb477c042f3",
    ),
    (
        "0011_waits.sql",
        "6f50882a6043f064168a71cdae7cfe57027c4283647385f8a9fccb815808c5f3",
    ),
    (
        "0012_usage_long.sql",
        "dc5804882d47b1485e165baec5b8ce8a5a28c35ab71371049b9b22c9da045fb0",
    ),
    (
        "0013_waits_ceo.sql",
        "5fac1541d2e66e061ff768532246706736d7a0fcab9aabac49b0ee01b4fa648b",
    ),
];
/// 足したが、まだ出していない移行の file。出したら [`RELEASED`] に移す。
const UNRELEASED: [&str; 1] = ["0014_session_external_key.sql"];

fn migrations_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations")
}

async fn sha256(path: &Path) -> String {
    hex(&Sha256::digest(tokio::fs::read(path).await.unwrap()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 移行の表（行はバージョン・名・checksum の 16 進）だけを持つ DB を作る。
async fn ledger_db(tag: &str, rows: &[(i64, &str, String)]) -> PathBuf {
    let path = temp_db(tag);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true),
        )
        .await
        .expect("DB を作る");
    sqlx::query(
        "create table _sqlx_migrations (version bigint primary key, description text not null, \
         installed_on timestamp not null default current_timestamp, success boolean not null, \
         checksum blob not null, execution_time bigint not null)",
    )
    .execute(&pool)
    .await
    .unwrap();
    for (version, description, checksum) in rows {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "insert into _sqlx_migrations (version, description, success, checksum, execution_time) \
             values ({version}, '{description}', true, x'{checksum}', 1)"
        )))
        .execute(&pool)
        .await
        .unwrap();
    }
    pool.close().await;
    path
}

/// 後のバージョンが書いた DB の本当の形: この server で開いて移行を当て、閉じてから、移行の表に最も新しいバージョンの次のバージョンの行を足す。
/// 足した後の移行の表のバージョンを返す。
async fn later_db(tag: &str) -> (PathBuf, Vec<i64>) {
    let path = temp_db(tag);
    Db::open(&path)
        .await
        .expect("新しい DB を開く")
        .close()
        .await;
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&path))
        .await
        .expect("DB を開く");
    sqlx::query(
        "insert into _sqlx_migrations (version, description, success, checksum, execution_time) \
         select max(version) + 1, 'later', true, zeroblob(48), 1 from _sqlx_migrations",
    )
    .execute(&pool)
    .await
    .unwrap();
    let versions = sqlx::query_scalar("select version from _sqlx_migrations order by version")
        .fetch_all(&pool)
        .await
        .unwrap();
    pool.close().await;
    (path, versions)
}

/// DB の表の名と、移行の表のバージョン（断った後に、何も当てていないかを見る）。
async fn tables_and_versions(path: &Path) -> (Vec<String>, Vec<i64>) {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(path).read_only(true))
        .await
        .expect("DB を読む");
    let tables =
        sqlx::query_scalar("select name from sqlite_master where type = 'table' order by name")
            .fetch_all(&pool)
            .await
            .unwrap();
    let versions = sqlx::query_scalar("select version from _sqlx_migrations order by version")
        .fetch_all(&pool)
        .await
        .unwrap();
    pool.close().await;
    (tables, versions)
}

/// 出した移行の file は 1 byte も替えず、migrations/ には、出した物と、まだ出していないと名指した物のほかを置かない
/// （次の file を足した時に、ここに足し忘れると落ちる）。
#[tokio::test]
async fn released_migrations_stay_byte_for_byte() {
    for (file, want) in RELEASED {
        assert_eq!(sha256(&migrations_dir().join(file)).await, want, "{file}");
    }
    for file in UNRELEASED {
        assert!(
            migrations_dir().join(file).is_file(),
            "{file}: UNRELEASED に名指した file が migrations/ に無い"
        );
    }
    let mut files: Vec<String> = std::fs::read_dir(migrations_dir())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    for file in files {
        assert!(
            RELEASED.iter().any(|(f, _)| *f == file) || UNRELEASED.contains(&file.as_str()),
            "{file}: tests/migrations.rs の RELEASED か UNRELEASED に足す"
        );
    }
}

/// 後のバージョン（移行を足したバージョン）が書いた DB は、書いたバージョンで起こすよう言って断り、この server の移行を 1 つも当てない
/// （この server のバージョン 1〜14 を当てていない DB に、後のバージョン 15 だけがある形。当てれば、0001_init.sql の表ができる）。
#[tokio::test]
async fn a_database_from_a_later_version_is_refused_without_migrating() {
    let path = ledger_db("later", &[(15, "later", "00".repeat(48))]).await;
    let e = match Db::open(&path).await {
        Ok(_) => panic!("後のバージョンの DB を開いた"),
        Err(e) => e,
    };
    assert_eq!(
        e.to_string(),
        "この server より新しいバージョンの DB（この server の migrations に無い移行 15 を当ててある）。\
         開かずに止める。書いたバージョンの image で起こす"
    );
    assert_eq!(
        tables_and_versions(&path).await,
        (vec!["_sqlx_migrations".to_owned()], vec![15])
    );
    common::remove_db(&path);
}

/// 本当の形（この server の移行をみな当てた上に、後のバージョンの移行が 1 つある）でも、後のバージョンの訳で断る。sqlx が、バージョンごとの
/// 中身の写しを見る前に、無いバージョンを見ることも見る（逆になれば「DB の移行に落ちた」になる）。移行の表は替わらない。
#[tokio::test]
async fn a_migrated_database_with_one_later_migration_is_refused_as_later() {
    let (path, versions) = later_db("later-real").await;
    let later = *versions.last().unwrap();
    let e = match Db::open(&path).await {
        Ok(_) => panic!("後のバージョンの DB を開いた"),
        Err(e) => e,
    };
    assert_eq!(
        e.to_string(),
        format!(
            "この server より新しいバージョンの DB（この server の migrations に無い移行 {later} を当ててある）。\
             開かずに止める。書いたバージョンの image で起こす"
        )
    );
    assert_eq!(tables_and_versions(&path).await.1, versions);
    common::remove_db(&path);
}

/// binary も、後のバージョンの DB では訳を出して 1 で終わる。訳は stdout と、DB の隣の記録（logs/ の server.log と runs.log）に出る。
#[tokio::test]
async fn the_binary_refuses_a_database_from_a_later_version() {
    let (path, versions) = later_db("later-binary").await;
    let mut child = Command::new(common::server::binary())
        .env("CASTLIST_DB", &path)
        .env("CASTLIST_LISTEN", "127.0.0.1:0")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("binary を起こす");
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > deadline {
            child.kill().unwrap();
            panic!("後のバージョンの DB で起きたまま");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(status.code(), Some(1), "{stdout}{stderr}");
    let reason = "この server より新しいバージョンの DB";
    assert!(stdout.contains(reason), "{stdout}{stderr}");
    let logs = path.with_file_name("logs");
    let server = tokio::fs::read_to_string(logs.join("server.log"))
        .await
        .unwrap();
    assert!(server.contains(reason), "{server}");
    let runs = tokio::fs::read_to_string(logs.join("runs.log"))
        .await
        .unwrap();
    assert!(runs.contains(&format!("failed {reason}")), "{runs}");
    assert_eq!(tables_and_versions(&path).await.1, versions);
    common::remove_db(&path);
}

/// 中身の写しの違う移行（この server のバージョンのうち）を当てた DB は、ふつうの移行の誤りで断り、移行を当てない。
#[tokio::test]
async fn a_database_with_a_changed_migration_is_refused_as_a_migrate_failure() {
    let path = ledger_db("changed", &[(1, "init", "00".repeat(48))]).await;
    let e = match Db::open(&path).await {
        Ok(_) => panic!("中身の違う移行の DB を開いた"),
        Err(e) => e,
    };
    assert!(e.to_string().starts_with("DB の移行に落ちた: "), "{e}");
    assert_eq!(
        tables_and_versions(&path).await,
        (vec!["_sqlx_migrations".to_owned()], vec![1])
    );
    common::remove_db(&path);
}

/// 0002 までの DB（2.2.2 までの server が書いた形）に 0003_usage_costs.sql を当てる: 前の行は額の内訳が NULL のまま読め、
/// 前の形の本文（内訳の欄が無い）の送り直しは 200、内訳を付ければ 409。
#[tokio::test]
async fn a_database_up_to_0002_gets_the_cost_parts_and_old_rows_keep_their_hash() {
    let path = temp_db("usage-costs");
    // 0001・0002 だけの移行の folder で、2.2.2 までの形にする。
    let old = path.with_file_name("migrations");
    tokio::fs::create_dir_all(&old).await.unwrap();
    for (file, _) in &RELEASED[..3] {
        tokio::fs::copy(migrations_dir().join(file), old.join(file))
            .await
            .unwrap();
    }
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .expect("DB を作る");
    sqlx::migrate::Migrator::new(old.as_path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .expect("0002 まで当てる");
    // 前の server が受けた行（写しは、tests/usage.rs の the_hash_of_a_body_without_cost_parts_stays_as_before の本文の物）。
    for sql in [
        "insert into actors(id, issuer, kind, prefix, n, name, sent_at, received_at, clock_skew)
         values('a-1', 'tpm', 'ai', 'se', 1, 'se.1', '2026-11-24T11:00:00Z', '2026-11-24T11:00:00.000Z', 0)",
        "insert into models(name, first_seen_at) values('claude-opus-5-5', '2026-11-24T11:00:00.000Z')",
        "insert into usage(id, actor_id, model_id, speed, service_tier, from_at, to_at, turns,
                           input_tokens, output_tokens, cache_read_tokens, cache_write_5m_tokens, cache_write_1h_tokens,
                           web_search_requests, web_fetch_requests,
                           cost_micro_usd, max_context, buckets, sent_at, received_at, clock_skew, body_hash)
         values('u-old', 'a-1', 1, 'standard', 'standard', '2026-11-24T10:05:00.000Z', '2026-11-24T10:55:00.000Z', 3,
                30, 1200, 90000, 0, 4000, 2, 5, 250000, 61000,
                '[{\"bucket\":1,\"costMicroUsd\":50000,\"turns\":1},{\"bucket\":2,\"costMicroUsd\":200000,\"turns\":2}]',
                '2026-11-24T11:00:00Z', '2026-11-24T11:00:01.000Z', 0,
                'c43ccd2a59ca41d857f17c1645450cc7783043eec8a7360fa4e06d3dccad12c5')",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql)).execute(&pool).await.unwrap();
    }
    pool.close().await;

    let db = std::sync::Arc::new(Db::open(&path).await.expect("0003 を当てて開く"));
    let versions: Vec<i64> =
        sqlx::query_scalar("select version from _sqlx_migrations order by version")
            .fetch_all(db.read())
            .await
            .unwrap();
    assert_eq!(
        versions,
        vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]
    );
    let app = castlist::app(db.clone());
    let body = serde_json::json!({
        "issuer": "tpm",
        "by": "claude.session:s-1",
        "model": "claude-opus-5-5",
        "speed": "standard",
        "serviceTier": "standard",
        "fromAt": "2026-11-24T10:05:00Z",
        "toAt": "2026-11-24T10:55:00Z",
        "apiRequestCount": 3,
        "inputTokens": 30,
        "outputTokens": 1200,
        "cacheReadTokens": 90000,
        "cacheWrite5mTokens": 0,
        "cacheWrite1hTokens": 4000,
        "webSearchRequests": 2,
        "webFetchRequests": 5,
        "costMicroUsd": 250_000,
        "peakTotalInputTokens": 61000,
        "buckets": [
            { "bucket": 1, "apiRequestCount": 1, "costMicroUsd": 50000 },
            { "bucket": 2, "apiRequestCount": 2, "costMicroUsd": 200_000 },
        ],
        "sentAt": "2026-11-24T11:00:00Z",
    });
    let mut parts = body.clone();
    for (field, value) in [
        ("inputCostMicroUsd", 150),
        ("outputCostMicroUsd", 30000),
        ("cacheReadCostMicroUsd", 45000),
        ("cacheWrite5mCostMicroUsd", 0),
        ("cacheWrite1hCostMicroUsd", 174_850),
    ] {
        parts[field] = serde_json::json!(value);
    }
    for (body, want) in [
        (body, axum::http::StatusCode::OK),
        (parts, axum::http::StatusCode::CONFLICT),
    ] {
        let request = common::put("/api/usage/u-old", &body);
        let response = tower::ServiceExt::oneshot(app.clone(), request)
            .await
            .unwrap();
        let status = response.status();
        let bytes = http_body_util::BodyExt::collect(response.into_body())
            .await
            .unwrap()
            .to_bytes();
        let answer: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(status, want, "{answer}");
        if want == axum::http::StatusCode::OK {
            assert_eq!(answer["id"], "u-old");
            assert!(answer.get("inputCostMicroUsd").is_none(), "{answer}");
        }
    }
    db.close().await;
    common::remove_db(&path);
}

/// 0004（t-m4kv）: 0003 までの DB の使用量の行の、列の名と段の JSON の鍵を新しい名にする。行の数・数の和・最大・段ごとの数と額・
/// 本文の写しは替わらず、段の字は新しく足す行と同じ形（鍵の字の順・bucket の順）になり、足すだけの trigger は付け直される。
/// 前に受けた行を新しい名で送り直すと 200（写しが同じ）。
#[tokio::test]
async fn migration_0004_renames_the_usage_columns_and_bucket_keys_and_keeps_counts_and_hashes() {
    let path = temp_db("usage-names");
    let old = path.with_file_name("migrations");
    tokio::fs::create_dir_all(&old).await.unwrap();
    for (file, _) in &RELEASED[..3] {
        tokio::fs::copy(migrations_dir().join(file), old.join(file))
            .await
            .unwrap();
    }
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .expect("DB を作る");
    sqlx::migrate::Migrator::new(old.as_path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .expect("0003 まで当てる");
    // 2.5.0 までの server が受けた形の行: 段の並びがばらばらの字・額の内訳の在る行と無い行・subagent の行・大きな段。
    // u-old の写しは、tests/usage.rs の本文（新しい名で送っても同じ写し）。
    let rows = [
        (
            "u-old",
            "null",
            3,
            61000,
            r#"[{"bucket":1,"costMicroUsd":50000,"turns":1},{"bucket":2,"costMicroUsd":200000,"turns":2}]"#,
            "'c43ccd2a59ca41d857f17c1645450cc7783043eec8a7360fa4e06d3dccad12c5'",
            "null",
        ),
        (
            "u-2",
            "'Explore'",
            5,
            1_200_000,
            r#"[{"bucket":40,"costMicroUsd":7,"turns":2},{"bucket":0,"costMicroUsd":3,"turns":3}]"#,
            "'h-2'",
            "1",
        ),
        (
            "u-3",
            "null",
            1,
            0,
            r#"[{"bucket":0,"costMicroUsd":0,"turns":1}]"#,
            "'h-3'",
            "null",
        ),
    ];
    let mut setup = vec![
        "insert into actors(id, issuer, kind, prefix, n, name, sent_at, received_at, clock_skew)
         values('a-1', 'tpm', 'ai', 'se', 1, 'se.1', '2026-11-24T11:00:00Z', '2026-11-24T11:00:00.000Z', 0)"
            .to_owned(),
        "insert into models(name, first_seen_at) values('claude-opus-5-5', '2026-11-24T11:00:00.000Z')".to_owned(),
    ];
    for (id, agent, turns, max, buckets, hash, part) in rows {
        let cost = if id == "u-old" { 250_000 } else { 10 };
        setup.push(format!(
            "insert into usage(id, actor_id, model_id, agent, speed, service_tier, from_at, to_at, turns,
                               input_tokens, output_tokens, cache_read_tokens, cache_write_5m_tokens, cache_write_1h_tokens,
                               web_search_requests, web_fetch_requests, cost_micro_usd,
                               input_cost_micro_usd, output_cost_micro_usd, cache_read_cost_micro_usd,
                               cache_write_5m_cost_micro_usd, cache_write_1h_cost_micro_usd,
                               max_context, buckets, sent_at, received_at, clock_skew, body_hash)
             values('{id}', 'a-1', 1, {agent}, 'standard', 'standard', '2026-11-24T10:05:00.000Z', '2026-11-24T10:55:00.000Z', {turns},
                    30, 1200, 90000, 0, 4000, 2, 5, {cost}, {part}, {part}, {part}, {part}, {part},
                    {max}, '{buckets}', '2026-11-24T11:00:00Z', '2026-11-24T11:00:01.000Z', 0, {hash})"
        ));
    }
    for sql in &setup {
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .execute(&pool)
            .await
            .unwrap();
    }
    // 移行の前の数（列の名は前の名）。
    let before: (i64, i64, i64, i64) = sqlx::query_as(
        "select count(*), sum(turns), max(max_context), sum(cost_micro_usd) from usage",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let before_buckets: Vec<(i64, i64, i64)> = sqlx::query_as(
        "select json_extract(e.value, '$.bucket') as b, sum(json_extract(e.value, '$.turns')),
                sum(json_extract(e.value, '$.costMicroUsd'))
         from usage, json_each(usage.buckets) as e group by b order by b",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let before_hashes: Vec<String> = sqlx::query_scalar("select body_hash from usage order by seq")
        .fetch_all(&pool)
        .await
        .unwrap();
    pool.close().await;

    let db = std::sync::Arc::new(Db::open(&path).await.expect("0004 を当てて開く"));
    let after: (i64, i64, i64, i64) = sqlx::query_as(
        "select count(*), sum(api_request_count), max(peak_total_input_tokens), sum(cost_micro_usd) from usage",
    )
    .fetch_one(db.read())
    .await
    .unwrap();
    assert_eq!(after, before);
    let after_buckets: Vec<(i64, i64, i64)> = sqlx::query_as(
        "select json_extract(e.value, '$.bucket') as b, sum(json_extract(e.value, '$.apiRequestCount')),
                sum(json_extract(e.value, '$.costMicroUsd'))
         from usage, json_each(usage.buckets) as e group by b order by b",
    )
    .fetch_all(db.read())
    .await
    .unwrap();
    assert_eq!(after_buckets, before_buckets);
    let after_hashes: Vec<String> = sqlx::query_scalar("select body_hash from usage order by seq")
        .fetch_all(db.read())
        .await
        .unwrap();
    assert_eq!(after_hashes, before_hashes);
    // 段の字: 鍵は字の順、段は bucket の順（u-2 の並びの違う字も直る）。前の鍵 turns は残らない。
    let buckets: Vec<String> = sqlx::query_scalar("select buckets from usage order by seq")
        .fetch_all(db.read())
        .await
        .unwrap();
    assert_eq!(
        buckets,
        [
            r#"[{"apiRequestCount":1,"bucket":1,"costMicroUsd":50000},{"apiRequestCount":2,"bucket":2,"costMicroUsd":200000}]"#,
            r#"[{"apiRequestCount":3,"bucket":0,"costMicroUsd":3},{"apiRequestCount":2,"bucket":40,"costMicroUsd":7}]"#,
            r#"[{"apiRequestCount":1,"bucket":0,"costMicroUsd":0}]"#,
        ]
    );
    // 足すだけの trigger は付け直されている（書き替えと消すのは断る）。
    for sql in [
        "update usage set api_request_count = 9 where id = 'u-3'",
        "delete from usage where id = 'u-3'",
    ] {
        let refused = sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(db.write())
            .await;
        assert!(
            refused.is_err_and(|e| e.to_string().contains("append-only: usage")),
            "{sql}"
        );
    }
    // 前に受けた行を、新しい名で送り直すと 200（写しが同じ）。答えの段は新しい名。
    let app = castlist::app(db.clone());
    let body = serde_json::json!({
        "issuer": "tpm", "by": "claude.session:s-1", "model": "claude-opus-5-5",
        "speed": "standard", "serviceTier": "standard",
        "fromAt": "2026-11-24T10:05:00Z", "toAt": "2026-11-24T10:55:00Z",
        "apiRequestCount": 3, "inputTokens": 30, "outputTokens": 1200, "cacheReadTokens": 90000,
        "cacheWrite5mTokens": 0, "cacheWrite1hTokens": 4000, "webSearchRequests": 2, "webFetchRequests": 5,
        "costMicroUsd": 250_000, "peakTotalInputTokens": 61000,
        "buckets": [
            { "bucket": 1, "apiRequestCount": 1, "costMicroUsd": 50000 },
            { "bucket": 2, "apiRequestCount": 2, "costMicroUsd": 200_000 },
        ],
        "sentAt": "2026-11-24T11:00:00Z",
    });
    let request = common::put("/api/usage/u-old", &body);
    let response = tower::ServiceExt::oneshot(app.clone(), request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = http_body_util::BodyExt::collect(response.into_body())
        .await
        .unwrap()
        .to_bytes();
    let answer: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(status, axum::http::StatusCode::OK, "{answer}");
    assert_eq!(answer["apiRequestCount"], 3);
    assert_eq!(answer["peakTotalInputTokens"], 61000);
    assert_eq!(
        answer["buckets"][1],
        serde_json::json!({ "bucket": 2, "apiRequestCount": 2, "costMicroUsd": 200_000 })
    );
    db.close().await;
    common::remove_db(&path);
}

/// 0008（t-wbzy）: 0007 までの DB の表 cache_gaps を request_intervals に、列 gap_ms を interval_ms にする。行と本文の写しは
/// 替わらず、索引と足すだけの trigger は新しい名で付け直され、前の名の物は残らない。前に受けた行を新しい名（`intervalMs`）で
/// 送り直すと 200（写しは前の名の鍵 `gapMs` で組むので同じ）、中身が違えば 409。
#[tokio::test]
async fn migration_0008_renames_the_cache_gaps_table_and_keeps_rows_and_hashes() {
    let path = temp_db("request-intervals");
    let old = path.with_file_name("migrations");
    tokio::fs::create_dir_all(&old).await.unwrap();
    for (file, _) in &RELEASED[..7] {
        tokio::fs::copy(migrations_dir().join(file), old.join(file))
            .await
            .unwrap();
    }
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .expect("DB を作る");
    sqlx::migrate::Migrator::new(old.as_path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .expect("0007 まで当てる");
    // 3.3.x の server が受けた形の行。写しは、3.3.x の server が組んだ字（鍵 gapMs）の SHA-256:
    // {"afterCompaction":false,"at":"2026-11-24T10:05:00.000Z","by":"claude.session:s-1","cacheReadTokens":0,
    //  "cacheWrite1hTokens":150000,"cacheWrite5mTokens":0,"contextTokens":150000,"gapMs":3900000,"issuer":"tpm",
    //  "model":"claude-opus-5-5","result":"miss","sentAt":"2026-11-24T10:05:01Z","writeCostMicroUsd":1875000}
    // （g-sub は、それに "agent":"Explore" を足した字）。
    let setup = [
        "insert into actors(id, issuer, kind, prefix, n, name, sent_at, received_at, clock_skew)
         values('a-1', 'tpm', 'ai', 'se', 1, 'se.1', '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z', 0)",
        "insert into cache_gaps(id, issuer, actor_id, at, model, agent, gap_ms, context_tokens, cache_read_tokens,
                                cache_write_5m_tokens, cache_write_1h_tokens, result, after_compaction,
                                write_cost_micro_usd, sent_at, received_at, clock_skew, body_hash)
         values('g-old', 'tpm', 'a-1', '2026-11-24T10:05:00.000Z', 'claude-opus-5-5', null, 3900000, 150000, 0, 0, 150000,
                'miss', 0, 1875000, '2026-11-24T10:05:01Z', '2026-11-24T10:05:02.000Z', 0,
                '2ebd21298953448c609f6c19b51a3966e8513a900ecc72a26272d5aec9a76951')",
        "insert into cache_gaps(id, issuer, actor_id, at, model, agent, gap_ms, context_tokens, cache_read_tokens,
                                cache_write_5m_tokens, cache_write_1h_tokens, result, after_compaction,
                                write_cost_micro_usd, sent_at, received_at, clock_skew, body_hash)
         values('g-sub', 'tpm', 'a-1', '2026-11-24T10:05:00.000Z', 'claude-opus-5-5', 'Explore', 3900000, 150000, 0, 0, 150000,
                'miss', 0, 1875000, '2026-11-24T10:05:01Z', '2026-11-24T10:05:03.000Z', 0,
                'f89a77ef2cc7a0c5f5b5d14649a38b04041bd195cbdb1bb60dd4b702c7c429f6')",
    ];
    for sql in setup {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap();
    }
    let before: Vec<(String, i64, String)> =
        sqlx::query_as("select id, gap_ms, body_hash from cache_gaps order by seq")
            .fetch_all(&pool)
            .await
            .unwrap();
    pool.close().await;

    let db = std::sync::Arc::new(Db::open(&path).await.expect("0008 を当てて開く"));
    let after: Vec<(String, i64, String)> =
        sqlx::query_as("select id, interval_ms, body_hash from request_intervals order by seq")
            .fetch_all(db.read())
            .await
            .unwrap();
    assert_eq!(after, before);
    // 索引と trigger は新しい名だけ（前の名の物も、前の表も残らない）。索引 request_intervals_actor の名は、0009 で request_intervals_session になる。
    let names: Vec<String> = sqlx::query_scalar(
        "select type || ' ' || name from sqlite_master
         where name like 'cache_gaps%' or name like 'request_intervals%' order by type, name",
    )
    .fetch_all(db.read())
    .await
    .unwrap();
    assert_eq!(
        names,
        [
            "index request_intervals_at",
            "index request_intervals_session",
            "table request_intervals",
            "trigger request_intervals_no_delete",
            "trigger request_intervals_no_update",
        ]
    );
    for sql in [
        "update request_intervals set interval_ms = 9 where id = 'g-old'",
        "delete from request_intervals where id = 'g-old'",
    ] {
        let refused = sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(db.write())
            .await;
        assert!(
            refused.is_err_and(|e| e.to_string().contains("append-only: request_intervals")),
            "{sql}"
        );
    }
    // 前に受けた行を、新しい名で送り直すと 200（写しが同じ）。中身が違えば 409。
    let app = castlist::app(db.clone());
    let body = |id: &str, interval: i64| {
        let mut body = serde_json::json!({
            "issuer": "tpm", "by": "claude.session:s-1", "at": "2026-11-24T10:05:00Z",
            "model": "claude-opus-5-5", "intervalMs": interval, "contextTokens": 150_000,
            "cacheReadTokens": 0, "cacheWrite5mTokens": 0, "cacheWrite1hTokens": 150_000,
            "result": "miss", "afterCompaction": false, "writeCostMicroUsd": 1_875_000,
            "sentAt": "2026-11-24T10:05:01Z",
        });
        if id == "g-sub" {
            body["agent"] = serde_json::json!("Explore");
        }
        common::put(&format!("/api/request-intervals/{id}"), &body)
    };
    for (id, interval, want) in [
        ("g-old", 3_900_000, axum::http::StatusCode::OK),
        ("g-sub", 3_900_000, axum::http::StatusCode::OK),
        ("g-old", 3_900_001, axum::http::StatusCode::CONFLICT),
    ] {
        let response = tower::ServiceExt::oneshot(app.clone(), body(id, interval))
            .await
            .unwrap();
        let status = response.status();
        let bytes = http_body_util::BodyExt::collect(response.into_body())
            .await
            .unwrap()
            .to_bytes();
        assert_eq!(
            status,
            want,
            "{id} {interval}: {}",
            String::from_utf8_lossy(&bytes)
        );
        if want == axum::http::StatusCode::OK {
            let answer: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(answer["intervalMs"], 3_900_000);
        }
    }
    db.close().await;
    common::remove_db(&path);
}

/// 0009（t-2gjz）: 0008 までの DB の表と列の名を、前の名（「アクター」）からセッションにする。先に tool_events の列 session_id
/// （Claude Code の session id）を claude_session_id にし、次に表 actors を sessions に、列 actor_id・from_actor・to_actor を
/// session_id・from_session・to_session にする。どの表も行の数と中身（名を替えた列の値も）が替わらず、view は新しい名で引け、
/// 同じ出来事の鍵（claude_session_id から始まる unique）と足すだけの trigger は効き、前の名の表・view・索引・trigger は残らない。
#[tokio::test]
async fn migration_0009_renames_actors_to_sessions_and_keeps_every_row() {
    let path = temp_db("sessions");
    let old = path.with_file_name("migrations");
    tokio::fs::create_dir_all(&old).await.unwrap();
    for (file, _) in &RELEASED[..8] {
        tokio::fs::copy(migrations_dir().join(file), old.join(file))
            .await
            .unwrap();
    }
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .expect("DB を作る");
    sqlx::migrate::Migrator::new(old.as_path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .expect("0008 まで当てる");
    // 4.1.x の server が書いた形の行（どの表にも。efforts は 0001 が入れた行）。
    let setup = [
        "insert into actors(id, issuer, kind, prefix, n, name, sent_at, received_at, clock_skew)
         values('0193a000-0000-7000-8000-000000000001', 'tpm', 'ai', 'se', 1, 'se.1', '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z', 0),
               ('0193a000-0000-7000-8000-000000000002', 'tpm', 'ai', 'se', 2, 'se.2', '2026-11-24T10:01:00Z', '2026-11-24T10:01:00.000Z', 1)",
        "insert into labels(actor_id, key, value, received_at)
         values('0193a000-0000-7000-8000-000000000001', 'project', 'castlist', '2026-11-24T10:00:00.000Z')",
        "insert into bindings(actor_id, issuer, type, value, is_key, sent_at, received_at)
         values('0193a000-0000-7000-8000-000000000001', 'tpm', 'claude.session', 's-1', 1, '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z'),
               ('0193a000-0000-7000-8000-000000000002', 'tpm', 'claude.session', 's-2', 1, '2026-11-24T10:01:00Z', '2026-11-24T10:01:00.000Z'),
               ('0193a000-0000-7000-8000-000000000001', 'tpm', 'cmux.workspace.ref', 'w-1', 0, '2026-11-24T10:02:00Z', '2026-11-24T10:02:00.000Z')",
        "insert into links(id, type, from_actor, to_actor, sent_at, received_at, clock_skew, body_hash)
         values('l-1', 'launched', '0193a000-0000-7000-8000-000000000001', '0193a000-0000-7000-8000-000000000002', '2026-11-24T10:01:00Z', '2026-11-24T10:01:00.000Z', 0, 'h-l')",
        "insert into events(id, actor_id, type, detail, sent_at, received_at, clock_skew, body_hash)
         values('e-1', '0193a000-0000-7000-8000-000000000001', 'entered', '{}', '2026-11-24T10:00:00Z', '2026-11-24T10:00:01.000Z', 0, 'h-e1'),
               ('e-2', '0193a000-0000-7000-8000-000000000002', 'entered', '{}', '2026-11-24T10:01:00Z', '2026-11-24T10:01:01.000Z', 0, 'h-e2'),
               ('e-3', '0193a000-0000-7000-8000-000000000002', 'closed', '{\"inferred\":true}', '2026-11-24T10:09:00Z', '2026-11-24T10:09:00.000Z', 0, 'h-e3')",
        "insert into models(name, first_seen_at) values('claude-opus-5-5', '2026-11-24T10:00:00.000Z')",
        "insert into settings(id, actor_id, model_id, effort_id, source, sent_at, received_at, clock_skew, body_hash)
         values(null, '0193a000-0000-7000-8000-000000000001', 1, (select id from efforts where name = 'high'), 'requested',
                '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z', 0, null),
               ('s-o', '0193a000-0000-7000-8000-000000000001', 1, (select id from efforts where name = 'max'), 'observed',
                '2026-11-24T10:03:00Z', '2026-11-24T10:03:00.000Z', 0, 'h-s')",
        "insert into usage(id, actor_id, model_id, speed, service_tier, from_at, to_at, api_request_count,
                           input_tokens, output_tokens, cache_read_tokens, cache_write_5m_tokens, cache_write_1h_tokens,
                           web_search_requests, web_fetch_requests, cost_micro_usd, peak_total_input_tokens, buckets,
                           sent_at, received_at, clock_skew, body_hash)
         values('u-1', '0193a000-0000-7000-8000-000000000001', 1, 'standard', 'standard', '2026-11-24T10:05:00.000Z', '2026-11-24T10:55:00.000Z', 3,
                30, 1200, 90000, 0, 4000, 2, 5, 250000, 61000, '[]',
                '2026-11-24T11:00:00Z', '2026-11-24T11:00:01.000Z', 0, 'h-u')",
        "insert into work(id, issuer, actor_id, kind, occurred_at, key, sent_at, received_at, clock_skew, body_hash)
         values('w-1', 'tpm', '0193a000-0000-7000-8000-000000000002', 'done', '2026-11-24T10:08:00.000Z', 't-1',
                '2026-11-24T10:08:00Z', '2026-11-24T10:08:01.000Z', 0, 'h-w')",
        "insert into request_intervals(id, issuer, actor_id, at, model, agent, interval_ms, context_tokens,
                                       cache_read_tokens, cache_write_5m_tokens, cache_write_1h_tokens, result,
                                       after_compaction, write_cost_micro_usd, sent_at, received_at, clock_skew, body_hash)
         values('r-1', 'tpm', '0193a000-0000-7000-8000-000000000001', '2026-11-24T10:05:00.000Z', 'claude-opus-5-5', null, 3900000, 150000, 0, 0, 150000,
                'miss', 0, 1875000, '2026-11-24T10:05:01Z', '2026-11-24T10:05:02.000Z', 0, 'h-r')",
        "insert into tool_events(session_id, event_seq, at, kind, tool, from_code, success, duration_ms, input_bytes,
                                 result_bytes, received_at)
         values('s-1', 1, '2026-11-24T10:04:00.000Z', 'tool', 'Bash', 0, 1, 12, 40, 300, '2026-11-24T10:04:01.000Z'),
               ('s-2', 1, '2026-11-24T10:04:00.000Z', 'tool', 'Read', 1, 0, null, null, null, '2026-11-24T10:04:01.000Z')",
    ];
    for sql in setup {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap();
    }
    // 表ごとの行（受けた順）の、みなの列の字。列は 0008 の表から引き、名を替える列は新しい名に読み替えて、0009 の後の表の列
    // （順も）と比べる。
    let tables = [
        ("actors", "sessions", 2),
        ("labels", "labels", 1),
        ("bindings", "bindings", 3),
        ("links", "links", 1),
        ("events", "events", 3),
        ("models", "models", 1),
        ("efforts", "efforts", 5),
        ("settings", "settings", 2),
        ("usage", "usage", 1),
        ("work", "work", 1),
        ("request_intervals", "request_intervals", 1),
        ("tool_events", "tool_events", 2),
    ];
    let renamed_column = |table: &str, column: String| match (table, column.as_str()) {
        ("tool_events", "session_id") => "claude_session_id".to_owned(),
        (_, "actor_id") => "session_id".to_owned(),
        (_, "from_actor") => "from_session".to_owned(),
        (_, "to_actor") => "to_session".to_owned(),
        _ => column,
    };
    let rows = |table: &str, columns: &[String]| {
        let order = if matches!(table, "models" | "efforts") {
            "id"
        } else {
            "seq"
        };
        let columns = columns.join(", ");
        format!(
            "select count(*), coalesce(json_group_array(json_array({columns})), '[]')
             from (select * from {table} order by {order})"
        )
    };
    let column_names =
        |table: &str| format!("select name from pragma_table_info('{table}') order by cid");
    let mut before = Vec::new();
    for (table, _, count) in &tables {
        let columns: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(column_names(table)))
            .fetch_all(&pool)
            .await
            .unwrap();
        let (n, json): (i64, String) = sqlx::query_as(sqlx::AssertSqlSafe(rows(table, &columns)))
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, *count, "{table}: 前の行の数");
        let columns: Vec<String> = columns
            .into_iter()
            .map(|c| renamed_column(table, c))
            .collect();
        before.push((columns, n, json));
    }
    let actors_seq: i64 =
        sqlx::query_scalar("select seq from sqlite_sequence where name = 'actors'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(actors_seq, 2);
    pool.close().await;

    let db = std::sync::Arc::new(Db::open(&path).await.expect("0009 を当てて開く"));
    let versions: Vec<i64> =
        sqlx::query_scalar("select version from _sqlx_migrations order by version")
            .fetch_all(db.read())
            .await
            .unwrap();
    assert_eq!(
        versions,
        vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]
    );
    for ((_, table, _), (columns, n, json)) in tables.iter().zip(&before) {
        let got: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(column_names(table)))
            .fetch_all(db.read())
            .await
            .unwrap();
        // 0010（AI-82）・0012（t-6pqc）・0014（t-ga44）が終わりに足す列のほかは、0009 の後の列と同じ。
        let added: &[&str] = match *table {
            "sessions" => &["cli", "external_key"],
            "usage" => &[
                "effort_id",
                "long_request_count",
                "long_extra_cost_micro_usd",
                "long_threshold_tokens",
            ],
            _ => &[],
        };
        let want: Vec<String> = columns
            .iter()
            .cloned()
            .chain(added.iter().map(|c| (*c).to_owned()))
            .collect();
        assert_eq!(got, want, "{table}: 列");
        let got: (i64, String) = sqlx::query_as(sqlx::AssertSqlSafe(rows(table, columns)))
            .fetch_one(db.read())
            .await
            .unwrap();
        assert_eq!(got, (*n, json.clone()), "{table}");
    }
    // view は新しい名で引ける（中身も前の view と同じ決まり）。
    let state: Vec<(String, Option<String>, i64, Option<String>)> = sqlx::query_as(
        "select session_id, presence, present, exited_at from session_state order by session_id",
    )
    .fetch_all(db.read())
    .await
    .unwrap();
    assert_eq!(
        state,
        [
            (
                "0193a000-0000-7000-8000-000000000001".to_owned(),
                Some("entered".to_owned()),
                1,
                None
            ),
            (
                "0193a000-0000-7000-8000-000000000002".to_owned(),
                Some("closed".to_owned()),
                0,
                Some("2026-11-24T10:09:00.000Z".to_owned())
            ),
        ]
    );
    let settings: Vec<(String, String, String, String)> = sqlx::query_as(
        "select session_id, model, effort, source from session_current_settings order by session_id",
    )
    .fetch_all(db.read())
    .await
    .unwrap();
    assert_eq!(
        settings,
        [(
            "0193a000-0000-7000-8000-000000000001".to_owned(),
            "claude-opus-5-5".to_owned(),
            "max".to_owned(),
            "observed".to_owned()
        )]
    );
    let bindings: Vec<String> = sqlx::query_scalar(
        "select session_id || ' ' || type || ' ' || value from session_current_bindings
         order by session_id, type",
    )
    .fetch_all(db.read())
    .await
    .unwrap();
    assert_eq!(
        bindings,
        [
            "0193a000-0000-7000-8000-000000000001 claude.session s-1",
            "0193a000-0000-7000-8000-000000000001 cmux.workspace.ref w-1",
            "0193a000-0000-7000-8000-000000000002 claude.session s-2"
        ]
    );
    // 前の名の物（表・view・索引・trigger）は無く、残った物の定義（外のキー・CHECK・unique）にも前の名は無い。
    let old: Vec<String> = sqlx::query_scalar(
        "select type || ' ' || name from sqlite_master
         where name like '%actor%' or tbl_name like '%actor%' or sql like '%actor%' order by type, name",
    )
    .fetch_all(db.read())
    .await
    .unwrap();
    assert!(old.is_empty(), "{old:?}");
    let renamed: Vec<String> = sqlx::query_scalar(
        "select type || ' ' || name from sqlite_master
         where name like '%session%' and name not like 'sqlite_%' order by type, name",
    )
    .fetch_all(db.read())
    .await
    .unwrap();
    assert_eq!(
        renamed,
        [
            "index bindings_session_type",
            "index events_session_type",
            "index request_intervals_session",
            "index sessions_received",
            "index sessions_skew",
            "index settings_session",
            "index usage_session",
            "index work_session",
            "table sessions",
            "trigger sessions_no_delete",
            "trigger sessions_no_update",
            "view session_current_bindings",
            "view session_current_settings",
            "view session_state",
        ]
    );
    let broken: Vec<(String,)> = sqlx::query_as("select \"table\" from pragma_foreign_key_check")
        .fetch_all(db.read())
        .await
        .unwrap();
    assert!(broken.is_empty(), "{broken:?}");
    // 同じ出来事の鍵は、名を替えた列 claude_session_id から始まる unique のまま（同じ値の 2 行目は断る）。
    let duplicate = sqlx::query(
        "insert into tool_events(claude_session_id, event_seq, at, kind, tool, from_code, success, received_at)
         values('s-1', 1, '2026-11-24T10:04:00.000Z', 'tool', 'Bash', 0, 1, '2026-11-24T10:04:02.000Z')",
    )
    .execute(db.write())
    .await;
    assert!(
        duplicate.is_err_and(|e| e
            .to_string()
            .contains("UNIQUE constraint failed: tool_events.claude_session_id")),
        "同じ出来事の 2 行目を断らない"
    );
    // 名を替えた表と列の unique も効く（sessions の id・(issuer, name)・(issuer, prefix, n) と、links_launched）。
    for (sql, want) in [
        (
            "insert into sessions(id, issuer, kind, prefix, n, name, sent_at, received_at, clock_skew)
             values('0193a000-0000-7000-8000-000000000001', 'tpm', 'ai', 'se', 9, 'se.9', '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z', 0)",
            "UNIQUE constraint failed: sessions.id",
        ),
        (
            "insert into sessions(id, issuer, kind, prefix, n, name, sent_at, received_at, clock_skew)
             values('0193a000-0000-7000-8000-000000000009', 'tpm', 'ai', 'se', 9, 'se.1', '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z', 0)",
            "UNIQUE constraint failed: sessions.issuer, sessions.name",
        ),
        (
            "insert into sessions(id, issuer, kind, prefix, n, name, sent_at, received_at, clock_skew)
             values('0193a000-0000-7000-8000-000000000009', 'tpm', 'ai', 'se', 1, 'se.9', '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z', 0)",
            "UNIQUE constraint failed: sessions.issuer, sessions.prefix, sessions.n",
        ),
        (
            "insert into links(id, type, from_session, to_session, sent_at, received_at, clock_skew, body_hash)
             values('l-2', 'launched', '0193a000-0000-7000-8000-000000000001', '0193a000-0000-7000-8000-000000000002', '2026-11-24T10:02:00Z', '2026-11-24T10:02:00.000Z', 0, 'h-l2')",
            "UNIQUE constraint failed: links.to_session",
        ),
    ] {
        let refused = sqlx::query(sqlx::AssertSqlSafe(sql)).execute(db.write()).await;
        assert!(
            refused.as_ref().is_err_and(|e| e.to_string().contains(want)),
            "{want}: {refused:?}"
        );
    }
    // 番号の続き（sqlite_sequence）も sessions に移り、0009 の後に足した行は前の最大より大きい seq を受ける。
    let sequences: Vec<String> =
        sqlx::query_scalar("select name from sqlite_sequence where name in ('actors', 'sessions')")
            .fetch_all(db.read())
            .await
            .unwrap();
    assert_eq!(sequences, ["sessions"]);
    sqlx::query(
        "insert into sessions(id, issuer, kind, prefix, n, name, sent_at, received_at, clock_skew)
         values('0193a000-0000-7000-8000-000000000003', 'tpm', 'ai', 'se', 3, 'se.3', '2026-11-24T10:10:00Z', '2026-11-24T10:10:00.000Z', 0)",
    )
    .execute(db.write())
    .await
    .unwrap();
    let seq: i64 = sqlx::query_scalar(
        "select seq from sessions where id = '0193a000-0000-7000-8000-000000000003'",
    )
    .fetch_one(db.read())
    .await
    .unwrap();
    assert!(seq > actors_seq, "{seq}");
    // 足すだけの trigger は、どの表にも効く（sessions は新しい名で付け直した物）。
    for (table, column) in [
        ("sessions", "name"),
        ("labels", "value"),
        ("bindings", "value"),
        ("links", "sent_at"),
        ("events", "sent_at"),
        ("settings", "sent_at"),
        ("usage", "sent_at"),
        ("work", "sent_at"),
        ("request_intervals", "sent_at"),
        ("tool_events", "tool"),
        ("models", "name"),
        ("efforts", "name"),
    ] {
        for sql in [
            format!("update {table} set {column} = {column} || 'x'"),
            format!("delete from {table}"),
        ] {
            let refused = sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
                .execute(db.write())
                .await;
            assert!(
                refused.is_err_and(|e| e.to_string().contains(&format!("append-only: {table}"))),
                "{sql}"
            );
        }
    }
    // server は新しい名で読む（セッション・状態・結び付き・ラベル・線）。
    let app = castlist::app(db.clone());
    for (uri, check) in [
        ("/api/sessions/0193a000-0000-7000-8000-000000000001", "se.1"),
        ("/api/sessions/0193a000-0000-7000-8000-000000000002", "se.2"),
    ] {
        let response = tower::ServiceExt::oneshot(app.clone(), common::get(uri))
            .await
            .unwrap();
        let status = response.status();
        let bytes = http_body_util::BodyExt::collect(response.into_body())
            .await
            .unwrap()
            .to_bytes();
        let answer: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(status, axum::http::StatusCode::OK, "{uri}: {answer}");
        assert_eq!(answer["name"], check, "{answer}");
        if check == "se.1" {
            assert_eq!(answer["labels"]["project"], "castlist", "{answer}");
            assert_eq!(answer["state"]["presence"], "entered", "{answer}");
            assert_eq!(
                answer["bindings"].as_array().map(Vec::len),
                Some(2),
                "{answer}"
            );
        } else {
            assert_eq!(answer["state"]["presence"], "closed", "{answer}");
            assert_eq!(answer["state"]["inferred"], true, "{answer}");
        }
    }
    db.close().await;
    common::remove_db(&path);
}

/// 要求を 1 つ通し、状態と本文（JSON）を返す。
async fn call(
    app: &axum::Router,
    request: axum::http::Request<axum::body::Body>,
) -> (axum::http::StatusCode, serde_json::Value) {
    let response = tower::ServiceExt::oneshot(app.clone(), request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = http_body_util::BodyExt::collect(response.into_body())
        .await
        .unwrap()
        .to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

/// 0010（AI-82）: 0009 までの DB に、セッションの CLI（sessions.cli）と使用量の effort（usage.effort_id）の列を足すだけ。
/// 前の行は替わらず（足した列は NULL）、前に受けた使用量の行の送り直しは 200、effort を付けた送り直しは 409（前の行は替わらない）。
/// 前のセッションの CLI は、読む時に鍵の付随する id の種類から引く（claude.session は claude・codex.session は codex・
/// ほかの種類は無い）。
#[tokio::test]
async fn migration_0010_adds_the_cli_and_effort_columns_and_old_rows_read_as_before() {
    use axum::http::StatusCode;
    let path = temp_db("cli-effort");
    let old = path.with_file_name("migrations");
    tokio::fs::create_dir_all(&old).await.unwrap();
    for (file, _) in &RELEASED[..9] {
        tokio::fs::copy(migrations_dir().join(file), old.join(file))
            .await
            .unwrap();
    }
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .expect("DB を作る");
    sqlx::migrate::Migrator::new(old.as_path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .expect("0009 まで当てる");
    // 6.0.x の server が書いた形の行。使用量の行の写しは、tests/usage.rs の the_hash_of_a_body_without_cost_parts_stays_as_before
    // の本文の物。
    let claude = "0193a000-0000-7000-8000-000000000001";
    let codex = "0193a000-0000-7000-8000-000000000002";
    let person = "0193a000-0000-7000-8000-000000000003";
    let setup = [
        format!(
            "insert into sessions(id, issuer, kind, prefix, n, name, sent_at, received_at, clock_skew)
             values('{claude}', 'tpm', 'ai', 'se', 1, 'se.1', '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z', 0),
                   ('{codex}', 'tpm', 'ai', 'staff', 1, 'staff.1', '2026-11-24T10:01:00Z', '2026-11-24T10:01:00.000Z', 0),
                   ('{person}', 'tpm', 'human', 'pm', 1, 'pm.1', '2026-11-24T10:02:00Z', '2026-11-24T10:02:00.000Z', 0)"
        ),
        format!(
            "insert into bindings(session_id, issuer, type, value, is_key, sent_at, received_at)
             values('{claude}', 'tpm', 'claude.session', 's-1', 1, '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z'),
                   ('{claude}', 'tpm', 'cmux.workspace.ref', 'w-1', 0, '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z'),
                   ('{codex}', 'tpm', 'codex.session', 'c-1', 1, '2026-11-24T10:01:00Z', '2026-11-24T10:01:00.000Z'),
                   ('{person}', 'tpm', 'tpm.person', 'pm', 1, '2026-11-24T10:02:00Z', '2026-11-24T10:02:00.000Z')"
        ),
        "insert into models(name, first_seen_at) values('claude-opus-5-5', '2026-11-24T10:00:00.000Z')".to_owned(),
        format!(
            "insert into usage(id, session_id, model_id, speed, service_tier, from_at, to_at, api_request_count,
                               input_tokens, output_tokens, cache_read_tokens, cache_write_5m_tokens, cache_write_1h_tokens,
                               web_search_requests, web_fetch_requests, cost_micro_usd, peak_total_input_tokens, buckets,
                               sent_at, received_at, clock_skew, body_hash)
             values('u-old', '{claude}', 1, 'standard', 'standard', '2026-11-24T10:05:00.000Z', '2026-11-24T10:55:00.000Z', 3,
                    30, 1200, 90000, 0, 4000, 2, 5, 250000, 61000,
                    '[{{\"apiRequestCount\":1,\"bucket\":1,\"costMicroUsd\":50000}},{{\"apiRequestCount\":2,\"bucket\":2,\"costMicroUsd\":200000}}]',
                    '2026-11-24T11:00:00Z', '2026-11-24T11:00:01.000Z', 0,
                    'c43ccd2a59ca41d857f17c1645450cc7783043eec8a7360fa4e06d3dccad12c5')"
        ),
    ];
    for sql in setup {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap();
    }
    pool.close().await;

    let db = std::sync::Arc::new(Db::open(&path).await.expect("0010 を当てて開く"));
    let versions: Vec<i64> =
        sqlx::query_scalar("select version from _sqlx_migrations order by version")
            .fetch_all(db.read())
            .await
            .unwrap();
    assert_eq!(
        versions,
        vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]
    );
    // 足した列は、前の行では NULL（行は書き替えない）。
    let cli: Vec<Option<String>> = sqlx::query_scalar("select cli from sessions order by seq")
        .fetch_all(db.read())
        .await
        .unwrap();
    assert_eq!(cli, [None, None, None]);
    let effort: Option<i64> = sqlx::query_scalar("select effort_id from usage where id = 'u-old'")
        .fetch_one(db.read())
        .await
        .unwrap();
    assert_eq!(effort, None);
    let app = castlist::app(db.clone());
    // 前のセッションの CLI は、鍵の種類から引く。
    for (id, want) in [
        (claude, serde_json::json!("claude")),
        (codex, serde_json::json!("codex")),
        (person, serde_json::Value::Null),
    ] {
        let (status, answer) = call(&app, common::get(&format!("/api/sessions/{id}"))).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert_eq!(
            answer.get("cli").cloned().unwrap_or_default(),
            want,
            "{id}: {answer}"
        );
    }
    // 前の形の送り直しは 200（effort は無い）、effort を付けると 409。
    let body = serde_json::json!({
        "issuer": "tpm",
        "by": "claude.session:s-1",
        "model": "claude-opus-5-5",
        "speed": "standard",
        "serviceTier": "standard",
        "fromAt": "2026-11-24T10:05:00Z",
        "toAt": "2026-11-24T10:55:00Z",
        "apiRequestCount": 3,
        "inputTokens": 30,
        "outputTokens": 1200,
        "cacheReadTokens": 90000,
        "cacheWrite5mTokens": 0,
        "cacheWrite1hTokens": 4000,
        "webSearchRequests": 2,
        "webFetchRequests": 5,
        "costMicroUsd": 250_000,
        "peakTotalInputTokens": 61000,
        "buckets": [
            { "bucket": 1, "apiRequestCount": 1, "costMicroUsd": 50000 },
            { "bucket": 2, "apiRequestCount": 2, "costMicroUsd": 200_000 },
        ],
        "sentAt": "2026-11-24T11:00:00Z",
    });
    let (status, answer) = call(&app, common::put("/api/usage/u-old", &body)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert!(answer.get("effort").is_none(), "{answer}");
    let mut with_effort = body.clone();
    with_effort["effort"] = serde_json::json!("high");
    let (status, answer) = call(&app, common::put("/api/usage/u-old", &with_effort)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{answer}");
    let effort: Option<i64> = sqlx::query_scalar("select effort_id from usage where id = 'u-old'")
        .fetch_one(db.read())
        .await
        .unwrap();
    assert_eq!(effort, None, "409 の後も前の行は替わらない");
    // 一覧の答えのセッションにも、引いた CLI が載る。
    let (status, answer) = call(
        &app,
        common::get("/api/usage?from=2026-11-24T00:00:00Z&to=2026-11-25T00:00:00Z"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["sessions"][0]["cli"], "claude", "{answer}");
    assert!(answer["usage"][0].get("effort").is_none(), "{answer}");
    db.close().await;
    common::remove_db(&path);
}

/// 0011（t-5f7p）: 0010 までの DB に、待ちの表（waits）を足すだけ。前の行は替わらず、前のセッションの待ちを足せて、
/// 一覧の include=wait で読める（前のセッションの待ちの無い行は、wait の欄が無い）。
#[tokio::test]
async fn migration_0011_adds_the_waits_table_and_old_sessions_take_waits() {
    use axum::http::StatusCode;
    let path = temp_db("waits");
    let old = path.with_file_name("migrations");
    tokio::fs::create_dir_all(&old).await.unwrap();
    for (file, _) in &RELEASED[..10] {
        tokio::fs::copy(migrations_dir().join(file), old.join(file))
            .await
            .unwrap();
    }
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .expect("DB を作る");
    sqlx::migrate::Migrator::new(old.as_path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .expect("0010 まで当てる");
    // 6.1.x の server が書いた形の行（セッション 2 つ）。
    let se = "0193a000-0000-7000-8000-000000000001";
    let other = "0193a000-0000-7000-8000-000000000002";
    let setup = [
        format!(
            "insert into sessions(id, issuer, kind, prefix, n, name, sent_at, received_at, clock_skew, cli)
             values('{se}', 'tpm', 'ai', 'se', 1, 'se.1', '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z', 0, 'claude'),
                   ('{other}', 'tpm', 'ai', 'se', 2, 'se.2', '2026-11-24T10:01:00Z', '2026-11-24T10:01:00.000Z', 0, null)"
        ),
        format!(
            "insert into labels(session_id, key, value, received_at)
             values('{se}', 'project', 'castlist', '2026-11-24T10:00:00.000Z'),
                   ('{other}', 'project', 'castlist', '2026-11-24T10:01:00.000Z')"
        ),
        format!(
            "insert into bindings(session_id, issuer, type, value, is_key, sent_at, received_at)
             values('{se}', 'tpm', 'claude.session', 's-1', 1, '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z'),
                   ('{other}', 'tpm', 'claude.session', 's-2', 1, '2026-11-24T10:01:00Z', '2026-11-24T10:01:00.000Z')"
        ),
    ];
    for sql in setup {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap();
    }
    pool.close().await;

    let db = std::sync::Arc::new(Db::open(&path).await.expect("0011 を当てて開く"));
    let versions: Vec<i64> =
        sqlx::query_scalar("select version from _sqlx_migrations order by version")
            .fetch_all(db.read())
            .await
            .unwrap();
    assert_eq!(
        versions,
        vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]
    );
    let waits: i64 = sqlx::query_scalar("select count(*) from waits")
        .fetch_one(db.read())
        .await
        .unwrap();
    assert_eq!(waits, 0);
    let app = castlist::app(db.clone());
    let body = serde_json::json!({
        "issuer": "tpm",
        "by": "claude.session:s-1",
        "n": 1,
        "kind": "work",
        "text": "作業中",
        "hand": false,
        "changedAt": "2026-11-24T10:05:00Z",
        "sentAt": "2026-11-24T10:05:00Z",
    });
    let (status, answer) = call(&app, common::put("/api/waits/a-1", &body)).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    assert_eq!(answer["sessionId"], se, "{answer}");
    let (status, answer) = call(
        &app,
        common::get("/api/sessions?label=project%3Acastlist&include=wait"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let rows = answer["sessions"].as_array().expect("sessions");
    let row = |id: &str| rows.iter().find(|r| r["id"] == id).expect("行");
    assert_eq!(row(se)["wait"]["text"], "作業中", "{answer}");
    assert!(row(other).get("wait").is_none(), "{answer}");
    db.close().await;
    common::remove_db(&path);
}

/// 0012（t-6pqc）: 0011 までの DB に、使用量の長い入力の割増の列（usage.long_request_count・long_extra_cost_micro_usd・
/// long_threshold_tokens）を足すだけ。前の行は替わらず（足した列は NULL）、一覧の行に欄が無い。前の形の送り直しは 200、
/// 割増を付けた送り直しは 409（前の行は替わらない）。新しい行には割増を付けられる。
#[tokio::test]
async fn migration_0012_adds_the_long_input_columns_and_old_rows_read_as_before() {
    use axum::http::StatusCode;
    let path = temp_db("usage-long");
    let old = path.with_file_name("migrations");
    tokio::fs::create_dir_all(&old).await.unwrap();
    for (file, _) in &RELEASED[..11] {
        tokio::fs::copy(migrations_dir().join(file), old.join(file))
            .await
            .unwrap();
    }
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .expect("DB を作る");
    sqlx::migrate::Migrator::new(old.as_path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .expect("0011 まで当てる");
    // 6.3.x の server が書いた形の行。使用量の行の写しは、0010 の試験と同じ本文の物（effort は無い）。
    let se = "0193a000-0000-7000-8000-000000000001";
    let setup = [
        format!(
            "insert into sessions(id, issuer, kind, prefix, n, name, sent_at, received_at, clock_skew, cli)
             values('{se}', 'tpm', 'ai', 'se', 1, 'se.1', '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z', 0, 'claude')"
        ),
        format!(
            "insert into bindings(session_id, issuer, type, value, is_key, sent_at, received_at)
             values('{se}', 'tpm', 'claude.session', 's-1', 1, '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z')"
        ),
        "insert into models(name, first_seen_at) values('claude-opus-5-5', '2026-11-24T10:00:00.000Z')".to_owned(),
        format!(
            "insert into usage(id, session_id, model_id, speed, service_tier, from_at, to_at, api_request_count,
                               input_tokens, output_tokens, cache_read_tokens, cache_write_5m_tokens, cache_write_1h_tokens,
                               web_search_requests, web_fetch_requests, cost_micro_usd, peak_total_input_tokens, buckets,
                               sent_at, received_at, clock_skew, body_hash)
             values('u-old', '{se}', 1, 'standard', 'standard', '2026-11-24T10:05:00.000Z', '2026-11-24T10:55:00.000Z', 3,
                    30, 1200, 90000, 0, 4000, 2, 5, 250000, 61000,
                    '[{{\"apiRequestCount\":1,\"bucket\":1,\"costMicroUsd\":50000}},{{\"apiRequestCount\":2,\"bucket\":2,\"costMicroUsd\":200000}}]',
                    '2026-11-24T11:00:00Z', '2026-11-24T11:00:01.000Z', 0,
                    'c43ccd2a59ca41d857f17c1645450cc7783043eec8a7360fa4e06d3dccad12c5')"
        ),
    ];
    for sql in setup {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap();
    }
    pool.close().await;

    let db = std::sync::Arc::new(Db::open(&path).await.expect("0012 を当てて開く"));
    let versions: Vec<i64> =
        sqlx::query_scalar("select version from _sqlx_migrations order by version")
            .fetch_all(db.read())
            .await
            .unwrap();
    assert_eq!(
        versions,
        vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]
    );
    let long_of_old_row = async || -> (Option<i64>, Option<i64>, Option<i64>) {
        sqlx::query_as(
            "select long_request_count, long_extra_cost_micro_usd, long_threshold_tokens from usage where id = 'u-old'",
        )
        .fetch_one(db.read())
        .await
        .unwrap()
    };
    assert_eq!(long_of_old_row().await, (None, None, None));
    let app = castlist::app(db.clone());
    let body = serde_json::json!({
        "issuer": "tpm",
        "by": "claude.session:s-1",
        "model": "claude-opus-5-5",
        "speed": "standard",
        "serviceTier": "standard",
        "fromAt": "2026-11-24T10:05:00Z",
        "toAt": "2026-11-24T10:55:00Z",
        "apiRequestCount": 3,
        "inputTokens": 30,
        "outputTokens": 1200,
        "cacheReadTokens": 90000,
        "cacheWrite5mTokens": 0,
        "cacheWrite1hTokens": 4000,
        "webSearchRequests": 2,
        "webFetchRequests": 5,
        "costMicroUsd": 250_000,
        "peakTotalInputTokens": 61000,
        "buckets": [
            { "bucket": 1, "apiRequestCount": 1, "costMicroUsd": 50000 },
            { "bucket": 2, "apiRequestCount": 2, "costMicroUsd": 200_000 },
        ],
        "sentAt": "2026-11-24T11:00:00Z",
    });
    let (status, answer) = call(&app, common::put("/api/usage/u-old", &body)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert!(answer.get("longRequestCount").is_none(), "{answer}");
    let mut with_long = body.clone();
    with_long["longRequestCount"] = serde_json::json!(0);
    with_long["longExtraCostMicroUsd"] = serde_json::json!(0);
    let (status, answer) = call(&app, common::put("/api/usage/u-old", &with_long)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{answer}");
    assert_eq!(
        long_of_old_row().await,
        (None, None, None),
        "409 の後も前の行は替わらない"
    );
    let (status, answer) = call(&app, common::put("/api/usage/u-new", &with_long)).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    let (status, answer) = call(
        &app,
        common::get("/api/usage?from=2026-11-24T00:00:00Z&to=2026-11-25T00:00:00Z"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let rows = answer["usage"].as_array().expect("usage");
    assert_eq!(rows.len(), 2, "{answer}");
    for field in [
        "longRequestCount",
        "longExtraCostMicroUsd",
        "longThresholdTokens",
    ] {
        assert!(rows[0].get(field).is_none(), "{field}: {answer}");
    }
    assert_eq!(rows[1]["longRequestCount"], 0, "{answer}");
    db.close().await;
    common::remove_db(&path);
}

/// waits の行（列をみな）。
#[derive(Debug, PartialEq, sqlx::FromRow)]
struct WaitRow {
    seq: i64,
    id: String,
    issuer: String,
    session_id: String,
    n: i64,
    kind: String,
    text: Option<String>,
    hand: i64,
    changed_at: String,
    sent_at: String,
    received_at: String,
    clock_skew: i64,
    body_hash: String,
}

async fn wait_rows(pool: &sqlx::SqlitePool) -> Vec<WaitRow> {
    sqlx::query_as(
        "select seq, id, issuer, session_id, n, kind, text, hand, changed_at, sent_at, received_at, clock_skew, body_hash
         from waits order by seq",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

/// sqlite_master の waits の物（種類・名・字）。
async fn waits_schema(pool: &sqlx::SqlitePool) -> Vec<(String, String, Option<String>)> {
    sqlx::query_as(
        "select type, name, sql from sqlite_master where tbl_name = 'waits' order by type, name",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn waits_sequence(pool: &sqlx::SqlitePool) -> Option<i64> {
    sqlx::query_scalar("select seq from sqlite_sequence where name = 'waits'")
        .fetch_optional(pool)
        .await
        .unwrap()
}

/// 0013 の試験の前の DB: 0012 まで当て、6.4.x の server が書いた形の行（セッション 2 つと待ち 4 つ。pm の待ち・text の
/// 無い待ち・時計のずれた待ちを含む）を入れた物。開いた pool も返す（呼ぶ側が読んでから閉じる）。
async fn waits_db_at_0012(name: &str) -> (PathBuf, sqlx::SqlitePool) {
    let path = temp_db(name);
    let old = path.with_file_name("migrations");
    tokio::fs::create_dir_all(&old).await.unwrap();
    for (file, _) in &RELEASED[..12] {
        tokio::fs::copy(migrations_dir().join(file), old.join(file))
            .await
            .unwrap();
    }
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .expect("DB を作る");
    sqlx::migrate::Migrator::new(old.as_path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .expect("0012 まで当てる");
    let (se, other) = (WAITS_SE, WAITS_OTHER);
    let setup = [
        format!(
            "insert into sessions(id, issuer, kind, prefix, n, name, sent_at, received_at, clock_skew, cli)
             values('{se}', 'tpm', 'ai', 'se', 1, 'se.1', '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z', 0, 'claude'),
                   ('{other}', 'tpm', 'ai', 'se', 2, 'se.2', '2026-11-24T10:01:00Z', '2026-11-24T10:01:00.000Z', 0, null)"
        ),
        format!(
            "insert into labels(session_id, key, value, received_at)
             values('{se}', 'project', 'castlist', '2026-11-24T10:00:00.000Z'),
                   ('{other}', 'project', 'castlist', '2026-11-24T10:01:00.000Z')"
        ),
        format!(
            "insert into bindings(session_id, issuer, type, value, is_key, sent_at, received_at)
             values('{se}', 'tpm', 'claude.session', 's-1', 1, '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z'),
                   ('{other}', 'tpm', 'claude.session', 's-2', 1, '2026-11-24T10:01:00Z', '2026-11-24T10:01:00.000Z')"
        ),
        format!(
            "insert into waits(id, issuer, session_id, n, kind, text, hand, changed_at, sent_at, received_at, clock_skew, body_hash)
             values('w-1', 'tpm', '{se}', 1, 'work', '作業中: 計画を書く', 0, '2026-11-24T10:05:00.000Z', '2026-11-24T10:05:00Z', '2026-11-24T10:05:01.000Z', 0, 'h-1'),
                   ('w-2', 'tpm', '{se}', 2, 'pm', null, 1, '2026-11-24T10:06:00.000Z', '2026-11-24T10:06:00Z', '2026-11-24T10:06:01.000Z', 0, 'h-2'),
                   ('w-3', 'tpm', '{other}', 1, 'tpm', '回答待ち(TPM): 次の依頼', 0, '2026-11-24T10:20:00.000Z', '2026-11-24T10:07:00Z', '2026-11-24T10:07:01.000Z', 1, 'h-3'),
                   ('w-4', 'tpm', '{other}', 2, 'review', null, 0, '2026-11-24T10:08:00.000Z', '2026-11-24T10:08:00Z', '2026-11-24T10:08:01.000Z', 0, 'h-4')"
        ),
    ];
    for sql in setup {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap();
    }
    (path, pool)
}

/// [`waits_db_at_0012`] のセッション（待ち 2 つずつ）。
const WAITS_SE: &str = "0193a000-0000-7000-8000-000000000001";
const WAITS_OTHER: &str = "0193a000-0000-7000-8000-000000000002";

/// 0013（t-pdu8）: 0012 までの DB の待ちの表（waits）を作り直し、種類の CHECK に ceo を足す。前の行は seq・id・n・種類・
/// 時刻・本文の写しまでみな同じで、sqlite_master の表の字は CHECK のほかは同じ、索引と足すだけの trigger は同じ名と字で
/// 付き、前の表（waits_old）は残らない。autoincrement の続きも引き継ぐ（後から足す行の seq は前のどの seq より大きい）。
/// ceo の待ちを足して一覧で読め、pm の待ちも今までどおり足せる（同じ本文の送り直しは 200）。UPDATE・DELETE は trigger が断り、
/// 知らない種類は CHECK が断る。
#[tokio::test]
async fn migration_0013_rebuilds_the_waits_table_with_ceo_and_keeps_every_row() {
    use axum::http::StatusCode;
    let (path, pool) = waits_db_at_0012("waits-ceo").await;
    let (se, other) = (WAITS_SE, WAITS_OTHER);
    let rows_before = wait_rows(&pool).await;
    let schema_before = waits_schema(&pool).await;
    let sequence_before = waits_sequence(&pool).await;
    assert_eq!(rows_before.len(), 4);
    assert_eq!(sequence_before, Some(4));
    pool.close().await;

    let db = std::sync::Arc::new(Db::open(&path).await.expect("0013 を当てて開く"));
    let versions: Vec<i64> =
        sqlx::query_scalar("select version from _sqlx_migrations order by version")
            .fetch_all(db.read())
            .await
            .unwrap();
    assert_eq!(
        versions,
        vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]
    );
    // 行は 1 つも替わらない。
    assert_eq!(wait_rows(db.read()).await, rows_before);
    // 表の字は CHECK のほかは同じ。索引（unique の自動の物）と trigger は同じ名と字。
    let want: Vec<(String, String, Option<String>)> = schema_before
        .iter()
        .map(|(t, n, sql)| {
            let sql = if t == "table" {
                let s = sql.as_deref().unwrap();
                assert_eq!(s.matches("'pm', 'tpm'").count(), 1, "{s}");
                Some(s.replace("'pm', 'tpm'", "'pm', 'ceo', 'tpm'"))
            } else {
                sql.clone()
            };
            (t.clone(), n.clone(), sql)
        })
        .collect();
    assert_eq!(waits_schema(db.read()).await, want);
    let names: Vec<&str> = want.iter().map(|(_, n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "sqlite_autoindex_waits_1",
            "sqlite_autoindex_waits_2",
            "waits",
            "waits_no_delete",
            "waits_no_update",
        ]
    );
    let left: i64 = sqlx::query_scalar(
        "select count(*) from sqlite_master
         where name like '%waits_old%' or tbl_name like '%waits_old%' or sql like '%waits_old%'",
    )
    .fetch_one(db.read())
    .await
    .unwrap();
    assert_eq!(
        left, 0,
        "前の表と、その索引・trigger も、それを名指す字も残らない"
    );
    let old_sequence: i64 =
        sqlx::query_scalar("select count(*) from sqlite_sequence where name = 'waits_old'")
            .fetch_one(db.read())
            .await
            .unwrap();
    assert_eq!(old_sequence, 0);
    assert_eq!(waits_sequence(db.read()).await, sequence_before);
    let fk: i64 = sqlx::query_scalar("select count(*) from pragma_foreign_key_check")
        .fetch_one(db.read())
        .await
        .unwrap();
    assert_eq!(fk, 0);

    // ceo の待ちを足せて、一覧で読める。
    let app = castlist::app(db.clone());
    let body = serde_json::json!({
        "issuer": "tpm",
        "by": "claude.session:s-1",
        "n": 3,
        "kind": "ceo",
        "text": "回答待ち(CEO): 計画の承認",
        "hand": false,
        "changedAt": "2026-11-24T10:30:00Z",
        "sentAt": "2026-11-24T10:30:00Z",
    });
    let (status, answer) = call(&app, common::put("/api/waits/w-5", &body)).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    assert_eq!(answer["kind"], "ceo", "{answer}");
    let (status, answer) = call(
        &app,
        common::get("/api/sessions?label=project%3Acastlist&include=wait"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let rows = answer["sessions"].as_array().expect("sessions");
    let row = |id: &str| rows.iter().find(|r| r["id"] == id).expect("行");
    assert_eq!(row(se)["wait"]["kind"], "ceo", "{answer}");
    assert_eq!(
        row(se)["wait"]["text"],
        "回答待ち(CEO): 計画の承認",
        "{answer}"
    );
    assert_eq!(row(other)["wait"]["kind"], "review", "{answer}");
    // 後から足した行の seq は、前のどの seq よりも大きい。
    let new_seq: i64 = sqlx::query_scalar("select seq from waits where id = 'w-5'")
        .fetch_one(db.read())
        .await
        .unwrap();
    let max_before = rows_before.iter().map(|r| r.seq).max().unwrap();
    assert!(new_seq > max_before, "{new_seq} > {max_before}");
    // pm は前の名として受け続ける。
    let mut pm = body.clone();
    pm["n"] = serde_json::json!(4);
    pm["kind"] = serde_json::json!("pm");
    pm["text"] = serde_json::json!("回答待ち(PM): 計画の承認");
    let (status, answer) = call(&app, common::put("/api/waits/w-6", &pm)).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    let (status, answer) = call(&app, common::put("/api/waits/w-6", &pm)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["kind"], "pm", "{answer}");
    assert_eq!(
        wait_rows(db.read()).await[..4],
        rows_before[..],
        "前の行は替わらない"
    );

    // 足すだけ: UPDATE と DELETE は trigger が断る。知らない種類は CHECK が断る。
    for sql in [
        "update waits set kind = 'ceo' where id = 'w-2'",
        "delete from waits where id = 'w-1'",
    ] {
        let e = sqlx::query(sql)
            .execute(db.write())
            .await
            .expect_err("断る");
        assert!(e.to_string().contains("append-only: waits"), "{sql}: {e}");
    }
    let e = sqlx::query(sqlx::AssertSqlSafe(format!(
        "insert into waits(id, issuer, session_id, n, kind, text, hand, changed_at, sent_at, received_at, clock_skew, body_hash)
         values('w-x', 'tpm', '{se}', 9, 'sleep', null, 0, '2026-11-24T10:40:00.000Z', '2026-11-24T10:40:00Z', '2026-11-24T10:40:01.000Z', 0, 'h-x')"
    )))
    .execute(db.write())
    .await
    .expect_err("断る");
    assert!(e.to_string().contains("CHECK"), "{e}");
    db.close().await;
    common::remove_db(&path);
}

/// 0013（t-pdu8）: 0012 までの DB で、待ちの autoincrement の続き（sqlite_sequence）が max(seq) より先に進んでいても、
/// 0013 は続きを前の表の値のまま引き継ぐ（行を写すと SQLite は新しい表の続きを写した行の max(seq) にするので、0013 の
/// update が無いと続きが下がる。前の試験は続きと max(seq) が同じなので、update の有る無しを見分けない。castlist の review-6 の
/// 提案 1）。
#[tokio::test]
async fn migration_0013_keeps_a_waits_sequence_ahead_of_the_rows() {
    use axum::http::StatusCode;
    let (path, pool) = waits_db_at_0012("waits-ceo-sequence").await;
    sqlx::query("update sqlite_sequence set seq = 10 where name = 'waits'")
        .execute(&pool)
        .await
        .unwrap();
    let max_before: i64 = sqlx::query_scalar("select max(seq) from waits")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(max_before, 4);
    assert_eq!(waits_sequence(&pool).await, Some(10));
    pool.close().await;

    let db = std::sync::Arc::new(Db::open(&path).await.expect("0013 を当てて開く"));
    assert_eq!(
        waits_sequence(db.read()).await,
        Some(10),
        "続きは下がらない"
    );
    let app = castlist::app(db.clone());
    let body = serde_json::json!({
        "issuer": "tpm",
        "by": "claude.session:s-1",
        "n": 3,
        "kind": "ceo",
        "hand": false,
        "changedAt": "2026-11-24T10:30:00Z",
        "sentAt": "2026-11-24T10:30:00Z",
    });
    let (status, answer) = call(&app, common::put("/api/waits/w-5", &body)).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    let new_seq: i64 = sqlx::query_scalar("select seq from waits where id = 'w-5'")
        .fetch_one(db.read())
        .await
        .unwrap();
    assert_eq!(new_seq, 11);
    db.close().await;
    common::remove_db(&path);
}

/// 0014（t-ga44）: 0013 までの DB に、セッションの外へ書く課題の名（sessions.external_key）の列を足すだけ。前の行は替わらず
/// （足した列は NULL）、GetSession・ListSessions の前のセッションの行に欄が無い（鍵などから引かない）。前のセッションの鍵の
/// 登録は 200 で、名を付けても書かない（新しく作った時だけ書く）。新しいセッションには名を付けられる。DB の CHECK は、
/// 長さと字の種類の外れた値を断る（形は API が見る）。
#[tokio::test]
async fn migration_0014_adds_the_external_key_column_and_old_sessions_read_as_before() {
    use axum::http::StatusCode;
    let path = temp_db("external-key");
    let old = path.with_file_name("migrations");
    tokio::fs::create_dir_all(&old).await.unwrap();
    for (file, _) in &RELEASED[..13] {
        tokio::fs::copy(migrations_dir().join(file), old.join(file))
            .await
            .unwrap();
    }
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .expect("DB を作る");
    sqlx::migrate::Migrator::new(old.as_path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .expect("0013 まで当てる");
    // 7.2.x の server が書いた形の行（名簿の Key はラベル tpm.key）。
    let se = "0193a000-0000-7000-8000-000000000001";
    let setup = [
        format!(
            "insert into sessions(id, issuer, kind, prefix, n, name, sent_at, received_at, clock_skew, cli)
             values('{se}', 'tpm', 'ai', 'se', 1, 'se.1', '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z', 0, 'claude')"
        ),
        format!(
            "insert into labels(session_id, key, value, received_at)
             values('{se}', 'project', 'castlist', '2026-11-24T10:00:00.000Z'),
                   ('{se}', 'tpm.key', 'local-12', '2026-11-24T10:00:00.000Z')"
        ),
        format!(
            "insert into bindings(session_id, issuer, type, value, is_key, sent_at, received_at)
             values('{se}', 'tpm', 'claude.session', 's-1', 1, '2026-11-24T10:00:00Z', '2026-11-24T10:00:00.000Z')"
        ),
    ];
    for sql in setup {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap();
    }
    pool.close().await;

    let db = std::sync::Arc::new(Db::open(&path).await.expect("0014 を当てて開く"));
    let versions: Vec<i64> =
        sqlx::query_scalar("select version from _sqlx_migrations order by version")
            .fetch_all(db.read())
            .await
            .unwrap();
    assert_eq!(
        versions,
        vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]
    );
    let stored = async || -> Vec<Option<String>> {
        sqlx::query_scalar("select external_key from sessions order by seq")
            .fetch_all(db.read())
            .await
            .unwrap()
    };
    assert_eq!(stored().await, [None]);
    let app = castlist::app(db.clone());
    let (status, answer) = call(&app, common::get(&format!("/api/sessions/{se}"))).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert!(answer.get("externalKey").is_none(), "{answer}");
    assert_eq!(answer["cli"], "claude", "{answer}");
    // 前のセッションの鍵で名を付けて登録しても、200 で、書かない。
    let register = |session: &str| {
        serde_json::json!({
            "issuer": "tpm",
            "kind": "ai",
            "namePrefix": "se",
            "labels": { "project": "castlist", "tpm.key": "local-12" },
            "bindings": [{ "type": "claude.session", "value": session }],
            "sentAt": "2026-11-24T11:00:00Z",
            "externalKey": "EXAMPLE-12",
        })
    };
    let (status, answer) = call(&app, common::post("/api/sessions", &register("s-1"))).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(stored().await, [None], "前の行は替わらない");
    let (status, answer) = call(&app, common::post("/api/sessions", &register("s-2"))).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    assert_eq!(stored().await, [None, Some("EXAMPLE-12".to_owned())]);
    let (status, answer) = call(&app, common::get("/api/sessions?label=tpm.key:local-12")).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let keys: Vec<Option<&str>> = answer["sessions"]
        .as_array()
        .unwrap_or_else(|| panic!("sessions が配列でない: {answer}"))
        .iter()
        .map(|row| row.get("externalKey").and_then(serde_json::Value::as_str))
        .collect();
    assert_eq!(keys, [None, Some("EXAMPLE-12")], "{answer}");
    // DB の CHECK: 長さと字の種類（API を通らない書き込みも断る）。
    let long = format!("EXAMPLE-{}", "1".repeat(93));
    for bad in ["", "EXAMPLE 12", long.as_str()] {
        let e = sqlx::query(
            "insert into sessions(id, issuer, kind, prefix, n, name, sent_at, received_at, clock_skew, external_key)
             values('0193a000-0000-7000-8000-000000000009', 'tpm', 'ai', 'se', 9, 'se.9',
                    '2026-11-24T12:00:00Z', '2026-11-24T12:00:00.000Z', 0, ?1)",
        )
        .bind(bad)
        .execute(db.write())
        .await
        .expect_err(bad);
        assert!(
            e.to_string().contains("CHECK constraint failed"),
            "{bad:?}: {e}"
        );
    }
    db.close().await;
    common::remove_db(&path);
}
