//! Timed lyrics for the player and desktop. No world coordinates or game events.
use base64::{engine::general_purpose::STANDARD, Engine};
use regex::Regex;
use std::{io::Read, sync::LazyLock};

#[derive(Clone, Debug, Default)]
pub struct Word {
    pub start: u64,
    pub len: u64,
    pub text: String,
}
#[derive(Clone, Debug, Default)]
pub struct Line {
    pub ms: u64,
    pub text: String,
    pub translation: String,
    pub words: Vec<Word>,
}
pub type Lyrics = Vec<Line>;
pub fn active(lines: &[Line], ms: u64) -> Option<usize> {
    lines.partition_point(|x| x.ms <= ms).checked_sub(1)
}
impl Line {
    pub fn progress(&self, ms: u64) -> f32 {
        if self.words.is_empty() {
            return 1.;
        }
        let mut done = 0.;
        let mut total = 0.;
        for w in &self.words {
            let weight = w
                .text
                .chars()
                .map(|c| if c.is_ascii() { 0.55 } else { 1. })
                .sum::<f32>();
            total += weight;
            done += weight * (ms.saturating_sub(w.start) as f32 / w.len.max(1) as f32).min(1.);
        }
        done / total.max(0.1)
    }
}
fn clean(text: &str) -> String {
    text.trim()
        .trim_start_matches('\u{feff}')
        .replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}
fn content(s: &str) -> bool {
    if s.is_empty() || s == "//" || s == "纯音乐，请欣赏" {
        return false;
    }
    static CREDITS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(作词|作曲|编曲|作詞|編曲|制作人|混音|监制|母带|录音|吉他|出品|词|曲|策划|歌词|演唱|lrc|lyrics by|composed by)\s*[:：]").unwrap()
    });
    !CREDITS.is_match(s)
}
fn finish(mut lines: Lyrics) -> Lyrics {
    lines.retain(|l| content(&l.text));
    lines.sort_by_key(|l| l.ms);
    let mut acc: Lyrics = Vec::with_capacity(lines.len());
    for l in lines {
        if let Some(last) = acc.last_mut().filter(|a| a.ms == l.ms) {
            if last.text != l.text && last.translation.is_empty() {
                last.translation = l.text
            }
        } else {
            acc.push(l)
        }
    }
    acc
}
pub fn lrc(text: &str) -> Lyrics {
    static TAG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\[([0-9]{1,4}):([0-9]{1,2})(?:[.:]([0-9]{1,3}))?\]").unwrap()
    });
    static OFFSET: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\[offset:\s*([+-]?\d+)\]").unwrap());
    let offset = OFFSET
        .captures(text)
        .and_then(|c| c[1].parse::<i64>().ok())
        .unwrap_or(0)
        .clamp(-60000, 60000);
    let mut out = Vec::new();
    for raw in text.lines().take(20000) {
        let mut stamps = Vec::new();
        let mut end = 0;
        for c in TAG.captures_iter(raw).take(32) {
            end = c.get(0).unwrap().end();
            let m = c[1].parse::<i64>().unwrap_or(0);
            let s = c[2].parse::<i64>().unwrap_or(0);
            let frac = c.get(3).map(|v| v.as_str()).unwrap_or("");
            let ms = frac.parse::<i64>().unwrap_or(0) * 10i64.pow(3 - frac.len() as u32);
            stamps.push(((60 * m + s) * 1000 + ms - offset).max(0) as u64);
        }
        if stamps.is_empty() {
            continue;
        }
        let val = clean(&raw[end..]);
        if val.len() > 4096 || !content(&val) {
            continue;
        }
        for ms in stamps {
            out.push(Line {
                ms,
                text: val.clone(),
                ..Line::default()
            })
        }
    }
    finish(out)
}
pub fn translated(mut out: Lyrics, tr: Lyrics) -> Lyrics {
    for l in &mut out {
        let k = tr.partition_point(|x| x.ms < l.ms);
        if let Some(t) = tr[k.saturating_sub(1)..(k + 1).min(tr.len())]
            .iter()
            .min_by_key(|x| x.ms.abs_diff(l.ms))
        {
            if l.translation.is_empty()
                && t.ms.abs_diff(l.ms) <= 500
                && t.text != l.text
                && content(&t.text)
            {
                l.translation = t.text.clone()
            }
        }
    }
    out
}

#[derive(Copy, Clone)]
pub enum Timing {
    Yrc,
    Krc,
    Qrc,
}
pub fn timed(text: &str, kind: Timing) -> Lyrics {
    static LINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\[(\d{1,10}),\d+\](.*)").unwrap());
    static Y: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\((\d{1,10}),(\d{1,7}),\d+\)([^(]*)").unwrap());
    static K: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"<(\d{1,10}),(\d{1,7}),\d+>([^<]*)").unwrap());
    static Q: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"([^(]*)\((\d{1,10}),(\d{1,7})\)").unwrap());
    let mut lines = vec![];
    let pat = match kind {
        Timing::Yrc => &*Y,
        Timing::Krc => &*K,
        Timing::Qrc => &*Q,
    };
    for raw in text.lines().take(20000) {
        let Some(c) = LINE.captures(raw.trim()) else {
            continue;
        };
        if raw.len() > 16384 {
            continue;
        }
        let ms = c[1].parse().unwrap_or(0);
        let mut words = vec![];
        for w in pat.captures_iter(&c[2]) {
            let (a, b, t) = if matches!(kind, Timing::Qrc) {
                (2, 3, 1)
            } else {
                (1, 2, 3)
            };
            let start =
                w[a].parse::<u64>().unwrap_or(0) + if matches!(kind, Timing::Krc) { ms } else { 0 };
            words.push(Word {
                start,
                len: w[b].parse().unwrap_or(0),
                text: w[t].to_string(),
            });
        }
        let s = if words.is_empty() {
            c[2].to_string()
        } else {
            words.iter().map(|w| w.text.as_str()).collect()
        };
        lines.push(Line {
            ms,
            text: clean(&s),
            words,
            ..Line::default()
        });
    }
    if matches!(kind, Timing::Krc) {
        if let Some(tag) = text
            .lines()
            .find_map(|s| s.trim().strip_prefix("[language:")?.strip_suffix(']'))
        {
            if let Some(data) = STANDARD
                .decode(tag)
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            {
                if let Some(arr) = data["content"]
                    .as_array()
                    .and_then(|v| v.iter().find(|v| v["type"] == 1))
                    .and_then(|t| t["lyricContent"].as_array())
                {
                    for (line, row) in lines.iter_mut().zip(arr) {
                        let tr = row
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|v| v.as_str())
                            .collect::<String>();
                        if content(&tr) && tr != line.text {
                            line.translation = tr
                        }
                    }
                }
            }
        }
    }
    finish(lines)
}
pub fn netease(obj: &serde_json::Value) -> Lyrics {
    let field = |name: &str| {
        obj[name]["lyric"]
            .as_str()
            .or_else(|| obj[name].as_str())
            .unwrap_or("")
    };
    let basic = lrc(field("lrc"));
    let mut timed = timed(field("yrc"), Timing::Yrc);
    let key = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase()
    };
    let lines = if timed.is_empty() || timed.len() * 2 < basic.len() {
        basic
    } else {
        let mut cursor: usize = 0;
        for line in &mut timed {
            let k = key(&line.text);
            if k.is_empty() {
                continue;
            }
            if let Some((i, b)) = basic
                .iter()
                .enumerate()
                .skip(cursor)
                .take(10)
                .find(|(_, b)| key(&b.text) == k)
            {
                cursor = i + 1;
                if b.ms.abs_diff(line.ms) > 1200 {
                    for w in &mut line.words {
                        w.start = b.ms.saturating_add(w.start.saturating_sub(line.ms))
                    }
                    line.ms = b.ms;
                }
            }
        }
        timed.sort_by_key(|l| l.ms);
        timed
    };
    translated(lines, lrc(field("tlyric")))
}
pub fn inflate(data: &[u8]) -> Option<String> {
    let mut s = String::new();
    flate2::read::ZlibDecoder::new(data)
        .take(2097153)
        .read_to_string(&mut s)
        .ok()?;
    (s.len() <= 2097152).then_some(s)
}
pub fn krc(data: &[u8]) -> Lyrics {
    let mask = [
        0x40, 0x47, 0x61, 0x77, 0x5e, 0x32, 0x74, 0x47, 0x51, 0x36, 0x31, 0x2d, 0xce, 0xd2, 0x6e,
        0x69,
    ];
    let Some(bytes) = data.strip_prefix(b"krc1") else {
        return vec![];
    };
    let zip: Vec<_> = bytes
        .iter()
        .enumerate()
        .map(|(i, x)| x ^ mask[i % 16])
        .collect();
    inflate(&zip)
        .map(|s| timed(&s, Timing::Krc))
        .unwrap_or_default()
}
pub fn sidecar(path: &std::path::Path) -> Lyrics {
    fn decode(bytes: &[u8]) -> std::borrow::Cow<'_, str> {
        if let Some((enc, skip)) = encoding_rs::Encoding::for_bom(bytes) {
            return enc.decode_without_bom_handling(&bytes[skip..]).0;
        }
        std::str::from_utf8(bytes)
            .map(std::borrow::Cow::Borrowed)
            .unwrap_or_else(|_| encoding_rs::GBK.decode(bytes).0)
    }
    let read = |ext: &str| -> Option<Vec<u8>> {
        let file = path.with_extension(ext);
        if !file
            .metadata()
            .is_ok_and(|v| v.is_file() && v.len() <= 2_097_152)
        {
            return None;
        }
        std::fs::read(file).ok()
    };
    for ext in ["yrc", "krc", "qrc", "lrc"] {
        if let Some(bytes) = read(ext) {
            let lines = match ext {
                "krc" => krc(&bytes),
                "yrc" => timed(&decode(&bytes), Timing::Yrc),
                "qrc" => timed(&decode(&bytes), Timing::Qrc),
                _ => lrc(&decode(&bytes)),
            };
            if !lines.is_empty() {
                let other = ["tr.lrc", "tlyric.lrc"]
                    .into_iter()
                    .find_map(&read)
                    .map(|bytes| lrc(&decode(&bytes)))
                    .unwrap_or_default();
                return translated(lines, other);
            }
        }
    }
    vec![]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_sidecar_utf16_and_secondary_language() {
        let path = std::env::temp_dir().join(format!(
            "AuralisMusic-test-{:016x}.wav",
            rand::random::<u64>()
        ));
        let text = "\u{feff}[00:01.50]test line";
        let bytes = text
            .encode_utf16()
            .flat_map(|c| c.to_le_bytes())
            .collect::<Vec<_>>();
        std::fs::write(path.with_extension("lrc"), bytes).unwrap();
        std::fs::write(path.with_extension("tr.lrc"), "[00:01.50]测试行").unwrap();
        let lines = sidecar(&path);
        for ext in ["lrc", "tr.lrc"] {
            std::fs::remove_file(path.with_extension(ext)).unwrap()
        }
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "test line");
        assert_eq!(lines[0].translation, "测试行");
        assert!(lrc("[01:03.４５]x").is_empty());
    }
    #[test]
    fn lrc_and_translation() {
        let l = translated(
            lrc("[offset:100]\n[00:01.20][00:03.002] hello\n[00:00.70]作词：佚名"),
            lrc("[00:01.15]你好"),
        );
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].ms, 1100);
        assert_eq!(l[1].ms, 2902);
        assert_eq!(l[0].translation, "你好");
        assert_eq!(active(&l, 100), None);
        assert_eq!(active(&l, 3456), Some(1));
    }
    #[test]
    fn word_formats() {
        for (raw, k) in [
            ("[1000,200](1000,100,0)你(1100,100,0)好", Timing::Yrc),
            ("[1000,200]<0,100,0>你<100,100,0>好", Timing::Krc),
            ("[1000,200]你(1000,100)好(1100,100)", Timing::Qrc),
        ] {
            let a = timed(raw, k);
            assert_eq!(a[0].text, "你好");
            assert_eq!(a[0].progress(1100), 0.5);
        }
    }
}
