//! 手の道 `GET /api/backup`（DB の揃ったバックアップ）と `GET /api/logs`（残した記録）。 0.4.x の server の `GET /v1/backup`・`GET /v1/logs` と同じ。
mod common;

use std::path::Path;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use castlist::runlog::RunLog;
use common::{App, ai, error_type, get, human, temp_db};
use serde_json::Value;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

/// DB の folder の中の、バックアップの一時の file の名（`castlist.db.backup-…`）。
fn leftovers(db: &Path) -> Vec<String> {
    let dir = db.parent().unwrap();
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".backup-"))
        .collect()
}

#[tokio::test]
async fn backup_is_a_whole_sqlite_file_with_the_registered_sessions() {
    let app = App::start().await;
    let a = app.register(&ai("se", "s-1")).await;
    let b = app.register(&human("pm")).await;
    let (status, headers, bytes) = app.send_bytes(get("/api/backup")).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    assert_eq!(
        headers.get(header::CONTENT_TYPE).unwrap(),
        "application/vnd.sqlite3"
    );
    assert_eq!(
        headers.get(header::CONTENT_DISPOSITION).unwrap(),
        "attachment; filename=\"castlist.db\""
    );
    assert!(bytes.starts_with(b"SQLite format 3\0"));
    // 送り始めたら、一時の file は消す。
    assert_eq!(leftovers(&app.path), Vec::<String>::new());

    // 受けた file を別の所に置いて開く: 壊れておらず、外のキーの崩れも無く、登録したセッションが入っている。
    let copy = temp_db("backup-copy");
    tokio::fs::write(&copy, &bytes).await.unwrap();
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&copy).read_only(true))
        .await
        .unwrap();
    let integrity: String = sqlx::query_scalar("pragma integrity_check")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(integrity, "ok");
    let broken: Vec<(String,)> = sqlx::query_as("select \"table\" from pragma_foreign_key_check")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(broken.is_empty(), "{broken:?}");
    let ids: Vec<String> = sqlx::query_scalar("select id from sessions order by seq")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(
        ids,
        [
            a["session"]["id"].as_str().unwrap(),
            b["session"]["id"].as_str().unwrap()
        ]
    );
    pool.close().await;
    common::remove_db(&copy);
}

#[tokio::test]
async fn backup_of_an_empty_ledger_is_a_sqlite_file_too() {
    let app = App::start().await;
    let (status, _, bytes) = app.send_bytes(get("/api/backup")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"SQLite format 3\0"));
}

/// 重い読みの接続をみな握っておく（バックアップは重い読みの接続で作るので、作ろうとすれば待って 503 になる）。
async fn hold_heavy_reads(app: &App) -> Vec<sqlx::pool::PoolConnection<sqlx::Sqlite>> {
    let mut held = Vec::new();
    for _ in 0..castlist::db::HEAVY_READS {
        held.push(app.db.heavy().acquire().await.unwrap());
    }
    held
}

fn backup_with(method: Method, name: &str, value: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri("/api/backup")
        .header(header::HOST, "127.0.0.1:8802")
        .header(name, value)
        .body(Body::empty())
        .unwrap()
}

/// 時間切れを短くした App（作ろうとする要求が、握った接続を待って早く 503 になる）。
async fn short_timeout_app() -> App {
    App::start_with(castlist::Config {
        timeout: Duration::from_millis(500),
        ..castlist::Config::default()
    })
    .await
}

/// browser の中のページからの要求（`<img src=…/api/backup>` など）は、バックアップを作る前に 403 で断る（t-99v5。同じ site・
/// 同じ口のページと、知らない値・`none` と並んだ値も t-w33t から）。
/// 重い読みの接続をみな握っておき、断る答えが待たずに返ることで、作ろうとしていないことを見る（作ろうとする要求は 503 になる。対照）。
#[tokio::test]
async fn backup_for_a_page_in_the_browser_is_refused_before_it_is_made() {
    let app = short_timeout_app().await;
    let held = hold_heavy_reads(&app).await;
    for (name, value) in [
        ("origin", "http://evil.example"),
        ("origin", "http://127.0.0.1:8802"),
        ("origin", "null"),
        ("sec-fetch-site", "cross-site"),
        ("sec-fetch-site", "Cross-Site"),
        ("sec-fetch-site", "same-site"),
        ("sec-fetch-site", "same-origin"),
        ("sec-fetch-site", "Same-Origin"),
        ("sec-fetch-site", "something-new"),
        ("sec-fetch-site", ""),
        ("sec-fetch-site", "none, same-site"),
    ] {
        for method in [Method::GET, Method::HEAD] {
            let (status, headers, body) = app.send(backup_with(method.clone(), name, value)).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{method} {name}: {value}");
            assert_eq!(
                error_type(&headers),
                "Forbidden",
                "{method} {name}: {value}"
            );
            if method == Method::GET {
                let json: Value =
                    serde_json::from_str(&body).unwrap_or_else(|e| panic!("{e}: {body}"));
                assert_eq!(
                    json["message"],
                    "browser の中のページからのバックアップの頼みは受けない"
                );
            } else {
                assert!(body.is_empty(), "{body}");
            }
        }
    }
    // `none` と `same-site` の 2 つの行で来ても断る。
    for method in [Method::GET, Method::HEAD] {
        let request = Request::builder()
            .method(method.clone())
            .uri("/api/backup")
            .header(header::HOST, "127.0.0.1:8802")
            .header("sec-fetch-site", "none")
            .header("sec-fetch-site", "same-site")
            .body(Body::empty())
            .unwrap();
        let (status, _, _) = app.send(request).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} none と same-site");
    }
    assert_eq!(leftovers(&app.path), Vec::<String>::new());
    // 対照: 同じ握り方で、作ろうとする要求は待って 503 になる。
    let (status, _, _) = app.send(get("/api/backup")).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    drop(held);
}

/// `HEAD` は、バックアップを作らずに GET と同じ header を返す（本文は空）。
#[tokio::test]
async fn backup_head_answers_the_headers_without_making_one() {
    let app = short_timeout_app().await;
    let held = hold_heavy_reads(&app).await;
    let request = Request::head("/api/backup")
        .header(header::HOST, "127.0.0.1:8802")
        .body(Body::empty())
        .unwrap();
    let (status, headers, body) = app.send(request).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        headers.get(header::CONTENT_TYPE).unwrap(),
        "application/vnd.sqlite3"
    );
    assert_eq!(
        headers.get(header::CONTENT_DISPOSITION).unwrap(),
        "attachment; filename=\"castlist.db\""
    );
    assert!(body.is_empty());
    assert_eq!(leftovers(&app.path), Vec::<String>::new());
    drop(held);
}

/// 人が打った URL（`Sec-Fetch-Site: none`。大文字も）は、今どおりバックアップを返す（t-w33t の前は `same-origin`・`same-site`
/// も返していた）。`curl`・roster は `Origin` も `Sec-Fetch-Site` も付けない（上の試験の素の要求）。
#[tokio::test]
async fn backup_from_a_typed_url_is_served() {
    let app = App::start().await;
    for value in ["none", "None"] {
        let (status, _, bytes) = app
            .send_bytes(backup_with(Method::GET, "sec-fetch-site", value))
            .await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert!(bytes.starts_with(b"SQLite format 3\0"), "{value}");
    }
}

#[tokio::test]
async fn logs_are_the_marks_and_the_lines_as_text() {
    let dir = temp_db("logs").with_file_name("logs");
    let log = RunLog::at(dir.clone());
    log.start("9.9.9");
    let app = App::start_with(castlist::Config {
        runlog: Some(log),
        ..castlist::Config::default()
    })
    .await;
    let (status, headers, body) = app.send(get("/api/logs")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        headers.get(header::CONTENT_TYPE).unwrap(),
        "text/plain; charset=utf-8"
    );
    assert!(body.starts_with("== runs.log\n"), "{body}");
    assert!(body.contains(" start version=9.9.9\n"), "{body}");
    assert!(body.contains("== server.log (oldest first)\n"), "{body}");
    common::remove_db(&dir.with_file_name("castlist.db"));
}
