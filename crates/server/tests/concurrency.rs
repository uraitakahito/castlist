//! 並べて来る書き込みの試験: 同じ鍵は 1 つのセッションにまとめ、名の番号に穴も重なりも無い。
//! 同じ id・同じ model と effort・同じ知らない名は、並べて来ても 1 行にまとめる。
//! 書く鍵を握られている間も、読む操作は待たずに答える。
//! 重い読み（図の点と線・タイムライン）は重い読みの接続だけを使い、引き当てを待たせない。
mod common;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::sample::{self, KEY, SONNET, sample};
use common::{App, PM, SE1, ai, at, event, get, human, link, post, put, setting};
use serde_json::{Value, json};
use tower::ServiceExt;

/// 要求を別の task で送り、状態と JSON を返す。
fn spawn(app: &App, request: Request<Body>) -> tokio::task::JoinHandle<(StatusCode, Value)> {
    let router = app.app.clone();
    tokio::spawn(async move {
        let response = router.oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = http_body_util::BodyExt::collect(response.into_body())
            .await
            .unwrap()
            .to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    })
}

/// 外のキーの崩れが無いこと。
async fn assert_foreign_keys(app: &App) {
    let broken: Vec<String> = app
        .column("select \"table\" from pragma_foreign_key_check")
        .await;
    assert!(broken.is_empty(), "{broken:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fifty_registrations_with_the_same_key_make_one_session() {
    let app = App::start().await;
    let tasks: Vec<_> = (0..50)
        .map(|_| spawn(&app, post("/api/sessions", &ai("se", "same"))))
        .collect();
    let mut created = 0;
    let mut seen = BTreeSet::new();
    for task in tasks {
        let (status, answer) = task.await.unwrap();
        assert!(
            status == StatusCode::CREATED || status == StatusCode::OK,
            "{status} {answer}"
        );
        if status == StatusCode::CREATED {
            created += 1;
        }
        seen.insert(answer["session"].to_string());
    }
    assert_eq!(created, 1);
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(app.count("sessions").await, 1);
    assert_eq!(app.count("bindings").await, 1);
    assert_eq!(app.count("labels").await, 1);
    assert_foreign_keys(&app).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fifty_registrations_with_different_keys_are_named_1_to_50_without_gaps_or_duplicates() {
    let app = App::start().await;
    let tasks: Vec<_> = (0..50)
        .map(|i| spawn(&app, post("/api/sessions", &ai("se", &format!("s-{i}")))))
        .collect();
    let mut names = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for task in tasks {
        let (status, answer) = task.await.unwrap();
        assert_eq!(status, StatusCode::CREATED, "{answer}");
        names.insert(answer["session"]["name"].as_str().unwrap().to_owned());
        ids.insert(answer["session"]["id"].as_str().unwrap().to_owned());
    }
    let want: BTreeSet<String> = (1..=50).map(|n| format!("se.{n}")).collect();
    assert_eq!(names, want);
    assert_eq!(ids.len(), 50);
    assert_eq!(app.count("sessions").await, 50);
    assert_foreign_keys(&app).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn twenty_settings_with_the_same_model_and_effort_for_one_session_make_one_row() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let body = setting(SE1, "claude-opus-5-5", "high");
    let tasks: Vec<_> = (0..20)
        .map(|i| spawn(&app, put(&format!("/api/settings/same-{i}"), &body)))
        .collect();
    let mut created = 0;
    let mut rows = BTreeSet::new();
    for task in tasks {
        let (status, answer) = task.await.unwrap();
        assert!(
            status == StatusCode::CREATED || status == StatusCode::OK,
            "{status} {answer}"
        );
        if status == StatusCode::CREATED {
            created += 1;
        }
        // 足さなかった物も、足した 1 行を返す。
        rows.insert(answer.to_string());
    }
    assert_eq!(created, 1);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(app.count("settings").await, 1);
    assert_foreign_keys(&app).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_same_unknown_model_from_fifty_sessions_at_once_is_one_row_in_the_list() {
    let app = App::start().await;
    for i in 0..50 {
        app.register(&ai("se", &format!("s-{i}"))).await;
    }
    let tasks: Vec<_> = (0..50)
        .map(|i| {
            let body = setting(&format!("claude.session:s-{i}"), "claude-brand-new", "high");
            spawn(&app, put(&format!("/api/settings/new-{i}"), &body))
        })
        .collect();
    for task in tasks {
        let (status, answer) = task.await.unwrap();
        assert_eq!(status, StatusCode::CREATED, "{answer}");
    }
    let rows: Vec<i64> = app
        .column("select count(*) from models where name = 'claude-brand-new'")
        .await;
    assert_eq!(rows, vec![1]);
    assert_eq!(app.count("settings").await, 50);
    assert_foreign_keys(&app).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn twenty_puts_of_the_same_event_at_once_add_one_row_and_answer_the_same() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let body = event(SE1, "entered");
    let tasks: Vec<_> = (0..20)
        .map(|_| spawn(&app, put("/api/events/e-1", &body)))
        .collect();
    let mut created = 0;
    let mut answers = BTreeSet::new();
    for task in tasks {
        let (status, answer) = task.await.unwrap();
        assert!(
            status == StatusCode::CREATED || status == StatusCode::OK,
            "{status} {answer}"
        );
        if status == StatusCode::CREATED {
            created += 1;
        }
        answers.insert(answer.to_string());
    }
    assert_eq!(created, 1);
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert_eq!(app.count("events").await, 1);
    assert_foreign_keys(&app).await;
}

/// 書く鍵を握ったまま、読む操作を 10 回ずつ並べて送り、どれも 200 で答える（WAL なので、読む接続は書く鍵を待たない）。
/// 鍵は、読みがみな答えるまで放さない。だから鍵を待つ読みは 200 を返せず、接続の待ち（書く接続 2 秒・読む接続 3 秒）か問い合わせの時間切れ（5 秒）で
/// 503 になって落ちる。答えの速さは見ない: 実時間の短い上限（100 ms）は、鍵と関わりのない CI の runner の遅れで落ちた（AI-94）。
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reads_answer_while_the_write_lock_is_held() {
    let s = sample().await;
    let app = &s.app;
    let se2 = s.id("se.2").to_owned();
    let tpm = s.id("tpm.1").to_owned();
    let reads = |round: usize| -> Vec<(String, Request<Body>)> {
        let resolve = json!({ "issuer": "tpm", "refs": [sample::SE2, sample::TPM] });
        vec![
            (
                "ListSessions".to_owned(),
                get(&format!("/api/sessions?label=tpm.key:{KEY}")),
            ),
            (
                "GetSessionLineage".to_owned(),
                get(&format!("/api/sessions/{se2}/lineage")),
            ),
            (
                "GetSessionSettingAt".to_owned(),
                get(&format!(
                    "/api/sessions/{se2}/settings/at?time={}",
                    s.model_changed
                )),
            ),
            (
                "ListSettings mismatch".to_owned(),
                get("/api/settings?mismatch=true"),
            ),
            (
                "ListSettings model".to_owned(),
                get(&format!("/api/settings?model={SONNET}")),
            ),
            (
                "ListEvents type".to_owned(),
                get("/api/events?type=model_unreadable"),
            ),
            (
                "ListEvents session".to_owned(),
                get(&format!("/api/events?session={tpm}")),
            ),
            (
                "GetSession".to_owned(),
                get(&format!("/api/sessions/{tpm}")),
            ),
            (
                "ResolveSessions".to_owned(),
                post("/api/sessions/resolve", &resolve),
            ),
        ]
        .into_iter()
        .map(|(name, request)| (format!("{name}（{round} 回目）"), request))
        .collect()
    };
    // exclusive で握る: WAL なら読みは待たない。WAL でなくなれば、読みも待たされて落ちる。
    let mut tx = app.db.write().begin_with("begin exclusive").await.unwrap();
    sqlx::query("insert into models(name, first_seen_at) values('lock-holder', ?1)")
        .bind(at(0))
        .execute(&mut *tx)
        .await
        .unwrap();
    for round in 1..=10 {
        let tasks: Vec<_> = reads(round)
            .into_iter()
            .map(|(name, request)| (name, spawn(app, request)))
            .collect();
        for (name, task) in tasks {
            let (status, answer) = task.await.unwrap();
            assert_eq!(status, StatusCode::OK, "{name}: {answer}");
        }
    }
    // ここまで鍵を握っていた（読みより先に放すと、鍵を待つ読みも 200 を返せてしまう）。
    tx.rollback().await.unwrap();
}

/// 重い読みの接続をみな握っている間、タイムラインは接続を待ちきれずに 503 になり、引き当て（ResolveSessions）は 200 で答える。
/// 引き当てが重い読みの接続を待てば 503 に、タイムラインが軽い読みの接続を使えば 200 になって落ちる（図の同じ試験は tests/graph.rs）。
/// 500 セッションのタイムラインを引かせながら引き当ての速さ（100 ms）を見ていた試験を、時間に依らない形に替えた物（AI-94）。
#[tokio::test]
async fn resolving_does_not_wait_for_the_heavy_read_connections_but_the_timeline_does() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let mut heavy = Vec::new();
    for _ in 0..castlist::db::HEAVY_READS {
        heavy.push(app.db.heavy().acquire().await.expect("重い読みの接続"));
    }
    let timeline = spawn(&app, get("/api/timeline"));
    let resolve = json!({ "issuer": "tpm", "refs": [SE1] });
    let (status, _, answer) = app.post("/api/sessions/resolve", &resolve).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let (status, answer) = timeline.await.unwrap();
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{answer}");
    drop(heavy);
}

/// 重い読み（図の点と線・タイムライン）は、重い読みの接続（HEAVY_READS 本）だけを使い、軽い読みの接続（READS 本）には触れない。
/// 軽い読みの接続は、いつも引き当てなどに空いている（0.4.x の server で、重い読みが読む接続を占めて引き当てが 100 ms を超えた。2026-11-23 の CI）。
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn heavy_reads_use_only_the_heavy_read_connections() {
    let app = App::start().await;
    app.register(&human("pm")).await;
    for i in 0..300 {
        app.register(&ai("se", &format!("s-{i}"))).await;
        let me = format!("claude.session:s-{i}");
        for (uri, body) in [
            (format!("/api/links/l-{i}"), link("launched", PM, &me)),
            (format!("/api/events/e-{i}"), event(&me, "entered")),
        ] {
            let (status, _, answer) = app.put(&uri, &body).await;
            assert_eq!(status, StatusCode::CREATED, "{uri}: {answer}");
        }
    }
    let stop = Arc::new(AtomicBool::new(false));
    let renders: Vec<_> = (0..8)
        .map(|i| {
            let router = app.app.clone();
            let stop = stop.clone();
            let path = if i % 2 == 0 {
                "/api/timeline"
            } else {
                "/api/graph"
            };
            tokio::spawn(async move {
                let mut done = 0;
                while !stop.load(Ordering::Relaxed) {
                    let response = router.clone().oneshot(get(path)).await.unwrap();
                    assert_eq!(response.status(), StatusCode::OK, "{path}");
                    let _ = http_body_util::BodyExt::collect(response.into_body())
                        .await
                        .unwrap();
                    done += 1;
                }
                done
            })
        })
        .collect();
    let (mut light, mut heavy) = (0, 0);
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(2) {
        let in_use = |pool: &sqlx::SqlitePool| pool.size() as usize - pool.num_idle();
        light = light.max(in_use(app.db.read()));
        heavy = heavy.max(in_use(app.db.heavy()));
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    stop.store(true, Ordering::Relaxed);
    let mut rendered = 0;
    for task in renders {
        rendered += task.await.unwrap();
    }
    assert!(rendered > 0, "重い読みが 1 度も答えていない");
    assert_eq!(light, 0, "重い読みが軽い読みの接続を使った");
    assert!(
        (1..=castlist::db::HEAVY_READS as usize).contains(&heavy),
        "重い読みが同時に使った重い読みの接続: {heavy} 本"
    );
}
