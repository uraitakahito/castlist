//! 値の解説: 設定 `CASTLIST_FRAME_AGENT_DOCS_URL` の file を読み、使用量の表の列 `agent` に `valueNotes` として添える。
//! 読めない間は前の物を使い続け、起動も答えも止めない。相手は、試験の中で待ち受ける HTTP server（[`Site`]）。

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use castlist::Config;
use castlist::value_notes::{Reader, ValueNotes, keep_read};
use common::App;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// 決めた答えを返し、受けた要求を覚える HTTP server。
struct Site {
    origin: String,
    answer: Arc<Mutex<Vec<u8>>>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Site {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let origin = format!("http://{}", listener.local_addr().expect("addr"));
        let site = Self {
            origin,
            answer: Arc::default(),
            asked: Arc::default(),
        };
        let (answer, asked) = (site.answer.clone(), site.asked.clone());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    let Ok(byte) = stream.read_u8().await else {
                        break;
                    };
                    head.push(byte);
                }
                asked
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&head).to_ascii_lowercase());
                let bytes = answer.lock().unwrap().clone();
                // 相手が途中で読むのをやめることがある（大きすぎる本文）。
                let _ = stream.write_all(&bytes).await;
            }
        });
        site
    }

    fn url(&self) -> String {
        format!("{}/notes.json", self.origin)
    }

    /// 次からの答え（`head` は status の行の後ろに足す header。どれも `\r\n` で終える）。
    fn answers(&self, status: &str, head: &str, body: &str) {
        *self.answer.lock().unwrap() = format!(
            "HTTP/1.1 {status}\r\n{head}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_bytes();
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

fn file(text: &str) -> String {
    json!({ "version": 1, "items": { "coder": { "text": { "ja": text } } } }).to_string()
}

async fn start(notes: &ValueNotes) -> App {
    App::start_with(Config {
        notes: notes.clone(),
        ..Config::default()
    })
    .await
}

async fn frame(app: &App, table: &str) -> Value {
    let uri = format!(
        "/api/frames/usage?table={table}&from=2026-11-24T00:00:00Z&to=2026-11-25T00:00:00Z"
    );
    let (status, _, body) = app.get(&uri).await;
    assert_eq!(status, 200, "{uri}: {body}");
    body
}

/// 列 `agent` の `valueNotes`（無ければ Null）。
async fn notes_of(app: &App) -> Value {
    let frame = frame(app, "usage").await;
    let fields = frame["fields"].as_array().expect("fields");
    let agent = fields.iter().find(|f| f["name"] == "agent").expect("agent");
    agent["valueNotes"].clone()
}

#[tokio::test]
async fn the_notes_are_on_the_agent_column_of_the_usage_table_only() {
    let site = Site::start().await;
    let page = format!("{}/kinds/", site.origin);
    let link = format!("{page}#coder");
    let body = json!({
        "version": 1,
        "page": page,
        "items": { "coder": { "text": { "ja": "書く", "en": "Writes" }, "url": link } },
    });
    site.answers("200 OK", "", &body.to_string());
    let notes = ValueNotes::default();
    let app = start(&notes).await;
    assert_eq!(notes_of(&app).await, Value::Null);

    Reader::new(site.url(), notes).read().await.expect("読める");
    assert_eq!(
        notes_of(&app).await,
        json!({ "page": page, "items": body["items"] })
    );
    for table in ["usage", "events", "work"] {
        let frame = frame(&app, table).await;
        let noted: Vec<&Value> = frame["fields"]
            .as_array()
            .expect("fields")
            .iter()
            .filter(|f| f.get("valueNotes").is_some())
            .map(|f| &f["name"])
            .collect();
        let want: &[&str] = if table == "usage" { &["agent"] } else { &[] };
        assert_eq!(noted, want, "{table}");
    }
}

/// 額の内訳のある使用量の行を、agent type `agent` で 1 つ足す（数は決め打ち）。
async fn usage_of(app: &App, id: &str, session: &str, to_at: &str, agent: &str) {
    app.execute(&format!(
        "insert into models(name, first_seen_at) values('claude-opus-5-5', '{to_at}') on conflict(name) do nothing"
    ))
    .await;
    app.execute(&format!(
        "insert into usage(id, session_id, model_id, speed, service_tier, from_at, to_at, api_request_count,
           input_tokens, output_tokens, cache_read_tokens, cache_write_5m_tokens, cache_write_1h_tokens,
           web_search_requests, web_fetch_requests, cost_micro_usd, peak_total_input_tokens, buckets,
           sent_at, received_at, clock_skew, body_hash, agent, input_cost_micro_usd, output_cost_micro_usd,
           cache_read_cost_micro_usd, cache_write_5m_cost_micro_usd, cache_write_1h_cost_micro_usd)
         values('{id}', '{session}', (select id from models where name = 'claude-opus-5-5'), 'standard', 'standard',
           '{to_at}', '{to_at}', 1, 1, 1, 0, 0, 0, 0, 0, 5, 1,
           '[{{\"apiRequestCount\":1,\"bucket\":0,\"costMicroUsd\":5}}]',
           '{to_at}', '{to_at}', 0, 'x', '{agent}', 1, 4, 0, 0, 0)"
    ))
    .await;
}

/// roster が助手の名を添えた agent type（`<種類>:<名>`）にも、`:` の前の種類の解説が付く（t-c45t）。
/// file に値そのものの解説があればそれを使い、種類の解説が無い値には足さない。窓の外の値にも足す（列の記述を窓で替えない。
/// 手がかり appendOnly の決まり。t-yuxs）。
#[tokio::test]
async fn a_named_agent_type_gets_the_note_of_its_kind() {
    let site = Site::start().await;
    let coder = json!({ "text": { "ja": "書く" } });
    let own = json!({ "text": { "ja": "自分の解説" } });
    let body = json!({ "version": 1, "items": { "coder": coder, "coder:own": own } });
    site.answers("200 OK", "", &body.to_string());
    let notes = ValueNotes::default();
    let app = start(&notes).await;
    Reader::new(site.url(), notes).read().await.expect("読める");
    let session = app.register(&common::ai("se", "s-1")).await["session"]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    for (id, at, agent) in [
        ("u-1", "2026-11-24T01:00:00.000Z", "coder:review"),
        ("u-2", "2026-11-24T02:00:00.000Z", "coder:own"),
        ("u-3", "2026-11-24T03:00:00.000Z", "other:x"),
        ("u-4", "2026-11-25T01:00:00.000Z", "coder:later"),
    ] {
        usage_of(&app, id, &session, at, agent).await;
    }
    assert_eq!(
        notes_of(&app).await,
        json!({ "items": { "coder": coder, "coder:later": coder, "coder:own": own, "coder:review": coder } })
    );
    // 行の無い窓でも、列の記述は同じ（読む側が窓を継ぎ足す時に、列の記述を比べるため）。
    let uri = "/api/frames/usage?table=usage&from=2026-12-01T00:00:00Z&to=2026-12-01T03:00:00Z";
    let (status, _, body) = app.get(uri).await;
    assert_eq!(status, 200, "{uri}: {body}");
    let (_, _, whole) = app
        .get("/api/frames/usage?table=usage&from=2026-11-24T00:00:00Z&to=2026-11-25T00:00:00Z")
        .await;
    assert_eq!(body["fields"], whole["fields"]);
}

/// 名の agent の集まりは、初めに表を読んだ後も、PutUsage で足した行の名を足す（頼みのたびに表を読み直さない。t-yuxs）。
/// 額の内訳の無い行の名は足さない（表を読む時と同じ）。
#[tokio::test]
async fn a_named_agent_put_after_the_first_read_gets_its_note() {
    let site = Site::start().await;
    let coder = json!({ "text": { "ja": "書く" } });
    let body = json!({ "version": 1, "items": { "coder": coder } });
    site.answers("200 OK", "", &body.to_string());
    let notes = ValueNotes::default();
    let app = start(&notes).await;
    Reader::new(site.url(), notes).read().await.expect("読める");
    app.register(&common::ai("se", "s-1")).await;
    // 初めの読み（表に名の agent はまだ無い）。
    assert_eq!(notes_of(&app).await, json!({ "items": { "coder": coder } }));
    let put = |id: &str, agent: &str, parts: bool| {
        let mut body = json!({
            "issuer": "tpm", "by": "claude.session:s-1", "model": "claude-opus-5-5", "agent": agent,
            "speed": "standard", "serviceTier": "standard",
            "fromAt": "2026-12-01T10:05:00Z", "toAt": "2026-12-01T10:55:00Z",
            "apiRequestCount": 1, "inputTokens": 1, "outputTokens": 1, "cacheReadTokens": 0,
            "cacheWrite5mTokens": 0, "cacheWrite1hTokens": 0, "webSearchRequests": 0, "webFetchRequests": 0,
            "costMicroUsd": 5, "peakTotalInputTokens": 1,
            "buckets": [{ "bucket": 0, "apiRequestCount": 1, "costMicroUsd": 5 }],
            "sentAt": common::at(0),
        });
        if parts {
            for (field, value) in [
                ("inputCostMicroUsd", 1),
                ("outputCostMicroUsd", 4),
                ("cacheReadCostMicroUsd", 0),
                ("cacheWrite5mCostMicroUsd", 0),
                ("cacheWrite1hCostMicroUsd", 0),
            ] {
                body[field] = json!(value);
            }
        }
        (format!("/api/usage/{id}"), body)
    };
    for (id, agent, parts) in [("u-1", "coder:new", true), ("u-2", "coder:bare", false)] {
        let (uri, body) = put(id, agent, parts);
        let (status, _, answer) = app.put(&uri, &body).await;
        assert_eq!(status, 201, "{uri}: {answer}");
    }
    // 足した行は窓（2026-11-24）の外でも、解説に載る。額の内訳の無い行の名は載らない。
    assert_eq!(
        notes_of(&app).await,
        json!({ "items": { "coder": coder, "coder:new": coder } })
    );
}

#[tokio::test]
async fn the_request_carries_no_more_than_it_needs() {
    let site = Site::start().await;
    site.answers("200 OK", "", &file("甲"));
    Reader::new(site.url(), ValueNotes::default())
        .read()
        .await
        .expect("読める");
    let host = site.origin.trim_start_matches("http://");
    let asked = site.asked();
    let mut lines: Vec<&str> = asked[0].trim_end().lines().collect();
    lines[1..].sort_unstable();
    assert_eq!(
        lines,
        [
            "get /notes.json http/1.1",
            "accept: application/json",
            &format!("host: {host}"),
            "user-agent: castlist",
        ]
    );
}

#[tokio::test]
async fn an_unchanged_file_is_not_sent_again() {
    let site = Site::start().await;
    let notes = ValueNotes::default();
    let app = start(&notes).await;
    let mut reader = Reader::new(site.url(), notes);

    // ETag を送っていないのに 304 が来たら、読めたことにしない。
    site.answers("304 Not Modified", "", "");
    assert!(reader.read().await.is_err());

    site.answers("200 OK", "ETag: \"a1\"\r\n", &file("甲"));
    reader.read().await.expect("読める");
    site.answers("304 Not Modified", "", "");
    reader.read().await.expect("替わっていない");
    assert_eq!(notes_of(&app).await["items"]["coder"]["text"]["ja"], "甲");

    site.answers("200 OK", "ETag: \"a2\"\r\n", &file("乙"));
    reader.read().await.expect("読める");
    assert_eq!(notes_of(&app).await["items"]["coder"]["text"]["ja"], "乙");
    let sent: Vec<bool> = site
        .asked()
        .iter()
        .map(|head| head.contains("\r\nif-none-match: \"a1\"\r\n"))
        .collect();
    assert_eq!(sent, [false, false, true, true]);
}

#[tokio::test]
async fn the_last_good_notes_stay_while_the_file_cannot_be_used() {
    let site = Site::start().await;
    let notes = ValueNotes::default();
    let app = start(&notes).await;
    let mut reader = Reader::new(site.url(), notes);
    site.answers("200 OK", "ETag: \"a1\"\r\n", &file("甲"));
    reader.read().await.expect("読める");

    let big = format!("{}{}", file("乙"), " ".repeat(256 * 1024));
    let moved = format!("Location: {}/other.json\r\n", site.origin);
    for (status, head, body, why) in [
        ("500 Internal Server Error", "", file("乙"), "status 500"),
        ("404 Not Found", "", file("乙"), "status 404"),
        ("302 Found", moved.as_str(), file("乙"), "status 302"),
        ("200 OK", "ETag: \"a2\"\r\n", "{".to_owned(), "not JSON"),
        (
            "200 OK",
            "",
            json!({ "version": 2, "items": {} }).to_string(),
            "version",
        ),
        ("200 OK", "", big, "body"),
    ] {
        site.answers(status, head, &body);
        let e = reader.read().await.expect_err(why);
        assert!(e.contains(why), "{why}: {e}");
        assert_eq!(notes_of(&app).await["items"]["coder"]["text"]["ja"], "甲");
    }
    let asked = site.asked();
    // 転送の先は読まない。使わなかった file の ETag（a2）は、次に送らない。
    assert!(asked.iter().all(|h| h.starts_with("get /notes.json ")));
    assert!(asked[1..].iter().all(|h| h.contains("\"a1\"")));

    // 使える file に戻れば、差し替わる。解説が 1 件も無い file なら、付けない。
    site.answers("200 OK", "", &file("丙"));
    reader.read().await.expect("読める");
    assert_eq!(notes_of(&app).await["items"]["coder"]["text"]["ja"], "丙");
    site.answers("200 OK", "", r#"{"version":1,"items":{}}"#);
    reader.read().await.expect("読める");
    assert_eq!(notes_of(&app).await, Value::Null);
}

#[tokio::test]
async fn a_site_that_is_down_is_an_error_not_a_stop() {
    // 取って放した口（待ち受ける者が居ない）。
    let origin = {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        listener.local_addr().expect("addr")
    };
    let url = format!("http://{origin}/notes.json");
    let e = Reader::new(url.clone(), ValueNotes::default())
        .read()
        .await
        .expect_err("居ない");
    assert!(e.starts_with("connect: "), "{e}");
    // 読み続ける task は、読めなくても終わらない。
    let task = tokio::spawn(keep_read(url, ValueNotes::default()));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!task.is_finished());
    task.abort();
}

/// ページの大きさの勘定（頭の byte）に、解説の分が入る: 上限に近い解説が付いても、どのページも 3.5 MiB に収まる。
#[tokio::test]
async fn a_page_with_notes_stays_under_the_limit() {
    let site = Site::start().await;
    let items: serde_json::Map<String, Value> = (0..100)
        .map(|i| {
            (
                format!("v{i}"),
                json!({ "text": { "ja": "あ".repeat(200) } }),
            )
        })
        .collect();
    let body = json!({ "version": 1, "items": items }).to_string();
    assert!(body.len() > 60_000);
    site.answers("200 OK", "", &body);
    let notes = ValueNotes::default();
    let app = start(&notes).await;
    Reader::new(site.url(), notes).read().await.expect("読める");

    let session = app.register(&common::ai("se", "s-1")).await;
    let session = session["session"]["id"].as_str().expect("id");
    app.execute(
        "insert into models(name, first_seen_at) values('m', '2026-11-24T00:00:00.000Z')
         on conflict(name) do nothing",
    )
    .await;
    app.execute(&format!(
        "with recursive n(i) as (select 0 union all select i + 1 from n where i < 49999)
         insert into usage(id, session_id, model_id, speed, service_tier, from_at, to_at, api_request_count,
           input_tokens, output_tokens, cache_read_tokens, cache_write_5m_tokens, cache_write_1h_tokens,
           web_search_requests, web_fetch_requests, cost_micro_usd, peak_total_input_tokens, buckets,
           sent_at, received_at, clock_skew, body_hash, input_cost_micro_usd, output_cost_micro_usd,
           cache_read_cost_micro_usd, cache_write_5m_cost_micro_usd, cache_write_1h_cost_micro_usd)
         select 'g-' || i, '{session}', (select id from models where name = 'm'), 'standard', 'standard',
           t, t, 1, i, 2, 3, 4, 5, 0, 0, 15, 12, '[{{\"apiRequestCount\":1,\"bucket\":0,\"costMicroUsd\":15}}]',
           t, t, 0, 'x', 1, 2, 3, 4, 5
         from (select i, strftime('%Y-%m-%dT%H:%M:%fZ', '2026-11-24T00:00:00Z', '+' || (i / 500) || ' seconds') t from n)"
    ))
    .await;
    let uri = "/api/frames/usage?from=2026-11-24T00:00:00Z&to=2026-11-25T00:00:00Z";
    let (status, _, bytes) = app.send_bytes(common::get(uri)).await;
    assert_eq!(status, 200);
    let first: Value = serde_json::from_slice(&bytes).expect("JSON");
    assert!(first["next"].is_string(), "1 ページに収まってしまった");
    assert!(bytes.len() <= 3_670_016, "{} bytes", bytes.len());
    assert!(bytes.len() > 3_670_016 * 9 / 10, "{} bytes", bytes.len());
}
