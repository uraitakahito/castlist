//! 値の解説（使用量の表の列 `agent` の `valueNotes`）を、設定 `CASTLIST_FRAME_AGENT_DOCS_URL` の file から読む。
//!
//! 読むのは裏の task（[`keep_read`]）だけ。起きてすぐ 1 度、その後は [`EVERY`] ごと、読めなければ [`RETRY`] の後。frame の問いは、
//! 読み終えた物（[`ValueNotes`]）を写すだけで、外を待たない。読めない間は前に読めた物を使い続け、1 度も読めていなければ
//! 解説を付けない。memory にだけ持つ（DB に書かない）。
//!
//! file の形: `{"version": 1, "page": "<ページ>", "items": {"<値>": {"text": {"ja": "…", "en": "…"}, "url": "<ページの節>"}}}`
//! （`page`・`url` と、`text` のどちらか一方は無くてよい。知らない欄は読み飛ばす）。
//!
//! file を丸ごと使わない（読めないのと同じに扱う）のは、`version` が 1 でない・`items` が無い・[`BODY_MAX`] か [`ITEMS_MAX`] か
//! [`NOTES_MAX`] を超えた時と、項が在るのに 1 件も使えない時（file の形が変わったと見る）。形の合わない 1 件は、それだけを捨てる。file と違う origin の URL は、link だけを捨てる。
use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use bytes::Bytes;
use castlist_sdk::model::{FrameValueNote, FrameValueNoteText, FrameValueNotes};
use http_body_util::{BodyExt, Empty, Limited};
use hyper::header::{ACCEPT, ETAG, HOST, HeaderValue, IF_NONE_MATCH, USER_AGENT};
use hyper::{Request, StatusCode, Uri};
use hyper_util::rt::TokioIo;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::rustls::{ClientConfig, RootCertStore, crypto};

use crate::frame_settings::absolute;
use crate::request_interval_frame::{json_len, notes_json};

/// 読めた後、次に読むまでの間。
pub const EVERY: Duration = Duration::from_secs(10 * 60);

/// 読めなかった後、次に読むまでの間。
pub const RETRY: Duration = Duration::from_secs(60);

/// 1 度の読みにかけてよい長さ（つなぐ所から本文の終わりまで）。
const READ_TIMEOUT: Duration = Duration::from_secs(10);

/// file の大きさの上限（byte）。
const BODY_MAX: usize = 256 * 1024;

/// 解説の数の上限。
const ITEMS_MAX: usize = 200;

/// frame に添える形（JSON）の大きさの上限（byte）。
const NOTES_MAX: usize = 64 * 1024;

/// 解説 1 つの字の数の上限。
const TEXT_MAX: usize = 200;

/// 今の解説（裏の task が書き、frame の問いが読む。写しは同じ物を指す）。
#[derive(Clone, Debug, Default)]
pub struct ValueNotes(Arc<RwLock<Option<FrameValueNotes>>>);

impl ValueNotes {
    /// 今の解説の写し（まだ読めていないか、解説が 1 件も無ければ無い）。
    pub(crate) fn get(&self) -> Option<FrameValueNotes> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn set(&self, notes: FrameValueNotes) {
        let notes = Some(notes).filter(|n| !n.items.is_empty());
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = notes;
    }
}

/// `url`（[`crate::frame_settings`] が確かめた設定の値）の解説を読み続ける（server が起きている間）。
/// 記録に書くのは、読めなくなった時と、また読めた時だけ。
pub async fn keep_read(url: String, notes: ValueNotes) {
    let mut reader = Reader::new(url, notes);
    let mut failing = false;
    loop {
        let read = reader.read().await;
        match &read {
            Ok(()) if failing => tracing::info!("value notes: read again ({})", reader.url),
            Err(e) if !failing => tracing::warn!("value notes: cannot read {} ({e})", reader.url),
            _ => {}
        }
        failing = read.is_err();
        tokio::time::sleep(if failing { RETRY } else { EVERY }).await;
    }
}

/// 1 つの file を読み直す手（前に使った file の印（ETag）を覚える）。
pub struct Reader {
    url: String,
    notes: ValueNotes,
    /// 前に使った file の ETag。使わなかった file の物は覚えない（次も丸ごと読んで確かめる）。
    etag: Option<HeaderValue>,
}

impl Reader {
    pub fn new(url: String, notes: ValueNotes) -> Self {
        Self {
            url,
            notes,
            etag: None,
        }
    }

    /// 1 度読み、使える file なら解説を差し替える。替わっていない（304）なら、そのまま。誤りなら訳を返し、解説は替えない。
    pub async fn read(&mut self) -> Result<(), String> {
        let answer = tokio::time::timeout(READ_TIMEOUT, fetch(&self.url, self.etag.as_ref()))
            .await
            .map_err(|_| format!("no answer in {} s", READ_TIMEOUT.as_secs()))??;
        if let Some((body, etag)) = answer {
            self.notes.set(parse(&self.url, &body)?);
            self.etag = etag;
        }
        Ok(())
    }
}

/// file の本文と ETag を取る。`etag` の物から替わっていなければ（304）無い。転送（3xx）には従わない。
async fn fetch(
    url: &str,
    etag: Option<&HeaderValue>,
) -> Result<Option<(Bytes, Option<HeaderValue>)>, String> {
    let uri: Uri = url.parse().map_err(|e| format!("{e}"))?;
    let (Some(host), Some(authority)) = (uri.host(), uri.authority()) else {
        return Err("no host in the URL".to_owned());
    };
    let tls = uri.scheme_str() == Some("https");
    let port = uri.port_u16().unwrap_or(if tls { 443 } else { 80 });
    let mut request = Request::get(uri.path())
        .header(HOST, authority.as_str())
        .header(USER_AGENT, "castlist")
        .header(ACCEPT, "application/json");
    if let Some(etag) = etag {
        request = request.header(IF_NONE_MATCH, etag);
    }
    let request = request.body(Empty::new()).map_err(|e| e.to_string())?;

    let stream = TcpStream::connect((host, port))
        .await
        .map_err(|e| format!("connect: {e}"))?;
    if tls {
        let name = ServerName::try_from(host.to_owned()).map_err(|e| e.to_string())?;
        let stream = connector()?
            .connect(name, stream)
            .await
            .map_err(|e| format!("TLS: {e}"))?;
        exchange(stream, request, etag.is_some()).await
    } else {
        exchange(stream, request, etag.is_some()).await
    }
}

/// つないだ先に 1 度だけ聞く。`known` は、ETag を添えて聞いたか。
async fn exchange(
    stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static,
    request: Request<Empty<Bytes>>,
    known: bool,
) -> Result<Option<(Bytes, Option<HeaderValue>)>, String> {
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|e| e.to_string())?;
    let ask = async {
        let answer = sender
            .send_request(request)
            .await
            .map_err(|e| e.to_string())?;
        let status = answer.status();
        if known && status == StatusCode::NOT_MODIFIED {
            return Ok(None);
        }
        if status != StatusCode::OK {
            return Err(format!("status {}", status.as_u16()));
        }
        let etag = answer.headers().get(ETAG).cloned();
        let body = Limited::new(answer.into_body(), BODY_MAX)
            .collect()
            .await
            .map_err(|e| format!("body (up to {BODY_MAX} bytes): {e}"))?;
        Ok(Some((body.to_bytes(), etag)))
    };
    // つなぎを進める手は、答えを読み終えるまでだけ動かす（別の task に放さないので、時間切れでも残らない）。
    tokio::pin!(ask);
    tokio::select! {
        answer = &mut ask => answer,
        // 相手が先に閉じても、届いた分の答えは読み切れる。
        _ = connection => ask.await,
    }
}

/// TLS のつなぎ手。信じる根証明書は、binary に入れた Mozilla の一覧（image に証明書の file は無い）。
#[expect(
    deprecated,
    reason = "ring は耐量子の鍵交換を持たないので非推奨。読むのは公開の file だけで、代わりの aws-lc-rs は build の道具と license が増える"
)]
fn connector() -> Result<TlsConnector, String> {
    let roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let config = ClientConfig::builder_with_provider(Arc::new(crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(TlsConnector::from(Arc::new(config)))
}

/// 読んだ本文を確かめ、frame に添える形にする。`source` は file の URL。
fn parse(source: &str, body: &[u8]) -> Result<FrameValueNotes, String> {
    let file: Value = serde_json::from_slice(body).map_err(|e| format!("not JSON: {e}"))?;
    if file.get("version").and_then(Value::as_u64) != Some(1) {
        return Err("version is not 1".to_owned());
    }
    let items = file
        .get("items")
        .and_then(Value::as_object)
        .ok_or("no items")?;
    if items.len() > ITEMS_MAX {
        return Err(format!("more than {ITEMS_MAX} items"));
    }
    let link = |url: &str| same_origin(source, url).then(|| url.to_owned());
    let usable: HashMap<String, FrameValueNote> = items
        .iter()
        .filter(|(value, _)| !value.is_empty())
        .filter_map(|(value, item)| Some((value.clone(), note(item, link)?)))
        .collect();
    // 項が在るのに 1 件も使えないなら、file の形が変わったと見て、前に読めた物を残す（初めから空の items は、そのまま使う）。
    if usable.is_empty() && !items.is_empty() {
        return Err("no usable item".to_owned());
    }
    let notes = FrameValueNotes {
        page: file.get("page").and_then(Value::as_str).and_then(link),
        items: usable,
    };
    if json_len(&notes_json(&notes)) > NOTES_MAX {
        return Err(format!("notes over {NOTES_MAX} bytes"));
    }
    Ok(notes)
}

/// 解説 1 件。形が合わないか、字が 1 つも無ければ無い。
fn note(item: &Value, link: impl Fn(&str) -> Option<String>) -> Option<FrameValueNote> {
    let text = item.get("text")?.as_object()?;
    // 無い欄は無いまま、字でない値は 1 件ごと捨てる。空白だけの字は無いのと同じ。
    let part = |lang: &str| match text.get(lang) {
        None => Some(None),
        Some(Value::String(s)) => Some(Some(one_line(s)).filter(|s| !s.is_empty())),
        Some(_) => None,
    };
    let text = FrameValueNoteText {
        ja: part("ja")?,
        en: part("en")?,
    };
    if text.ja.is_none() && text.en.is_none() {
        return None;
    }
    let url = match item.get("url") {
        None => None,
        Some(Value::String(url)) => link(url),
        Some(_) => return None,
    };
    Some(FrameValueNote { text, url })
}

/// `url` が、`source`（確かめた設定の値。host は小文字で、既定の port を書かない）と同じ origin の絶対 URL か。
fn same_origin(source: &str, url: &str) -> bool {
    // origin と、その後ろの `/` まで（`https://docs.example.evil/` や `https://docs.example@evil/` を通さない）。
    let after_scheme = source.find("://").map_or(0, |i| i + 3);
    let Some(slash) = source[after_scheme..].find('/') else {
        return false;
    };
    url.starts_with(&source[..=after_scheme + slash]) && absolute(url)
}

/// 制御の字と続く空白を空白 1 つにして 1 行にし、[`TEXT_MAX`] 字で切る（切った時は `…` を足す）。
fn one_line(text: &str) -> String {
    let flat = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    match flat.char_indices().nth(TEXT_MAX) {
        Some((end, _)) => format!("{}…", &flat[..end]),
        None => flat,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SOURCE: &str = "https://docs.example/site/notes.json";

    fn read(file: &Value) -> Result<FrameValueNotes, String> {
        parse(SOURCE, file.to_string().as_bytes())
    }

    fn items(items: Value) -> FrameValueNotes {
        read(&json!({ "version": 1, "items": items })).expect("使える file")
    }

    #[test]
    fn a_file_becomes_notes_by_value() {
        let notes = read(&json!({
            "version": 1,
            "page": "https://docs.example/site/kinds/",
            "items": {
                "a": { "text": { "ja": "甲", "en": "A" }, "url": "https://docs.example/site/kinds/#a" },
                "b": { "text": { "en": "B" } },
            },
            "agents": "前の形の欄は読まない",
        }))
        .expect("使える file");
        assert_eq!(
            notes_json(&notes),
            json!({
                "page": "https://docs.example/site/kinds/",
                "items": {
                    "a": { "text": { "ja": "甲", "en": "A" }, "url": "https://docs.example/site/kinds/#a" },
                    "b": { "text": { "ja": null, "en": "B" }, "url": null },
                },
            })
        );
    }

    #[test]
    fn a_file_of_another_version_or_without_items_is_not_used() {
        for file in [
            json!({ "version": 2, "items": {} }),
            json!({ "version": "1", "items": {} }),
            json!({ "items": {} }),
            json!({ "version": 1 }),
            json!({ "version": 1, "agents": [] }),
            json!({ "version": 1, "items": [] }),
            json!([]),
        ] {
            assert!(read(&file).is_err(), "{file}");
        }
        assert!(parse(SOURCE, b"<html>").is_err());
    }

    #[test]
    fn an_ill_formed_item_is_dropped_alone() {
        let notes = items(json!({
            "ok": { "text": { "ja": "よい" } },
            "": { "text": { "ja": "値が空" } },
            "no-text": { "url": "https://docs.example/a" },
            "text-string": { "text": "字" },
            "text-number": { "text": { "ja": "よい", "en": 1 } },
            "blank": { "text": { "ja": " \n ", "en": "" } },
            "url-number": { "text": { "ja": "よい" }, "url": 1 },
            "not-object": 3,
        }));
        assert_eq!(notes.items.keys().collect::<Vec<_>>(), ["ok"]);
    }

    #[test]
    fn a_file_whose_items_are_all_ill_formed_is_not_used() {
        let file = json!({ "version": 1, "items": { "a": { "summary": "別の形" }, "b": 3 } });
        assert_eq!(read(&file), Err("no usable item".to_owned()));
        // 初めから空の items は、解説が無いという答えとして使う。
        assert!(items(json!({})).items.is_empty());
    }

    #[test]
    fn a_link_to_another_origin_is_dropped_and_the_text_stays() {
        for url in [
            "javascript:alert(1)",
            "http://docs.example/site/",
            "https://docs.example",
            "https://docs.example.evil.example/",
            "https://docs.example@evil.example/",
            "https://docs.example:8443/",
            "https://evil.example/https://docs.example/",
            "https://docs.example/a b",
            "https://docs.example/\u{202e}a",
            "/site/kinds/",
        ] {
            let notes = read(&json!({
                "version": 1,
                "page": url,
                "items": { "a": { "text": { "ja": "甲" }, "url": url } },
            }))
            .expect("使える file");
            assert_eq!(notes.page, None, "{url}");
            assert_eq!(notes.items["a"].url, None, "{url}");
            assert_eq!(notes.items["a"].text.ja.as_deref(), Some("甲"));
        }
    }

    #[test]
    fn a_text_is_one_line_and_cut() {
        let full = "あ".repeat(TEXT_MAX);
        let notes = items(json!({
            "a": { "text": { "ja": " 1 行目\n2 行目\t\u{7}ここ ", "en": format!("{full}い") } },
            "b": { "text": { "ja": full } },
        }));
        assert_eq!(
            notes.items["a"].text.ja.as_deref(),
            Some("1 行目 2 行目 ここ")
        );
        assert_eq!(notes.items["a"].text.en, Some(format!("{full}…")));
        assert_eq!(notes.items["b"].text.ja, Some(full));
    }

    #[test]
    fn a_file_over_a_limit_is_not_used() {
        let many = |n: usize, text: &str| {
            let items: serde_json::Map<String, Value> = (0..n)
                .map(|i| (format!("v{i}"), json!({ "text": { "ja": text } })))
                .collect();
            read(&json!({ "version": 1, "items": items }))
        };
        assert_eq!(
            many(ITEMS_MAX, "短い").map(|n| n.items.len()),
            Ok(ITEMS_MAX)
        );
        assert!(many(ITEMS_MAX + 1, "短い").is_err());
        // 200 字の日本語（600 byte）が 200 件で、64 KiB を超える。
        assert!(many(ITEMS_MAX, &"あ".repeat(TEXT_MAX)).is_err());
    }
}
