//! Đọc/ghi dòng phụ đề dạng text (đọc qua ffmpeg → SRT → parse).
use crate::{SubTrack, Tools, tr};
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub start_ms: i64,
    pub end_ms: i64,
    /// Văn bản thuần, xuống dòng bằng '\n' (đã bỏ thẻ định dạng ASS/HTML).
    pub text: String,
}

/// Luồng phụ đề có sẵn trong video (để dịch, xem hoặc hiện badge).
#[derive(Debug, Clone, PartialEq)]
pub struct EmbeddedSub {
    /// Chỉ số stream tuyệt đối (dùng với -map 0:<index>).
    pub index: u32,
    /// Mã ISO 639-2 nếu có tag, vd "eng".
    pub lang: Option<String>,
    pub codec: String,
    pub title: Option<String>,
}

const TEXT_CODECS: &[&str] = &["subrip", "ass", "ssa", "webvtt", "mov_text", "text", "microdvd", "subviewer"];

impl EmbeddedSub {
    /// Sub dạng chữ (đọc được cue); còn lại là ảnh (PGS, VobSub, DVB).
    pub fn is_text(&self) -> bool {
        TEXT_CODECS.contains(&self.codec.as_str())
    }
}

/// Đọc mọi định dạng text (srt/ass/ssa/vtt/microdvd, kể cả charenc) — qua ffmpeg chuyển sang SRT rồi parse.
/// Áp dụng `sub.offset_ms`. Sub dạng ảnh (sup/idx) → Err.
pub fn read_cues(tools: &Tools, sub: &SubTrack) -> Result<Vec<Cue>, String> {
    let ext = crate::scan::sub_ext(&sub.path);
    if ext == "sup" || ext == "idx" || (ext == "sub" && sub.path.with_extension("idx").is_file()) {
        return Err(format!("{} {}", tr("Sub dạng ảnh, không đọc được chữ:", "Image-based subtitle, no text to read:"), sub.path.display()));
    }
    let mut args: Vec<OsString> = vec!["-v".into(), "error".into(), "-nostdin".into()];
    if let Some(enc) = sub.charenc {
        args.extend(["-sub_charenc".into(), enc.into()]);
    }
    args.extend(["-i".into(), sub.path.clone().into_os_string()]);
    let mut cues = ffmpeg_srt(tools, args)?;
    for c in &mut cues {
        c.start_ms = (c.start_ms + sub.offset_ms).max(0);
        c.end_ms = (c.end_ms + sub.offset_ms).max(0);
    }
    cues.retain(|c| c.end_ms > 0);
    Ok(cues)
}

/// Luồng sub dạng text trong video.
pub fn embedded_text_subs(tools: &Tools, video: &Path) -> Vec<EmbeddedSub> {
    embedded_subs(tools, video).into_iter().filter(EmbeddedSub::is_text).collect()
}

/// Mọi luồng sub trong video (ffprobe); lỗi → rỗng.
pub fn embedded_subs(tools: &Tools, video: &Path) -> Vec<EmbeddedSub> {
    let out = command(&tools.ffprobe)
        .args(["-v", "error", "-select_streams", "s", "-show_entries", "stream=index,codec_name:stream_tags=language,title", "-of", "json"])
        .arg(video)
        .stdin(Stdio::null())
        .output();
    out.ok().filter(|o| o.status.success()).map(|o| parse_probe_json(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default()
}

fn parse_probe_json(s: &str) -> Vec<EmbeddedSub> {
    let v: serde_json::Value = serde_json::from_str(s).unwrap_or_default();
    let tag = |st: &serde_json::Value, k: &str| st["tags"][k].as_str().map(String::from);
    v["streams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|st| {
            Some(EmbeddedSub {
                index: st["index"].as_u64()? as u32,
                lang: tag(st, "language"),
                codec: st["codec_name"].as_str()?.into(),
                title: tag(st, "title"),
            })
        })
        .collect()
}

/// Đọc một luồng sub text trong video.
pub fn read_embedded_cues(tools: &Tools, video: &Path, index: u32) -> Result<Vec<Cue>, String> {
    let args = vec!["-v".into(), "error".into(), "-nostdin".into(), "-i".into(), video.as_os_str().to_owned(), "-map".into(), format!("0:{index}").into()];
    ffmpeg_srt(tools, args)
}

/// Ghi SRT UTF-8 (đánh số lại từ 1, bỏ cue rỗng), qua file `.part` rồi đổi tên.
pub fn write_srt(cues: &[Cue], dst: &Path) -> std::io::Result<()> {
    let mut part = dst.as_os_str().to_owned();
    part.push(".part");
    let res = fs::write(&part, to_srt(cues)).and_then(|()| fs::rename(&part, dst));
    if res.is_err() {
        let _ = fs::remove_file(&part);
    }
    res
}

/// `args` (đầu vào) + "-f srt -" → parse stdout.
fn ffmpeg_srt(tools: &Tools, mut args: Vec<OsString>) -> Result<Vec<Cue>, String> {
    args.extend(["-f".into(), "srt".into(), "-".into()]);
    let out = command(&tools.ffmpeg)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{} {e}", tr("Không chạy được ffmpeg:", "Cannot run ffmpeg:")))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let err = err.trim();
        let tail: String = err.chars().skip(err.chars().count().saturating_sub(300)).collect();
        return Err(format!("{} {tail}", tr("ffmpeg không đọc được sub:", "ffmpeg could not read the subtitle:")));
    }
    Ok(parse_srt(&String::from_utf8_lossy(&out.stdout)))
}

fn command(prog: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(prog);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// Parse SRT dễ dãi: CRLF, BOM, thiếu dòng số, thừa dòng trống, ms ngăn bằng ',' hoặc '.'.
fn parse_srt(s: &str) -> Vec<Cue> {
    let mut cues: Vec<Cue> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let mut open = false; // đang gom chữ cho cue cuối
    let flush = |cues: &mut Vec<Cue>, lines: &mut Vec<String>| {
        if let Some(c) = cues.last_mut() {
            c.text = clean(&lines.join("\n"));
        }
        lines.clear();
    };
    for line in s.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some((a, b)) = timing(line) {
            // Dòng số dính liền (thiếu dòng trống) thuộc cue sau, không phải chữ.
            if open && lines.last().is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit())) {
                lines.pop();
            }
            if open {
                flush(&mut cues, &mut lines);
            }
            cues.push(Cue { start_ms: a, end_ms: b, text: String::new() });
            open = true;
        } else if line.is_empty() {
            if open {
                flush(&mut cues, &mut lines);
            }
            open = false;
        } else if open {
            lines.push(line.to_string());
        }
    }
    if open {
        flush(&mut cues, &mut lines);
    }
    cues
}

/// "00:00:01,000 --> 00:00:02.500 X1:…" → (1000, 2500)
fn timing(line: &str) -> Option<(i64, i64)> {
    let (a, b) = line.split_once("-->")?;
    Some((time(a.trim())?, time(b.split_whitespace().next()?)?))
}

/// "h:mm:ss,mmm" / "mm:ss.mmm" → ms
fn time(s: &str) -> Option<i64> {
    let (hms, frac) = s.split_once([',', '.']).unwrap_or((s, "0"));
    let mut t = 0i64;
    for p in hms.split(':') {
        t = t * 60 + p.trim().parse::<i64>().ok()?;
    }
    let frac: String = frac.chars().take(3).collect();
    let ms = frac.parse::<i64>().ok()? * 10i64.pow(3 - frac.len() as u32);
    Some(t * 1000 + ms)
}

/// Bỏ thẻ HTML (<i>, </b>, <font …>) và ASS ({\…}); \N, \n → xuống dòng, \h → dấu cách.
fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let tag_end = match c {
            '<' if rest[1..].trim_start_matches('/').starts_with(|c: char| c.is_ascii_alphabetic()) => rest.find('>'),
            '{' if rest[1..].starts_with('\\') => rest.find('}'),
            _ => None,
        };
        if let Some(e) = tag_end {
            rest = &rest[e + 1..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    let out = out.replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " ");
    out.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

fn to_srt(cues: &[Cue]) -> String {
    let ts = |ms: i64| {
        let ms = ms.max(0);
        format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
    };
    let mut s = String::new();
    for (i, c) in cues.iter().filter(|c| !c.text.trim().is_empty()).enumerate() {
        s += &format!("{}\n{} --> {}\n{}\n\n", i + 1, ts(c.start_ms), ts(c.end_ms), c.text.trim());
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(a: i64, b: i64, t: &str) -> Cue {
        Cue { start_ms: a, end_ms: b, text: t.into() }
    }

    #[test]
    fn parse_tolerant() {
        let s = "\u{feff}1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>Hello</i>\r\n<font color=\"#fff\">world</font>\r\n\r\n\r\n\
                 00:00:03.000 --> 00:00:04.000 X1:10 Y1:20\n{\\an8}Top\\Nline\n3\n00:01:00,5 --> 01:00:00,000\na < b\n\n\n";
        assert_eq!(
            parse_srt(s),
            vec![cue(1000, 2500, "Hello\nworld"), cue(3000, 4000, "Top\nline"), cue(60_500, 3_600_000, "a < b")]
        );
        assert!(parse_srt("").is_empty());
        assert!(parse_srt("garbage\n\nmore").is_empty());
    }

    #[test]
    fn times() {
        assert_eq!(time("01:02:03,004"), Some(3_723_004));
        assert_eq!(time("02:03.4"), Some(123_400));
        assert_eq!(time("x"), None);
    }

    #[test]
    fn clean_tags() {
        assert_eq!(clean("{\\pos(1,2)\\i1}Hi{\\i0} <b>there</b>\\hyou"), "Hi there you");
        assert_eq!(clean("{not a tag} 1<2"), "{not a tag} 1<2");
    }

    #[test]
    fn write_roundtrip() {
        let cues = vec![cue(5, 3_723_004, "Một\nhai"), cue(10, 20, "  "), cue(4000, 5000, "ba")];
        let s = to_srt(&cues);
        assert!(s.starts_with("1\n00:00:00,005 --> 01:02:03,004\nMột\nhai\n\n2\n00:00:04,000"), "{s}");
        assert_eq!(parse_srt(&s), vec![cues[0].clone(), cues[2].clone()]);

        let d = std::env::temp_dir().join(format!("subadd-srt-{}.srt", std::process::id()));
        write_srt(&cues, &d).unwrap();
        let back = fs::read_to_string(&d).unwrap();
        fs::remove_file(&d).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn probe_json() {
        let j = r#"{"streams":[{"index":2,"codec_name":"subrip","tags":{"language":"eng","title":"Full"}},
                   {"index":3,"codec_name":"hdmv_pgs_subtitle"},{"index":4,"codec_name":"ass"}]}"#;
        let all = parse_probe_json(j);
        assert_eq!(
            all,
            vec![
                EmbeddedSub { index: 2, lang: Some("eng".into()), codec: "subrip".into(), title: Some("Full".into()) },
                EmbeddedSub { index: 3, lang: None, codec: "hdmv_pgs_subtitle".into(), title: None },
                EmbeddedSub { index: 4, lang: None, codec: "ass".into(), title: None },
            ]
        );
        assert_eq!(all.iter().map(EmbeddedSub::is_text).collect::<Vec<_>>(), [true, false, true]);
        assert!(parse_probe_json("not json").is_empty());
    }
}
