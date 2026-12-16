//! frame の設定（起こす時の環境変数 3 つ）: 用語集の URL（`CASTLIST_FRAME_GLOSSARY_URL`）は列の `term`、値からの link
//! （`CASTLIST_FRAME_LINKS`）は列の `links`、解説の JSON の URL（`CASTLIST_FRAME_AGENT_DOCS_URL`）は使用量の表の
//! `hints.explain` になる（その file を読んで添える解説は tests/value_notes.rs）。URL は設定の値のまま書く。形の違う設定では起きない。

mod common;

use castlist::Config;
use castlist::frame_settings::FrameSettings;
use common::App;
use serde_json::{Value, json};

const GLOSSARY: &str = "CASTLIST_FRAME_GLOSSARY_URL";
const LINKS: &str = "CASTLIST_FRAME_LINKS";
const DOCS: &str = "CASTLIST_FRAME_AGENT_DOCS_URL";

/// ラベルの無い値の字（frame の値と同じ）。
const NO_NAME: &str = "（無し）";
const TABLES: [&str; 3] = ["usage", "events", "work"];

/// 列の id と、用語集の項（hexascope の組み込みの翻訳が持っていた表と同じ）。
const TERMS: [(&str, &str); 10] = [
    ("peakTotalInputTokens", "castlist.total-input-tokens"),
    ("totalInputTokens", "castlist.total-input-tokens"),
    ("totalInputTokensPerRequest", "castlist.total-input-tokens"),
    ("apiRequestCount", "castlist.api-request"),
    ("inputTokens", "castlist.input-tokens"),
    ("cacheReadTokens", "castlist.cache-read"),
    ("cacheWriteTokens", "castlist.cache-write"),
    ("outputTokens", "castlist.output-tokens"),
    ("agent", "castlist.agent-type"),
    ("session", "castlist.session"),
];

fn read(pairs: &[(&str, &str)]) -> Result<FrameSettings, String> {
    FrameSettings::read(|name| {
        pairs
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, value)| (*value).to_owned())
    })
}

async fn start(pairs: &[(&str, &str)]) -> App {
    App::start_with(Config {
        frame: read(pairs).expect("設定"),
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

fn fields(frame: &Value) -> &Vec<Value> {
    frame["fields"].as_array().expect("fields")
}

fn field<'a>(frame: &'a Value, name: &str) -> &'a Value {
    fields(frame)
        .iter()
        .find(|f| f["name"] == name)
        .unwrap_or_else(|| panic!("列 {name} が無い"))
}

/// hexascope の JSON Schema（`tests/hexascope-1.schema.json`）に合うこと。
fn conforms(frame: &Value) {
    let schema: Value =
        serde_json::from_str(include_str!("hexascope-1.schema.json")).expect("Schema");
    let validator = jsonschema::options()
        .should_validate_formats(true)
        .build(&schema)
        .expect("Schema を読む");
    let errors: Vec<String> = validator
        .iter_errors(frame)
        .map(|e| format!("{} at {}", e, e.instance_path()))
        .collect();
    assert!(errors.is_empty(), "Schema に合わない: {errors:#?}");
}

#[tokio::test]
async fn without_the_settings_no_column_has_a_term_or_links_and_no_table_has_explain() {
    let app = start(&[]).await;
    for table in TABLES {
        let frame = frame(&app, table).await;
        for f in fields(&frame) {
            assert!(f.get("term").is_none(), "{table} {f}");
            assert!(f.get("links").is_none(), "{table} {f}");
        }
        assert!(frame["hints"].get("explain").is_none(), "{table}");
    }
}

#[tokio::test]
async fn empty_values_are_the_same_as_unset() {
    let unset = read(&[]).expect("設定");
    let empty = read(&[(GLOSSARY, ""), (LINKS, "  "), (DOCS, "")]).expect("設定");
    assert_eq!(unset, empty);
    assert_eq!(unset, FrameSettings::default());
}

#[tokio::test]
async fn the_glossary_url_puts_a_term_on_the_columns_that_have_an_entry() {
    let app = start(&[(GLOSSARY, "http://glossary.example:8585")]).await;
    let mut seen = 0;
    for table in TABLES {
        let frame = frame(&app, table).await;
        conforms(&frame);
        for f in fields(&frame) {
            let name = f["name"].as_str().expect("name");
            let want = TERMS
                .iter()
                .find(|(column, _)| *column == name)
                .map(|(_, item)| format!("http://glossary.example:8585/glossary/{item}"));
            assert_eq!(
                f.get("term").and_then(Value::as_str).map(str::to_owned),
                want,
                "{table} {name}"
            );
            seen += usize::from(want.is_some());
        }
    }
    // 使用量の表の 10 列と、出来事・仕事の表のセッションの列。
    assert_eq!(seen, 12);
}

#[tokio::test]
async fn the_links_setting_puts_links_on_the_column_and_adds_the_no_name_mark() {
    let links = json!({
        "key": [
            { "url": "https://tracker.example/browse/{key}", "label": { "ja": "課題を開く", "en": "Open the issue" } },
            { "url": "https://board.example/?q={key}#top", "except": ["t-none", NO_NAME] }
        ],
        "session": [{ "url": "http://sessions.example:8802/?session={sessionId}" }]
    })
    .to_string();
    let app = start(&[(LINKS, &links)]).await;

    let usage = frame(&app, "usage").await;
    conforms(&usage);
    assert_eq!(
        field(&usage, "key")["links"],
        json!([
            {
                "url": "https://tracker.example/browse/{key}",
                "label": { "ja": "課題を開く", "en": "Open the issue" },
                "except": [NO_NAME]
            },
            // 書いてあれば、もう 1 度は足さない。
            { "url": "https://board.example/?q={key}#top", "except": ["t-none", NO_NAME] }
        ])
    );
    let session = json!([
        { "url": "http://sessions.example:8802/?session={sessionId}", "except": [NO_NAME] }
    ]);
    // 列の id で引くので、その列を持つどの表にも付く。
    for table in TABLES {
        let frame = frame(&app, table).await;
        conforms(&frame);
        assert_eq!(field(&frame, "session")["links"], session, "{table}");
    }
    // ほかの列には付かない。
    assert!(field(&usage, "model").get("links").is_none());
}

#[tokio::test]
async fn the_agent_docs_url_puts_explain_on_the_usage_table_only() {
    let docs = "https://docs.example/roster/agents.json";
    let app = start(&[(DOCS, docs)]).await;
    let usage = frame(&app, "usage").await;
    conforms(&usage);
    assert_eq!(
        usage["hints"]["explain"],
        json!({ "field": "agent", "docs": docs })
    );
    for table in ["events", "work"] {
        let frame = frame(&app, table).await;
        assert!(frame["hints"].get("explain").is_none(), "{table}");
    }
}

/// 起きない設定と、訳に入る字。
fn refused(name: &str, value: &str, part: &str) {
    let e = read(&[(name, value)]).expect_err(value);
    assert!(e.contains(name), "{value}: {e}");
    assert!(e.contains(part), "{value}: {e}");
}

#[test]
fn a_malformed_glossary_url_is_refused() {
    for url in [
        "glossary.example",
        "ftp://glossary.example",
        "http://glossary.example/",
        "http://glossary.example/path",
        "http://Glossary.example",
        "http://user@glossary.example",
        "http://glossary.example:0",
        "http://glossary.example:99999",
        "http://",
    ] {
        refused(GLOSSARY, url, "http(s)://<host>[:<port>]");
    }
    for url in [
        "http://glossary.example",
        "https://glossary.example:8585",
        "http://127.0.0.1:8585",
    ] {
        assert_eq!(
            read(&[(GLOSSARY, url)]).expect(url).glossary.as_deref(),
            Some(url)
        );
    }
}

#[test]
fn a_malformed_agent_docs_url_is_refused() {
    for url in [
        "docs.example/agents.json",
        "http://docs.example/agents.json",
        "https://docs.example",
        "https://docs.example/",
        "https://Docs.example/agents.json",
        "https://docs.example/a/../agents.json",
        "https://docs.example/a//agents.json",
        "https://docs.example/agents.json?x=1",
        "https://docs.example/agents.json/",
    ] {
        refused(DOCS, url, "https://<host>/<path>");
    }
    for url in [
        "https://docs.example/roster/agents.json",
        // 手元の試しだけ、loopback の http を受ける。
        "http://127.0.0.1:8000/agents.json",
        "http://localhost:8000/agents.json",
    ] {
        assert_eq!(
            read(&[(DOCS, url)]).expect(url).agent_docs.as_deref(),
            Some(url)
        );
    }
}

#[test]
fn malformed_links_are_refused() {
    let item = |item: Value| json!({ "key": [item] }).to_string();
    let many = |n: usize| {
        let items: Vec<Value> = (0..n)
            .map(|i| json!({ "url": format!("https://tracker.example/{i}/{{key}}") }))
            .collect();
        json!({ "key": items }).to_string()
    };
    let except = |n: usize| {
        let list: Vec<String> = (0..n).map(|i| format!("x{i}")).collect();
        item(json!({ "url": "https://tracker.example/{key}", "except": list }))
    };
    let cases: Vec<(String, &str)> = vec![
        // 頭が object でない・JSON でない。
        ("[]".to_owned(), "object"),
        ("{".to_owned(), "JSON"),
        // 同じ列を 2 度。
        (
            r#"{"key": [{"url": "https://a.example/{key}"}], "key": [{"url": "https://b.example/{key}"}]}"#
                .to_owned(),
            "key",
        ),
        // 表に無い列。
        (
            json!({ "nothing": [{ "url": "https://a.example/" }] }).to_string(),
            "nothing",
        ),
        // 値が配列でない・空・5 つ。
        (json!({ "key": { "url": "https://a.example/" } }).to_string(), "key"),
        (many(0), "4"),
        (many(5), "4"),
        // 知らない鍵（項・label）。
        (item(json!({ "url": "https://a.example/", "lable": {} })), "lable"),
        (
            item(json!({ "url": "https://a.example/", "label": { "fr": "x" } })),
            "label.fr",
        ),
        // url の形: 絶対でない・大文字の scheme・host の中の置き字・閉じない置き字・空白。
        (item(json!({ "url": "/browse/{key}" })), "url"),
        (item(json!({ "url": "HTTPS://tracker.example/{key}" })), "url"),
        (item(json!({ "url": "https://{key}.example/" })), "url"),
        (item(json!({ "url": "https://a.example/{key" })), "url"),
        (item(json!({ "url": "https://a.example/a b" })), "url"),
        (item(json!({ "url": 1 })), "url"),
        // label・except の型。
        (item(json!({ "url": "https://a.example/", "label": "x" })), "url"),
        (item(json!({ "url": "https://a.example/", "except": [1] })), "url"),
        // except は 15 まで（castlist が「（無し）」を足して 16）。
        (except(16), "15"),
        // 置き字の列: 表に無い・量の列・その列を持つ表のどれかに無い。
        (item(json!({ "url": "https://a.example/{nothing}" })), "nothing"),
        (item(json!({ "url": "https://a.example/{cost}" })), "cost"),
        (
            json!({ "session": [{ "url": "https://a.example/{model}" }] }).to_string(),
            "model",
        ),
    ];
    for (value, part) in cases {
        refused(LINKS, &value, part);
    }
    // 受ける形: except 15 つ、「（無し）」を含む 16 つ、link 4 つ。
    assert!(read(&[(LINKS, &except(15))]).is_ok());
    let mut list: Vec<String> = (0..15).map(|i| format!("x{i}")).collect();
    list.push(NO_NAME.to_owned());
    let with_mark = item(json!({ "url": "https://tracker.example/{key}", "except": list }));
    assert!(read(&[(LINKS, &with_mark)]).is_ok());
    assert!(read(&[(LINKS, &many(4))]).is_ok());
}
