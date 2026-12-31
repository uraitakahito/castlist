//! ページに分ける frame（request-intervals・tool-use。7.4.0 から）の試験の足場: `next` を辿って全ページを読む・列を継ぐ・印を作り替える。
use axum::http::StatusCode;
use serde_json::Value;

use super::{App, error_type};

/// 窓の全ページ（`next` を辿る）と、ページごとの本文の byte。
pub struct Pages {
    pub frames: Vec<Value>,
    pub sizes: Vec<usize>,
}

/// `path`（`/api/frames/…`）の窓 `window` を、`next` が無くなるまで読む。
pub async fn follow(app: &App, path: &str, window: &str) -> Pages {
    let mut pages = Pages {
        frames: Vec::new(),
        sizes: Vec::new(),
    };
    let mut next: Option<String> = None;
    loop {
        let uri = match &next {
            Some(n) => format!("{path}?{window}&next={n}"),
            None => format!("{path}?{window}"),
        };
        let (status, _, bytes) = app.send_bytes(super::get(&uri)).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{uri}: {}",
            String::from_utf8_lossy(&bytes)
        );
        let frame: Value = serde_json::from_slice(&bytes).expect("JSON");
        pages.sizes.push(bytes.len());
        next = frame["next"].as_str().map(str::to_owned);
        pages.frames.push(frame);
        assert!(pages.frames.len() <= 32, "{path}: ページが終わらない");
        if next.is_none() {
            return pages;
        }
    }
}

/// 列の名ごとに、全ページの値を継いだ並び（列の順）。
pub fn joined(frames: &[Value]) -> Vec<(String, Vec<Value>)> {
    let names: Vec<String> = frames[0]["fields"]
        .as_array()
        .expect("fields")
        .iter()
        .map(|f| f["name"].as_str().expect("name").to_owned())
        .collect();
    names
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            let values = frames
                .iter()
                .flat_map(|f| f["values"][i].as_array().expect("列").iter().cloned())
                .collect();
            (name, values)
        })
        .collect()
}

/// どこかのページの境で、前のページの終わりの行と次のページの初めの行の時刻が同じか（同じ時刻の行が境をまたいだか）。
pub fn crosses_a_shared_time(frames: &[Value]) -> bool {
    frames.windows(2).any(|w| {
        let last = w[0]["values"][0].as_array().and_then(|c| c.last());
        let first = w[1]["values"][0].as_array().and_then(|c| c.first());
        last.is_some() && last == first
    })
}

/// 印の中身（16 進を戻し、改行で分けた字）。
pub fn parts(token: &str) -> Vec<String> {
    let bytes: Vec<u8> = (0..token.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&token[i..i + 2], 16).expect("16 進"))
        .collect();
    String::from_utf8(bytes)
        .expect("字")
        .split('\n')
        .map(str::to_owned)
        .collect()
}

/// 中身から印を作る（[`parts`] の逆）。
pub fn token(parts: &[String]) -> String {
    parts
        .join("\n")
        .bytes()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// 400 の `ValidationException` で断ることを見て、文を返す。
pub async fn refused(app: &App, uri: &str) -> String {
    let (status, headers, body) = app.get(uri).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {body}");
    assert_eq!(error_type(&headers), "ValidationException", "{uri}");
    body["message"].as_str().expect("message").to_owned()
}
