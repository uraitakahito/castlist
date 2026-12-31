//! リクエストの間隔と cache の frame（[`crate::request_interval_frame`]）と道具の呼びの frame（[`crate::tool_use_frame`]）の、
//! ページの続きの印 `next`（7.4.0 から。AI-132）。
//!
//! 中身は `[frame の種類, from, to, 列の指紋, 最後の行の時刻, 最後の行の結び]`（道具の呼びは、終わりに窓の `unboundRows` を足した 7 つ）を、
//! [`crate::token::encode`] にした物。続きの問いでは、種類・窓・形を確かめ、列の指紋（と `unboundRows`）を窓の全部から出し直した値と比べる。
//! 違えば、読む間に窓の中身が替わったので、続きを断って初めから読み直させる（ページごとに列が違うと、読み手は継げない）。
use sha2::{Digest, Sha256};

use crate::db;
use crate::i18n::text;
use crate::token;

/// 印を使う frame。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Frame {
    RequestIntervals,
    ToolUse,
}

impl Frame {
    /// 印の頭の字（ほかの frame・ほかの検索の印と分ける）。
    fn kind(self) -> &'static str {
        match self {
            Frame::RequestIntervals => "frame-request-intervals",
            Frame::ToolUse => "frame-tool-use",
        }
    }

    /// 印の中身の数。
    fn parts(self) -> usize {
        match self {
            Frame::RequestIntervals => 6,
            Frame::ToolUse => 7,
        }
    }

    /// 結びの字の形（request-intervals は正の通し番号、tool-use はセッションの id）。どちらも DB が持つ字と同じ書き方だけを受ける
    /// （`+1`・`01` や、大文字・ハイフンの無い uuid は、字で比べると DB の字と順が合わないので断る）。
    fn tie_is_valid(self, tie: &str) -> bool {
        match self {
            Frame::RequestIntervals => tie
                .parse::<i64>()
                .is_ok_and(|seq| seq > 0 && seq.to_string() == tie),
            Frame::ToolUse => {
                uuid::Uuid::parse_str(tie).is_ok_and(|id| id.hyphenated().to_string() == tie)
            }
        }
    }
}

/// DB の時刻の字の長さ（`2026-11-24T10:03:00.000Z`）。
const STAMP_LEN: usize = 24;

/// 窓の印: 問いの窓（DB に残す字）と、窓の全部から出した列の指紋と `unboundRows`。続きの問いのたびに出し直して比べる。
pub(crate) struct Window<'a> {
    pub frame: Frame,
    pub from: &'a str,
    pub to: &'a str,
    pub fingerprint: String,
    /// 道具の呼びの `unboundRows`（request-intervals は None）。
    pub unbound: Option<i64>,
}

/// 続きの位置（前のページの最後の行の時刻と結び）。
pub(crate) struct Cursor {
    pub time: String,
    pub tie: String,
}

/// 列の鍵の並びの指紋（JSON の配列の字の SHA-256 の 16 進）。
pub(crate) fn fingerprint(keys: &[String]) -> String {
    let digest = Sha256::digest(serde_json::Value::from(keys).to_string().as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

impl Window<'_> {
    /// 最後の行の後ろを指す印。
    pub(crate) fn token(&self, time: &str, tie: &str) -> String {
        let unbound = self.unbound.map(|n| n.to_string());
        let mut parts = vec![
            self.frame.kind(),
            self.from,
            self.to,
            &self.fingerprint,
            time,
            tie,
        ];
        parts.extend(unbound.as_deref());
        token::encode(&parts)
    }

    /// 印の字のいちばん長い形（答えの大きさの見積もりに使う。結びは 36 字のセッションの id か 19 字の通し番号）。
    pub(crate) fn longest_token(&self) -> String {
        let time = "0".repeat(STAMP_LEN);
        let tie = "0".repeat(36);
        let unbound = self.unbound.map(|_| i64::MAX.to_string());
        let mut parts = vec![
            self.frame.kind(),
            self.from,
            self.to,
            &self.fingerprint,
            &time,
            &tie,
        ];
        parts.extend(unbound.as_deref());
        token::encode(&parts)
    }

    /// 続きの印を読む。崩れた印・ほかの frame か窓の印は Err（400 の文）。窓の中身が替わっていれば、読み直させる文の Err。
    pub(crate) fn read(&self, next: &str) -> Result<Cursor, String> {
        let broken = || text("frame-next-broken");
        let parts = token::decode(next).ok_or_else(broken)?;
        if parts[0] != self.frame.kind() {
            return Err(text("frame-next-other"));
        }
        if parts.len() != self.frame.parts() {
            return Err(broken());
        }
        if parts[1] != self.from || parts[2] != self.to {
            return Err(text("frame-next-other"));
        }
        let (fingerprint, time, tie) = (&parts[3], &parts[4], &parts[5]);
        let hex = fingerprint.len() == 64
            && fingerprint
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        let in_window = is_stamp(time) && time.as_str() >= self.from && time.as_str() < self.to;
        if !hex || !in_window || !self.frame.tie_is_valid(tie) {
            return Err(broken());
        }
        let unbound = match parts.get(6) {
            Some(n) => Some(
                n.parse::<i64>()
                    .ok()
                    .filter(|n| *n >= 0)
                    .ok_or_else(broken)?,
            ),
            None => None,
        };
        if *fingerprint != self.fingerprint || unbound != self.unbound {
            return Err(text("frame-next-changed"));
        }
        Ok(Cursor {
            time: time.clone(),
            tie: tie.clone(),
        })
    }
}

/// DB に残す時刻の字（UTC・ミリ秒まで・24 字）か。在る時刻で、読んで書き直した字が同じ物だけ（`12:99` などの在らない時刻は断る）。
fn is_stamp(time: &str) -> bool {
    time.len() == STAMP_LEN
        && time::OffsetDateTime::parse(time, &time::format_description::well_known::Rfc3339)
            .is_ok_and(|t| db::stamp(t) == time)
}
