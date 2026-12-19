//! Quét file, nhận diện ngôn ngữ/bảng mã sub, đọc số tập, ghép cặp video ↔ sub.
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const VIDEO_EXT: &[&str] = &[
    "mkv", "mp4", "m4v", "mov", "avi", "divx", "wmv", "asf", "flv", "f4v", "webm", "ts", "m2ts", "mts", "m2t", "tp",
    "trp", "mpg", "mpeg", "mpe", "vob", "ogv", "ogm", "3gp", "3g2", "rm", "rmvb",
];
pub const SUB_EXT: &[&str] = &["srt", "ass", "ssa", "vtt", "sup", "idx", "sub"];

#[derive(Debug, Clone, Default)]
pub struct Scan {
    pub videos: Vec<PathBuf>,
    pub subs: Vec<PathBuf>,
    pub unreadable: Vec<PathBuf>,
}

/// inputs = thư mục và/hoặc file, thứ tự bất kỳ. Khử trùng lặp. `recursive` không đi vào thư mục "subbed".
/// `.sub` có `.idx` cùng tên là dữ liệu VobSub → bỏ qua (`.idx` mới là track).
pub fn scan(inputs: &[PathBuf], recursive: bool) -> Scan {
    let mut s = Scan::default();
    let mut files = Vec::new();
    for p in inputs {
        match fs::metadata(p) {
            Ok(m) if m.is_dir() => walk(p, recursive, &mut files, &mut s.unreadable),
            Ok(_) => files.push(p.clone()),
            Err(_) => s.unreadable.push(p.clone()),
        }
    }
    let mut seen = HashSet::new();
    for p in files {
        if !seen.insert(fs::canonicalize(&p).unwrap_or_else(|_| p.clone())) {
            continue;
        }
        let ext = ext(&p);
        if VIDEO_EXT.contains(&ext.as_str()) {
            s.videos.push(p);
        } else if SUB_EXT.contains(&sub_ext(&p).as_str()) && !(ext == "sub" && p.with_extension("idx").is_file()) {
            s.subs.push(p);
        }
    }
    s
}

fn walk(dir: &Path, recursive: bool, files: &mut Vec<PathBuf>, unreadable: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return unreadable.push(dir.to_path_buf()) };
    for p in rd.flatten().map(|e| e.path()) {
        if !p.is_dir() {
            files.push(p);
        } else if recursive && !name(&p).eq_ignore_ascii_case("subbed") {
            walk(&p, recursive, files, unreadable);
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubTrack {
    pub path: PathBuf,
    pub lang: Option<String>,
    pub charenc: Option<&'static str>,
    /// Dời thời gian sub khi ghép (ms, âm = sớm hơn). sub_track() đặt 0.
    pub offset_ms: i64,
}

/// lang lấy từ hậu tố cuối của stem ("X.vi.srt" → "vie"); charenc đọc từ nội dung (chỉ sub dạng text). None = UTF-8/BOM/ASCII.
pub fn sub_track(path: PathBuf) -> SubTrack {
    let (e, se) = (ext(&path), sub_ext(&path));
    // "Tên.vi" (SRT mất đuôi) → ngôn ngữ nằm ở chính đuôi file.
    let lang = if e != se { lang_info(&e).map(|l| l.0) } else { detect_lang(&stem(&path)).1 }.map(String::from);
    let charenc = match se.as_str() {
        "srt" | "ass" | "ssa" | "vtt" | "sub" => fs::read(&path).ok().and_then(|b| detect_charenc(&b)),
        _ => None,
    };
    SubTrack { path, lang, charenc, offset_ms: 0 }
}

#[derive(Debug, Clone)]
pub struct Job {
    pub video: PathBuf,
    pub subs: Vec<SubTrack>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchMode {
    Episode,
    Sorted,
}

impl MatchMode {
    pub fn label(self) -> &'static str {
        match self {
            MatchMode::Episode => crate::tr("số tập", "episode number"),
            MatchMode::Sorted => crate::tr("sort A-Z (thứ tự file)", "A-Z sort (file order)"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub jobs: Vec<Job>,
    pub mode: MatchMode,
    pub unmatched_videos: Vec<PathBuf>,
    pub unmatched_subs: Vec<PathBuf>,
}

/// Ghép theo số tập nếu mọi video có số tập riêng và mọi sub có số tập (nhiều sub chung 1 tập được),
/// ngược lại sort A-Z tự nhiên rồi ghép theo thứ tự (sub gom nhóm theo tên bỏ hậu tố ngôn ngữ).
pub fn plan(mut videos: Vec<PathBuf>, mut subs: Vec<PathBuf>) -> Plan {
    videos.sort_by_cached_key(|p| nat_key(&name(p)));
    subs.sort_by_cached_key(|p| nat_key(&name(p)));
    by_episode(&videos, &subs).unwrap_or_else(|| by_order(videos, subs))
}

fn base_stem(p: &Path) -> String {
    let s = stem(p);
    detect_lang(&s).0.to_string()
}

fn by_episode(videos: &[PathBuf], subs: &[PathBuf]) -> Option<Plan> {
    let ep = |p: &PathBuf| episode(&base_stem(p));
    let ve: Vec<u32> = videos.iter().map(ep).collect::<Option<_>>()?;
    if ve.iter().collect::<HashSet<_>>().len() != ve.len() {
        return None;
    }
    let se: Vec<u32> = subs.iter().map(ep).collect::<Option<_>>()?;
    let (mut jobs, mut unmatched_videos) = (Vec::new(), Vec::new());
    for (v, e) in videos.iter().zip(&ve) {
        let s: Vec<_> = subs.iter().zip(&se).filter(|(_, x)| *x == e).map(|(s, _)| sub_track(s.clone())).collect();
        if s.is_empty() {
            unmatched_videos.push(v.clone());
        } else {
            jobs.push((*e, Job { video: v.clone(), subs: s, enabled: true }));
        }
    }
    if jobs.is_empty() {
        return None;
    }
    jobs.sort_by_key(|j| j.0);
    let unmatched_subs = subs.iter().zip(&se).filter(|(_, e)| !ve.contains(e)).map(|(s, _)| s.clone()).collect();
    Some(Plan { jobs: jobs.into_iter().map(|j| j.1).collect(), mode: MatchMode::Episode, unmatched_videos, unmatched_subs })
}

fn by_order(videos: Vec<PathBuf>, subs: Vec<PathBuf>) -> Plan {
    // subs đã sort → trong mỗi nhóm cũng theo thứ tự tự nhiên
    let mut groups: Vec<(String, Vec<PathBuf>)> = Vec::new();
    for s in subs {
        let b = base_stem(&s);
        match groups.iter_mut().find(|g| g.0 == b) {
            Some(g) => g.1.push(s),
            None => groups.push((b, vec![s])),
        }
    }
    groups.sort_by_cached_key(|g| nat_key(&g.0));
    let n = videos.len().min(groups.len());
    let mut videos = videos.into_iter();
    let jobs = videos
        .by_ref()
        .zip(groups.drain(..n))
        .map(|(video, g)| Job { video, subs: g.1.into_iter().map(sub_track).collect(), enabled: true })
        .collect();
    Plan {
        jobs,
        mode: MatchMode::Sorted,
        unmatched_videos: videos.collect(),
        unmatched_subs: groups.into_iter().flat_map(|g| g.1).collect(),
    }
}

/// (mã ISO 639-2, tên tiếng Việt, tên tiếng Anh, các bí danh)
const LANGS: &[(&str, &str, &str, &[&str])] = &[
    ("vie", "Tiếng Việt", "Vietnamese", &["vi", "vie", "vn", "viet", "vietsub", "vietnamese"]),
    ("eng", "Tiếng Anh", "English", &["en", "eng", "english"]),
    ("jpn", "Tiếng Nhật", "Japanese", &["ja", "jp", "jpn", "japanese"]),
    ("chi", "Tiếng Trung", "Chinese", &["zh", "chs", "cht", "chi", "zho", "chinese"]),
    ("kor", "Tiếng Hàn", "Korean", &["ko", "kor", "korean"]),
    ("tha", "Tiếng Thái", "Thai", &["th", "tha", "thai"]),
    ("ind", "Tiếng Indonesia", "Indonesian", &["id", "ind", "indonesian"]),
    ("fre", "Tiếng Pháp", "French", &["fr", "fre", "fra", "french"]),
    ("spa", "Tiếng Tây Ban Nha", "Spanish", &["es", "spa", "spanish"]),
    ("ger", "Tiếng Đức", "German", &["de", "ger", "deu", "german"]),
    ("por", "Tiếng Bồ Đào Nha", "Portuguese", &["pt", "por", "portuguese"]),
    ("rus", "Tiếng Nga", "Russian", &["ru", "rus", "russian"]),
];

/// "vi"/"vie"/"vn" → ("vie", "Tiếng Việt" | "Vietnamese" theo ngôn ngữ giao diện). Dùng cho nhận diện hậu tố, chuẩn hoá lang trong Options, và title track.
pub fn lang_info(s: &str) -> Option<(&'static str, &'static str)> {
    let s = s.trim().to_lowercase();
    LANGS.iter().find(|l| l.3.contains(&s.as_str())).map(|l| (l.0, crate::tr(l.1, l.2)))
}

/// "Show.E01.vi" → ("Show.E01", Some("vie")); cũng tách bằng _ - và dấu cách ("05_Vietnamese" → ("05", Some("vie")));
/// hậu tố lạ ("X.2023") → (nguyên stem, None).
fn detect_lang(stem: &str) -> (&str, Option<&'static str>) {
    const SEP: [char; 4] = ['.', '_', '-', ' '];
    if let Some((base, suf)) = stem.rsplit_once(SEP)
        && let base = base.trim_end_matches(SEP)
        && !base.is_empty()
        && let Some((code, _)) = lang_info(suf)
    {
        return (base, Some(code));
    }
    (stem, None)
}

/// BOM UTF-8/UTF-16 hoặc UTF-8 hợp lệ (gồm ASCII) → None (ffmpeg tự đọc đúng); còn lại coi là CP1258.
// ponytail: mọi file không phải UTF-8 đều đoán CP1258; sub TCVN3/VNI sẽ ra chữ sai, cần bộ nhận diện riêng (tính năng sau).
fn detect_charenc(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) || std::str::from_utf8(b).is_ok() {
        None
    } else {
        Some("CP1258")
    }
}

/// Đọc số tập: S01E05, 1x05, EP05, E05, Tập 5, Tap5, 第5話, rồi tới số đứng riêng cuối cùng (bỏ năm 19xx/20xx).
fn episode(stem: &str) -> Option<u32> {
    let lower = stem.to_lowercase();
    let t: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|s| !s.is_empty()).collect();
    let digits = |s: &str| -> Option<(u32, usize)> {
        let n = s.bytes().take_while(u8::is_ascii_digit).count();
        if n == 0 { None } else { Some((s[..n].parse().ok()?, n)) }
    };
    for (i, tok) in t.iter().enumerate() {
        // s01e05
        if let Some(r) = tok.strip_prefix('s')
            && let Some((_, n)) = digits(r)
            && let Some((e, _)) = r[n..].strip_prefix('e').and_then(digits)
        {
            return Some(e);
        }
        // 1x05
        if let Some((_, n)) = digits(tok)
            && n <= 2
            && let Some((e, m)) = tok[n..].strip_prefix('x').and_then(digits)
            && m <= 3
            && n + 1 + m == tok.len()
        {
            return Some(e);
        }
        for p in ["episode", "ep", "tập", "tap", "e", "第"] {
            let Some(r) = tok.strip_prefix(p) else { continue };
            // "EP05", "e05" (<=4 số, tránh nhầm mã CRC kiểu E1234567)
            if let Some((e, n)) = digits(r)
                && n <= 4
                && (n == r.len() || p == "第")
            {
                return Some(e);
            }
            // "Ep 05", "Tập 5"
            if r.is_empty()
                && p != "第"
                && let Some(e) = t.get(i + 1).filter(|x| x.bytes().all(|b| b.is_ascii_digit())).and_then(|x| x.parse().ok())
            {
                return Some(e);
            }
        }
    }
    // ponytail: heuristic "số đứng riêng cuối cùng", đủ cho đa số tên phổ biến; sai thì dùng sort A-Z
    t.iter()
        .filter(|x| x.len() <= 4 && x.bytes().all(|b| b.is_ascii_digit()))
        .filter_map(|x| x.parse::<u32>().ok())
        .rfind(|&n| !(1900..=2099).contains(&n))
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Chunk {
    Num(u64),
    Txt(String),
}

/// Khoá sort tự nhiên: "Ep 2" < "Ep 10".
fn nat_key(s: &str) -> Vec<Chunk> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in s.to_lowercase().chars() {
        if cur.chars().next().is_some_and(|f| f.is_ascii_digit() != c.is_ascii_digit()) {
            out.push(chunk(std::mem::take(&mut cur)));
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        out.push(chunk(cur));
    }
    out
}

fn chunk(s: String) -> Chunk {
    if s.starts_with(|c: char| c.is_ascii_digit()) { Chunk::Num(s.parse().unwrap_or(u64::MAX)) } else { Chunk::Txt(s) }
}

fn name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}
fn stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}
fn ext(p: &Path) -> String {
    p.extension().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Định dạng thật của sub: theo đuôi; riêng tệp đuôi là mã ngôn ngữ ("Tên.vi") mà nội dung là SRT → "srt".
pub(crate) fn sub_ext(p: &Path) -> String {
    let e = ext(p);
    if SUB_EXT.contains(&e.as_str()) || lang_info(&e).is_none() {
        return e;
    }
    let mut head = [0u8; 256];
    let n = fs::File::open(p).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
    let t = String::from_utf8_lossy(&head[..n]);
    let mut lines = t.trim_start_matches('\u{feff}').trim_start().lines();
    let srt = lines.next().is_some_and(|l| !l.trim().is_empty() && l.trim().bytes().all(|b| b.is_ascii_digit()))
        && lines.next().is_some_and(|l| l.contains("-->"));
    if srt { "srt".into() } else { e }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn pb(v: &[&str]) -> Vec<PathBuf> {
        v.iter().map(PathBuf::from).collect()
    }
    fn names(v: &[PathBuf]) -> Vec<String> {
        v.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn episodes() {
        for (s, e) in [
            ("Show.S01E05.1080p.x264", Some(5)),
            ("[Group] Show 2 - 05 [1080p][ABCD1234]", Some(5)),
            ("Show 1x12", Some(12)),
            ("Show EP07", Some(7)),
            ("Show Ep 08 Vietsub", Some(8)),
            ("Phim Tập 9", Some(9)),
            ("phim_tap10", Some(10)),
            ("番組 第3話", Some(3)),
            ("Show (2023) - 11", Some(11)),
            ("Show - 11 (2023)", Some(11)),
            ("Movie (2023)", None),
            ("[SubsPlease] Show - 05 (1080p)", Some(5)),
            ("Show S2 - 05 (1920x1080)", Some(5)),
        ] {
            assert_eq!(episode(s), e, "{s}");
        }
        assert_eq!(episode(detect_lang("Show.E01.vi").0), Some(1));
        assert_eq!(episode(detect_lang("Show 2023.vie").0), None);
    }

    #[test]
    fn natural_sort() {
        let mut v = vec!["a 10", "a 2", "A 1", "b"];
        v.sort_by_key(|s| nat_key(s));
        assert_eq!(v, ["A 1", "a 2", "a 10", "b"]);
    }

    #[test]
    fn langs() {
        assert_eq!(detect_lang("X.vi"), ("X", Some("vie")));
        assert_eq!(detect_lang("Show.E01.ENG"), ("Show.E01", Some("eng")));
        assert_eq!(detect_lang("X.2023"), ("X.2023", None));
        assert_eq!(detect_lang("X"), ("X", None));
        assert_eq!(detect_lang("05_Vietnamese"), ("05", Some("vie")));
        assert_eq!(detect_lang("Show E01 - eng"), ("Show E01", Some("eng")));
        assert_eq!(detect_lang("Show-2023"), ("Show-2023", None));
        assert_eq!(lang_info("vietsub"), Some(("vie", "Tiếng Việt")));
        assert_eq!(lang_info("VN"), Some(("vie", "Tiếng Việt")));
        assert_eq!(lang_info("english").map(|l| l.0), Some("eng"));
        assert_eq!(lang_info("jp").map(|l| l.0), Some("jpn"));
        assert_eq!(lang_info("chs").map(|l| l.0), Some("chi"));
        assert_eq!(lang_info("fra").map(|l| l.0), Some("fre"));
        assert_eq!(lang_info("deu").map(|l| l.0), Some("ger"));
        assert_eq!(lang_info("xyz"), None);
        assert_eq!(MatchMode::Episode.label(), "số tập");
    }

    #[test]
    fn charenc() {
        assert_eq!(detect_charenc("chào".as_bytes()), None);
        assert_eq!(detect_charenc(b"\xef\xbb\xbfch\xc3\xa0o"), None);
        assert_eq!(detect_charenc(b"\xff\xfec\x00h\x00\xe0\x00o\x00"), None);
        assert_eq!(detect_charenc(b"ch\xe0o"), Some("CP1258"));
        assert_eq!(detect_charenc(b"hello"), None);
    }

    #[test]
    fn plan_episode_multi_sub() {
        let p = plan(
            pb(&["d/Show - 02.mkv", "d/Show - 01.mkv", "d/Show - 03.mkv"]),
            pb(&["d/Show - 01.vi.srt", "d/Show - 01.en.srt", "d/Show - 02.srt", "d/Show - 09.srt"]),
        );
        assert_eq!(p.mode, MatchMode::Episode);
        assert_eq!(p.jobs.len(), 2);
        assert_eq!(name(&p.jobs[0].video), "Show - 01.mkv");
        let s: Vec<_> = p.jobs[0].subs.iter().map(|t| (name(&t.path), t.lang.clone())).collect();
        assert_eq!(s, [("Show - 01.en.srt".into(), Some("eng".to_string())), ("Show - 01.vi.srt".into(), Some("vie".into()))]);
        assert!(p.jobs.iter().all(|j| j.enabled));
        assert_eq!(names(&p.unmatched_videos), ["Show - 03.mkv"]);
        assert_eq!(names(&p.unmatched_subs), ["Show - 09.srt"]);
    }

    #[test]
    fn plan_sorted_fallback() {
        // video không có số tập → sort A-Z, sub gom theo base stem
        let p = plan(pb(&["b.mkv", "a.mkv", "c.mkv"]), pb(&["a.vi.srt", "b.srt", "a.en.srt"]));
        assert_eq!(p.mode, MatchMode::Sorted);
        assert_eq!(p.jobs.len(), 2);
        assert_eq!(name(&p.jobs[0].video), "a.mkv");
        assert_eq!(names(&p.jobs[0].subs.iter().map(|t| t.path.clone()).collect::<Vec<_>>()), ["a.en.srt", "a.vi.srt"]);
        assert_eq!(name(&p.jobs[1].video), "b.mkv");
        assert_eq!(names(&p.unmatched_videos), ["c.mkv"]);
        assert!(p.unmatched_subs.is_empty());

        // số tập trùng giữa 2 video → cũng rơi về sort
        let p = plan(pb(&["A - 01.mkv", "B - 01.mkv"]), pb(&["A - 01.srt", "B - 01.srt"]));
        assert_eq!(p.mode, MatchMode::Sorted);
        assert_eq!(p.jobs.len(), 2);
    }

    #[test]
    fn plan_empty() {
        let p = plan(vec![], vec![]);
        assert_eq!(p.mode, MatchMode::Sorted);
        assert!(p.jobs.is_empty() && p.unmatched_videos.is_empty() && p.unmatched_subs.is_empty());
    }

    #[test]
    fn srt_without_extension() {
        let d = std::env::temp_dir().join(format!("subadd-noext-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("Show.S01E05.vi"), "1\r\n00:00:01,000 --> 00:00:02,000\r\nchào\r\n").unwrap();
        fs::write(d.join("notes.vi"), "hello").unwrap();
        let s = scan(std::slice::from_ref(&d), false);
        let t = sub_track(d.join("Show.S01E05.vi"));
        let e = sub_ext(&t.path);
        fs::remove_dir_all(&d).unwrap();
        assert_eq!(s.subs.len(), 1);
        assert_eq!((e.as_str(), t.lang.as_deref()), ("srt", Some("vie")));
    }

    #[test]
    fn sub_track_reads() {
        let d = std::env::temp_dir().join(format!("subadd-track-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("x.vi.srt"), b"ch\xe0o").unwrap();
        fs::write(d.join("x.idx"), b"\xe0").unwrap();
        let t = sub_track(d.join("x.vi.srt"));
        let i = sub_track(d.join("x.idx"));
        let m = sub_track(d.join("missing.srt"));
        fs::remove_dir_all(&d).unwrap();
        assert_eq!((t.lang.as_deref(), t.charenc), (Some("vie"), Some("CP1258")));
        assert_eq!(i.charenc, None);
        assert_eq!(m.charenc, None);
    }

    #[test]
    fn scan_dir() {
        let d = std::env::temp_dir().join(format!("subadd-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        for sub in ["", "sub1", "subbed"] {
            fs::create_dir_all(d.join(sub)).unwrap();
        }
        for f in ["a.mkv", "a.idx", "a.sub", "b.sub", "c.SRT", "note.txt", "sub1/d.mp4", "subbed/e.mkv"] {
            fs::write(d.join(f), b"x").unwrap();
        }
        let flat = scan(std::slice::from_ref(&d), false);
        let rec = scan(std::slice::from_ref(&d), true);
        let direct = scan(&[d.join("subbed/e.mkv"), d.clone(), d.join("c.SRT"), d.join("nope")], false);
        fs::remove_dir_all(&d).unwrap();

        let sorted = |v: &[PathBuf]| {
            let mut n = names(v);
            n.sort();
            n
        };
        assert_eq!(sorted(&flat.videos), ["a.mkv"]);
        assert_eq!(sorted(&flat.subs), ["a.idx", "b.sub", "c.SRT"]);
        assert_eq!(sorted(&rec.videos), ["a.mkv", "d.mp4"]);
        assert_eq!(sorted(&direct.videos), ["a.mkv", "e.mkv"]);
        assert_eq!(sorted(&direct.subs), ["a.idx", "b.sub", "c.SRT"]);
        assert_eq!(names(&direct.unreadable), ["nope"]);
        assert!(flat.unreadable.is_empty());
    }
}
