//! 使用量・出来事・仕事の frame（`GET /api/frames/usage`）に、起こす時の設定から足す物。
//!
//! | 環境変数 | frame のどこ |
//! |---|---|
//! | `CASTLIST_FRAME_GLOSSARY_URL` | 用語集に項の在る列（[`TERMS`]）の `term`（`<URL>/glossary/<項>`） |
//! | `CASTLIST_FRAME_LINKS` | 書いた列の `links`（値からの link） |
//! | `CASTLIST_FRAME_AGENT_DOCS_URL` | 使用量の表の `hints.explain`（解説の file の URL）と、列 `agent` の `valueNotes`（その file の中身。[`crate::value_notes`]） |
//!
//! 行き先の形はここでは決めない（URL も link の型も、設定の値のまま書く）。設定が無ければ、どれも書かない。
//! 設定は人が 1 か所で書く物なので、書き違いに起きる時に気づけるよう、形の違う値では起きない（[`FrameSettings::read`]）。

use std::collections::HashSet;

use castlist_sdk::model::{FrameField, FrameLink, FrameLinkLabel};
use serde_json::Value;

use crate::usage_frame::{NO_NAME, tables};

const GLOSSARY: &str = "CASTLIST_FRAME_GLOSSARY_URL";
const LINKS: &str = "CASTLIST_FRAME_LINKS";
const AGENT_DOCS: &str = "CASTLIST_FRAME_AGENT_DOCS_URL";

/// 列の id と、それを説明する用語集の項（`<用語集>.<項の name>`）。列の id で引くので、どの表の列にも当たる。
/// 1 リクエストあたりの total input tokens（比の列）も、指す量は同じなので同じ項に結ぶ。用語集に項の無い列（金額など）は載せない。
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

/// 1 つの列の link の数の上限（hexascope の受け渡しの上限と同じ）。
const MAX_LINKS: usize = 4;

/// 1 つの link の、出さない値の字の数の上限（hexascope の受け渡しの上限と同じ）。
const MAX_EXCEPT: usize = 16;

/// frame の設定（確かめた値）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameSettings {
    /// 用語集の道具の URL（`http(s)://<host>[:<port>]`）。
    pub glossary: Option<String>,
    /// 列の id ごとの、値からの link（書いた順。`except` には、名の無い印「（無し）」を足してある）。
    pub links: Vec<(String, Vec<FrameLink>)>,
    /// 解説の JSON の URL（`https://<host>/<path>`）。
    pub agent_docs: Option<String>,
}

impl FrameSettings {
    /// 設定を読む（`get` は、環境変数の名から値を返す）。空の値（空白だけも）は、無いのと同じ。
    /// 形が違えば、訳（`<設定の名> は <決まり>`）。
    pub fn read(get: impl Fn(&str) -> Option<String>) -> Result<FrameSettings, String> {
        let value = |name: &str| get(name).filter(|v| !v.trim().is_empty());
        let named = |name: &'static str| move |rule: String| format!("{name} は {rule}");
        Ok(FrameSettings {
            glossary: value(GLOSSARY)
                .map(|url| glossary_url(&url).map_err(named(GLOSSARY)))
                .transpose()?,
            links: value(LINKS)
                .map(|text| links(&text).map_err(named(LINKS)))
                .transpose()?
                .unwrap_or_default(),
            agent_docs: value(AGENT_DOCS)
                .map(|url| docs_url(&url).map_err(named(AGENT_DOCS)))
                .transpose()?,
        })
    }

    /// 列の記述に、設定の `term` と `links` を書く（列の id で引く）。
    pub(crate) fn mark(&self, fields: &mut [FrameField]) {
        for field in fields {
            if let Some(glossary) = &self.glossary {
                field.term = TERMS
                    .iter()
                    .find(|(column, _)| *column == field.name)
                    .map(|(_, item)| format!("{glossary}/glossary/{item}"));
            }
            field.links = self
                .links
                .iter()
                .find(|(column, _)| *column == field.name)
                .map(|(_, links)| links.clone());
        }
    }
}

/// 用語集の道具の URL を確かめる（path・`/` の終わり・利用者の名・大文字は受けない。後ろに `/glossary/<項>` を継ぐため）。
fn glossary_url(url: &str) -> Result<String, String> {
    let rule = || {
        format!(
            "http(s)://<host>[:<port>] の形で、host は小文字・path と / の終わりと利用者の名が無い（{url}）"
        )
    };
    let authority = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or_else(rule)?;
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if host_name(host) && port.is_none_or(port_number) {
        Ok(url.to_owned())
    } else {
        Err(rule())
    }
}

/// 解説の JSON の URL を確かめる。http は、手元の試しのための loopback（port を書いた時）だけ。
fn docs_url(url: &str) -> Result<String, String> {
    let rule = || {
        format!(
            "https://<host>/<path> の形で、host は小文字、path は英数字と / - _ . ~ だけ・/ で終わらない・. と .. と空の段が無い（{url}）"
        )
    };
    let (rest, loopback_only) = if let Some(rest) = url.strip_prefix("https://") {
        (rest, false)
    } else if let Some(rest) = url.strip_prefix("http://") {
        (rest, true)
    } else {
        return Err(rule());
    };
    let (authority, path) = rest.split_once('/').ok_or_else(rule)?;
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    // 既定と同じ port は書かない（同じ所を指す字を 1 つにする）。
    let default_port = if loopback_only { "80" } else { "443" };
    let port_ok = port.is_none_or(|p| p != default_port && port_number(p));
    let scheme_ok = !loopback_only || (matches!(host, "127.0.0.1" | "localhost") && port.is_some());
    let path_ok = !path.ends_with('/')
        && path.split('/').all(|seg| !matches!(seg, "" | "." | ".."))
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~'));
    if host_name(host) && port_ok && scheme_ok && path_ok {
        Ok(url.to_owned())
    } else {
        Err(rule())
    }
}

/// 小文字の host の名（英小文字・数字・`.`・`-`）。
fn host_name(host: &str) -> bool {
    !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
}

/// 1〜65535 の port（0 や範囲の外は、開けない URL になる）。
fn port_number(port: &str) -> bool {
    !port.is_empty()
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|n| n > 0)
}

/// 値からの link の設定（列の id → `links` の項の配列、の JSON の object）を読み、確かめる。
///
/// hexascope は、受ける形でない項を黙って捨てる。ここでは捨てずに誤りにする: 項の知らない鍵・同じ列の 2 度書き・空の並び・
/// 5 つ目からの項・表に無い列。置き字の列は、その列を持つどの表でも、名の項目（dimension）の字か整数の列だけ。
/// `except` は 15 まで（名の無い印 [`NO_NAME`] を足して、受け渡しの上限 16 に収める）。
fn links(text: &str) -> Result<Vec<(String, Vec<FrameLink>)>, String> {
    if !text.trim_start().starts_with('{') {
        return Err("列の id を鍵にした JSON の object で書く".to_owned());
    }
    let Entries(entries) =
        serde_json::from_str(text).map_err(|e| format!("JSON として読めない（{e}）"))?;
    let mut seen = HashSet::new();
    if let Some((column, _)) = entries.iter().find(|(column, _)| !seen.insert(column)) {
        return Err(format!("列 {column} を 2 度書いている（1 つにまとめる）"));
    }
    let tables = tables();
    let mut out = Vec::with_capacity(entries.len());
    for (column, items) in entries {
        let having: Vec<&Vec<FrameField>> = tables
            .iter()
            .filter(|fields| fields.iter().any(|f| f.name == column))
            .collect();
        if having.is_empty() {
            return Err(format!(
                "表に無い列 {column} を書いている（使用量・出来事・仕事の列の id で書く）"
            ));
        }
        let Value::Array(items) = items else {
            return Err(format!("{column} の値を links の項の配列で書く"));
        };
        if items.is_empty() || items.len() > MAX_LINKS {
            return Err(format!("{column} の link は 1 つから {MAX_LINKS} つまで"));
        }
        let mut links = Vec::with_capacity(items.len());
        for (i, item) in items.iter().enumerate() {
            let n = i + 1;
            if let Some(word) = unknown_key(item) {
                return Err(format!(
                    "{column} の {n} つ目の項に知らない鍵 {word} がある（項は url・label・except、label は ja・en）"
                ));
            }
            let (mut link, slots) = link(item).ok_or_else(|| {
                format!(
                    "{column} の {n} つ目の項が links の形でない（url は小文字の http(s):// で始まる絶対 URL で、置き字 {{列の id}} は path・query・fragment にだけ置く。label は ja・en の字、except は字の配列）"
                )
            })?;
            let except = link.except.get_or_insert_default();
            if !except.iter().any(|e| e == NO_NAME) {
                if except.len() >= MAX_EXCEPT {
                    return Err(format!(
                        "{column} の {n} つ目の項の except は {} まで（castlist が「{NO_NAME}」を足す）",
                        MAX_EXCEPT - 1
                    ));
                }
                // ラベルの無い行の値（「（無し）」）からは、link を出さない。
                except.push(NO_NAME.to_owned());
            }
            for name in slots {
                let fits = having.iter().all(|fields| {
                    fields.iter().any(|f| {
                        f.name == name
                            && f.role == "dimension"
                            && matches!(f.r#type.as_str(), "string" | "integer")
                    })
                });
                if !fits {
                    return Err(format!(
                        "{column} の {n} つ目の項の置き字 {name} が、{column} を持つ表の名の項目の字か整数の列でない"
                    ));
                }
            }
            links.push(link);
        }
        out.push((column, links));
    }
    Ok(out)
}

/// 設定の頭の object を、書いた順の (鍵, 値) の並びで読む（重なった鍵も見えるように。serde_json の object は後の方だけを残す）。
struct Entries(Vec<(String, Value)>);

impl<'de> serde::Deserialize<'de> for Entries {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visit;
        impl<'de> serde::de::Visitor<'de> for Visit {
            type Value = Entries;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("列の id を鍵にした object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Entries, A::Error> {
                let mut out = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    out.push(entry);
                }
                Ok(Entries(out))
            }
        }
        deserializer.deserialize_map(Visit)
    }
}

/// link の項の、知らない鍵（項は `url`・`label`・`except`、`label` は `ja`・`en`）。
fn unknown_key(item: &Value) -> Option<String> {
    let item = item.as_object()?;
    if let Some(word) = item
        .keys()
        .find(|k| !matches!(k.as_str(), "url" | "label" | "except"))
    {
        return Some(word.clone());
    }
    item.get("label")?
        .as_object()?
        .keys()
        .find(|k| !matches!(k.as_str(), "ja" | "en"))
        .map(|k| format!("label.{k}"))
}

/// link の項 1 つと、型の置き字の列の名。受ける形でなければ無い。
fn link(item: &Value) -> Option<(FrameLink, Vec<String>)> {
    let item = item.as_object()?;
    let url = item.get("url")?.as_str()?;
    let slots = slots(url)?;
    if !absolute(url) {
        return None;
    }
    let label = match item.get("label") {
        None => None,
        Some(Value::Object(text)) => {
            let part = |key: &str| match text.get(key) {
                None => Some(None),
                Some(Value::String(s)) => Some(Some(s.clone())),
                Some(_) => None,
            };
            Some(FrameLinkLabel {
                ja: part("ja")?,
                en: part("en")?,
            })
        }
        Some(_) => return None,
    };
    let except = match item.get("except") {
        None => None,
        Some(Value::Array(list)) if list.len() <= MAX_EXCEPT => Some(
            list.iter()
                .map(|v| v.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()?,
        ),
        Some(_) => return None,
    };
    let link = FrameLink {
        url: url.to_owned(),
        label,
        except,
    };
    Some((link, slots.into_iter().map(str::to_owned).collect()))
}

/// 型の置き字（`{列の名}`）の名を、並びの順に取り出す。`{`・`}` が置き字の形でなければ無い。
fn slots(url: &str) -> Option<Vec<&str>> {
    let mut names = Vec::new();
    let mut rest = url;
    while let Some(i) = rest.find(['{', '}']) {
        if rest[i..].starts_with('}') {
            return None;
        }
        let after = &rest[i + 1..];
        let close = after.find('}')?;
        let name = &after[..close];
        let named = name.starts_with(|c: char| c.is_ascii_alphabetic())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !named {
            return None;
        }
        names.push(name);
        rest = &after[close + 1..];
    }
    Some(names)
}

/// hexascope が link の型として受ける URL か（scheme が小文字の `http://`・`https://` で、host の在る絶対 URL）。
///
/// host（と port）は ASCII の字だけ（名は英数字・`.`・`-`、IPv6 は `[` `]` の内の 16 進の字・`:`・`.`、port は数字）。`{` を
/// 受けないので、置き字は host に置けない。URL のどこにも、空白・制御の字・見えない書式の字・`\` を含まない。
pub(crate) fn absolute(url: &str) -> bool {
    let invisible = |c: char| matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}');
    if url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '\\' || invisible(c))
    {
        return false;
    }
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let port = if let Some(inner) = authority.strip_prefix('[') {
        let Some((inner, port)) = inner.split_once(']') else {
            return false;
        };
        if inner.is_empty()
            || !inner
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.')
        {
            return false;
        }
        port
    } else {
        let (name, port) = authority.split_at(authority.find(':').unwrap_or(authority.len()));
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        {
            return false;
        }
        port
    };
    match port.strip_prefix(':') {
        None => port.is_empty(),
        Some(digits) => !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()),
    }
}
