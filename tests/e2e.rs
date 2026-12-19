//! E2E: sinh media thật bằng ffmpeg (lavfi), chạy scan → plan → run, kiểm tra output bằng ffprobe.
//! Bỏ qua (pass) nếu không tìm thấy ffmpeg/ffprobe.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use subadd::*;

const ASS: &str = "[Script Info]\nScriptType: v4.00+\n\n[V4+ Styles]\n\
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
Style: Default,Arial,20,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,1,0,2,10,10,10,1\n\n\
[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n\
Dialogue: 0,0:00:00.00,0:00:00.90,Default,,0,0,0,,old ass\n";

fn srt(text: &str) -> String {
    format!("1\n00:00:00,000 --> 00:00:00,900\n{text}\n\n")
}

/// ffmpeg với nguồn lavfi video+audio ở input 0/1; `args` thêm phía sau.
fn make(tools: &Tools, args: &[&str]) {
    let base = ["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=d=1:s=64x48:r=10", "-f", "lavfi", "-i", "sine=d=1"];
    let out = Command::new(&tools.ffmpeg).args(base).args(args).output().expect("chạy ffmpeg");
    assert!(out.status.success(), "ffmpeg {args:?} lỗi: {}", String::from_utf8_lossy(&out.stderr));
}

#[derive(Debug)]
struct Stream {
    kind: String,
    codec: String,
    default: bool,
    lang: String,
}

fn probe(tools: &Tools, path: &Path) -> Vec<Stream> {
    let out = Command::new(&tools.ffprobe)
        .args(["-v", "error", "-show_entries", "stream=codec_type,codec_name:stream_disposition=default:stream_tags=language"])
        .args(["-of", "compact=p=0"])
        .arg(path)
        .output()
        .expect("chạy ffprobe");
    assert!(out.status.success(), "ffprobe {path:?} lỗi: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let get = |k: &str| line.split('|').find_map(|kv| kv.strip_prefix(k)?.strip_prefix('=')).unwrap_or("").to_string();
            Stream { kind: get("codec_type"), codec: get("codec_name"), default: get("disposition:default") == "1", lang: get("tag:language") }
        })
        .collect()
}

fn subs_of(tools: &Tools, path: &Path) -> Vec<Stream> {
    probe(tools, path).into_iter().filter(|s| s.kind == "subtitle").collect()
}

/// Chạy và lấy status cuối của từng job.
fn run_all(tools: &Tools, jobs: &[Job], opts: &Options, cancel: bool) -> Vec<Option<Status>> {
    let mut last = vec![None; jobs.len()];
    run(tools, jobs, opts, &AtomicBool::new(cancel), |i, st| last[i] = Some(st));
    last
}

fn find_parts(dir: &Path, found: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            find_parts(&p, found);
        } else if p.extension().is_some_and(|x| x == "part") {
            found.push(p);
        }
    }
}

#[test]
fn e2e() {
    let tools = match Tools::locate() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("bỏ qua e2e: {e}");
            return;
        }
    };
    let work = std::env::temp_dir().join(format!("subadd-e2e-{}", std::process::id()));
    let _ = fs::remove_dir_all(&work);
    let (vid, sub) = (work.join("vid"), work.join("sub"));
    fs::create_dir_all(&vid).unwrap();
    fs::create_dir_all(&sub).unwrap();

    // Sub cũ để mux sẵn vào video — nằm ngoài vid/ và sub/ để không bị scan.
    let old_ass = work.join("old.ass");
    let old_srt = work.join("old.srt");
    fs::write(&old_ass, ASS).unwrap();
    fs::write(&old_srt, srt("old mov_text")).unwrap();
    let (ep01, ep02, ep03) = (vid.join("ep01.mkv"), vid.join("ep02.mp4"), vid.join("ep03.avi"));
    let s = |p: &Path| p.to_str().unwrap().to_string();

    make(&tools, &["-i", &s(&old_ass), "-map", "0", "-map", "1", "-map", "2", "-c:v", "mpeg4", "-c:a", "aac", "-c:s", "ass",
        "-metadata:s:s:0", "language=eng", "-disposition:s:0", "default", &s(&ep01)]);
    make(&tools, &["-i", &s(&old_srt), "-map", "0", "-map", "1", "-map", "2", "-c:v", "mpeg4", "-c:a", "aac", "-c:s", "mov_text", &s(&ep02)]);
    make(&tools, &["-map", "0", "-map", "1", "-c:v", "mpeg4", "-c:a", "pcm_s16le", &s(&ep03)]);

    fs::write(sub.join("ep01.vi.srt"), srt("xin chào")).unwrap();
    fs::write(sub.join("ep01.en.srt"), srt("hello")).unwrap();
    fs::write(sub.join("ep02.srt"), b"1\r\n00:00:00,000 --> 00:00:00,900\r\nch\xe0o\r\n\r\n").unwrap(); // CP1258 "chào"
    fs::write(sub.join("ep03.vtt"), "WEBVTT\n\n00:00.000 --> 00:00.900\nhello vtt\n").unwrap();

    // Kiểm tra input sinh ra đúng trước khi đụng tới thư viện.
    let in1 = subs_of(&tools, &ep01);
    assert!(in1.len() == 1 && in1[0].codec == "ass" && in1[0].lang == "eng", "ep01 input thiếu sub ass cũ: {in1:?}");
    let in2 = subs_of(&tools, &ep02);
    assert!(in2.len() == 1 && in2[0].codec == "mov_text", "ep02 input thiếu sub mov_text cũ: {in2:?}");
    assert!(probe(&tools, &ep03).iter().any(|s| s.codec == "pcm_s16le"), "ep03 input thiếu audio pcm");

    // scan + plan (thư mục sub trước để chứng minh thứ tự không quan trọng)
    let sc = scan(&[sub.clone(), vid.clone()], false);
    assert_eq!(sc.videos.len(), 3, "scan videos: {:?}", sc.videos);
    assert_eq!(sc.subs.len(), 4, "scan subs: {:?}", sc.subs);
    let p = plan(sc.videos, sc.subs);
    assert_eq!(p.mode, MatchMode::Episode, "plan phải ghép theo số tập: {p:?}");
    assert_eq!(p.jobs.len(), 3, "plan phải có 3 job: {p:?}");
    let job = |v: &Path| p.jobs.iter().find(|j| j.video == v).unwrap_or_else(|| panic!("không có job cho {v:?}: {p:?}"));
    let j1 = job(&ep01);
    assert_eq!(j1.subs.len(), 2, "ep01 phải có 2 sub: {j1:?}");
    let mut langs: Vec<_> = j1.subs.iter().map(|t| t.lang.clone()).collect();
    langs.sort();
    assert_eq!(langs, [Some("eng".to_string()), Some("vie".to_string())], "lang của sub ep01: {j1:?}");
    let j2 = job(&ep02);
    assert_eq!(j2.subs.len(), 1, "ep02 phải có 1 sub: {j2:?}");
    assert_eq!(j2.subs[0].charenc, Some("CP1258"), "ep02.srt phải nhận CP1258: {j2:?}");

    // run lần 1: tất cả Done tại <vid>/subbed/<stem>.mkv
    let opts = Options::default();
    let st = run_all(&tools, &p.jobs, &opts, false);
    for (j, s) in p.jobs.iter().zip(&st) {
        let want = vid.join("subbed").join(Path::new(j.video.file_stem().unwrap()).with_extension("mkv"));
        assert_eq!(output_path(&j.video, &opts), want, "output_path");
        assert_eq!(s.as_ref(), Some(&Status::Done(want)), "job {:?}", j.video);
    }
    let out = |v: &Path| output_path(v, &opts);

    let o1 = subs_of(&tools, &out(&ep01));
    assert!(o1.len() == 3, "ep01 out phải có 3 sub: {o1:?}");
    assert!(o1[0].codec == "subrip" && o1[0].lang == "vie" && o1[0].default, "ep01 s:0 phải subrip/vie/default: {o1:?}");
    assert!(o1[1].codec == "subrip" && o1[1].lang == "eng" && !o1[1].default, "ep01 s:1 phải subrip/eng: {o1:?}");
    assert!(o1.iter().any(|s| s.codec == "ass" && !s.default), "ep01 phải giữ ass cũ, default=0: {o1:?}");

    let o2 = subs_of(&tools, &out(&ep02));
    assert!(o2.len() == 2 && o2.iter().all(|s| s.codec == "subrip"), "ep02 out: mov_text cũ phải thành subrip: {o2:?}");
    let txt = Command::new(&tools.ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(out(&ep02))
        .args(["-map", "0:s:0", "-f", "srt", "-"])
        .output()
        .expect("ffmpeg trích srt");
    let txt = String::from_utf8_lossy(&txt.stdout);
    assert!(txt.contains("chào"), "ep02 s:0 phải chứa 'chào' (UTF-8), được: {txt:?}");

    let o3 = subs_of(&tools, &out(&ep03));
    assert!(o3.iter().any(|s| s.codec == "subrip"), "ep03 out phải có subrip (từ vtt): {o3:?}");

    // run lần 2: đã có output → Skipped
    for (j, s) in p.jobs.iter().zip(run_all(&tools, &p.jobs, &opts, false)) {
        assert!(matches!(s, Some(Status::Skipped(_))), "lần 2 phải Skipped: {:?} → {s:?}", j.video);
    }

    // cancel đã bật sẵn (Overwrite để không rơi vào nhánh Skip) → Cancelled, không còn .part
    let ow = Options { existing: Existing::Overwrite, ..Options::default() };
    for (j, s) in p.jobs.iter().zip(run_all(&tools, &p.jobs, &ow, true)) {
        assert_eq!(s, Some(Status::Cancelled), "cancel: {:?}", j.video);
    }
    let mut parts = Vec::new();
    find_parts(&work, &mut parts);
    assert!(parts.is_empty(), "còn file .part: {parts:?}");

    // offset: srt copy +1s; srt CP1258 (chuyển mã) -0.5s → cue đầu thành âm bị bỏ, video không bị dời;
    // sup cue ở 0.5s phải giữ nguyên 0.5s (ffmpeg mặc định kéo input về 0).
    let cp = work.join("cp.srt");
    fs::write(&cp, b"1\n00:00:00,100 --> 00:00:00,300\n\xf0\xe2u\n\n2\n00:00:00,600 --> 00:00:00,900\nch\xe0o\n\n").unwrap();
    let sup_file = work.join("x.sup");
    fs::write(&sup_file, sup(0.5, 2.0)).unwrap();
    let track = |path: PathBuf, lang: Option<&str>, charenc, offset_ms| SubTrack { path, lang: lang.map(Into::into), charenc, offset_ms };
    let oj = Job {
        video: ep01.clone(),
        subs: vec![
            track(sub.join("ep01.vi.srt"), Some("vie"), None, 1000),
            track(cp.clone(), None, Some("CP1258"), -500),
            track(sup_file.clone(), None, None, 0),
        ],
        enabled: true,
    };
    let oo = Options { out_dir: Some(work.join("off")), ..Options::default() };
    let st = run_all(&tools, std::slice::from_ref(&oj), &oo, false);
    let dst = output_path(&ep01, &oo);
    assert_eq!(st[0], Some(Status::Done(dst.clone())), "offset job");
    let s0 = extract_srt(&tools, &dst, 0);
    assert!(s0.contains("00:00:01,000 --> 00:00:01,900") && s0.contains("xin chào"), "s:0 phải dời +1s: {s0:?}");
    let s1 = extract_srt(&tools, &dst, 1);
    assert!(s1.contains("00:00:00,100 --> 00:00:00,400") && s1.contains("chào") && !s1.contains("đâu"), "s:1 phải dời -0.5s, bỏ cue âm: {s1:?}");
    let pk = ffprobe_csv(&tools, &dst, &["-select_streams", "s:2", "-show_entries", "packet=pts_time"]);
    assert!(pk.starts_with("packet,0.500000"), "sup phải giữ 0.5s: {pk:?}");
    let start = ffprobe_csv(&tools, &dst, &["-show_entries", "format=start_time"]);
    assert_eq!(start.trim(), "format,0.000000", "file không được bị dời");
    let _ = fs::remove_dir_all(&work);
}

fn extract_srt(tools: &Tools, file: &Path, k: usize) -> String {
    let out = Command::new(&tools.ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-map", &format!("0:s:{k}"), "-f", "srt", "-"])
        .output()
        .expect("ffmpeg trích srt");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn ffprobe_csv(tools: &Tools, file: &Path, args: &[&str]) -> String {
    let out = Command::new(&tools.ffprobe).args(["-v", "error", "-of", "csv"]).args(args).arg(file).output().expect("chạy ffprobe");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// PGS (.sup) tối giản: ô trắng 200x40 tại (60,180) trên khung 320x240, hiện từ `a` đến `b` giây.
fn sup(a: f64, b: f64) -> Vec<u8> {
    let mut o = Vec::new();
    let mut seg = |t: u8, pts: f64, d: &[u8]| {
        o.extend(b"PG");
        o.extend(((pts * 90000.0) as u32).to_be_bytes());
        o.extend(0u32.to_be_bytes());
        o.push(t);
        o.extend((d.len() as u16).to_be_bytes());
        o.extend(d);
    };
    let wds = [1, 0, 0, 60, 0, 180, 0, 200, 0, 40];
    let rle = [0, 0xC0, 200, 1, 0, 0].repeat(40); // mỗi dòng: 200 px màu 1, hết dòng
    let mut ods = vec![0, 0, 0, 0xC0];
    ods.extend(&((rle.len() + 4) as u32).to_be_bytes()[1..]);
    ods.extend([0, 200, 0, 40]);
    ods.extend(&rle);
    seg(0x16, a, &[1, 64, 0, 240, 0x10, 0, 0, 0x80, 0, 0, 1, 0, 0, 0, 0, 0, 60, 0, 180]); // PCS: bắt đầu, 1 object
    seg(0x17, a, &wds);
    seg(0x14, a, &[0, 0, 1, 235, 128, 128, 255]); // màu 1 = trắng đặc
    seg(0x15, a, &ods);
    seg(0x80, a, &[]);
    seg(0x16, b, &[1, 64, 0, 240, 0x10, 0, 1, 0, 0, 0, 0]); // PCS rỗng = xoá
    seg(0x17, b, &wds);
    seg(0x80, b, &[]);
    o
}

#[test]
fn preview() {
    let tools = match Tools::locate() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("bỏ qua preview: {e}");
            return;
        }
    };
    let work = std::env::temp_dir().join(format!("subadd-prev-{}", std::process::id()));
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).unwrap();
    // Tên có dấu + khoảng trắng: filtergraph không được thấy đường dẫn này.
    let video = work.join("phim việt.mp4");
    let out = Command::new(&tools.ffmpeg)
        .args(["-y", "-v", "error", "-f", "lavfi", "-i", "testsrc=d=3:s=320x240:r=10", "-c:v", "mpeg4"])
        .arg(&video)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!((duration(&tools, &video).unwrap() - 3.0).abs() < 0.2);
    let srt_file = work.join("sub việt.srt");
    fs::write(&srt_file, b"1\n00:00:00,500 --> 00:00:02,000\nXIN CH\xc0O\n\n").unwrap();
    let sup_file = work.join("x.sup");
    fs::write(&sup_file, sup(0.5, 2.0)).unwrap();
    let t = |path: &Path, charenc, offset_ms| SubTrack { path: path.to_path_buf(), lang: None, charenc, offset_ms };

    let shot = |sub: Option<&SubTrack>, at: f64| {
        let t0 = std::time::Instant::now();
        let png = preview_frame(&tools, &video, sub, at, 160).unwrap_or_else(|e| panic!("preview {sub:?} @{at}: {e}"));
        eprintln!("preview {:?} @{at}: {:?}", sub.map(|s| &s.path), t0.elapsed());
        assert!(png.starts_with(b"\x89PNG"), "không phải PNG");
        let w = u32::from_be_bytes(png[16..20].try_into().unwrap());
        assert_eq!(w, 160, "rộng");
        png
    };
    let plain = shot(None, 1.0);
    let srt = t(&srt_file, Some("CP1258"), 0);
    assert_ne!(shot(Some(&srt), 1.0), plain, "srt phải được vẽ");
    assert_eq!(shot(Some(&t(&srt_file, Some("CP1258"), 5000)), 1.0), plain, "offset +5s: cue rời khỏi t=1");
    let sup = t(&sup_file, None, 0);
    let with_sup = shot(Some(&sup), 1.0);
    assert_ne!(with_sup, plain, "sup phải được overlay");
    assert_ne!(shot(Some(&t(&sup_file, None, -1000)), 0.4), shot(Some(&sup), 0.4), "offset -1s: t=0.4 ↔ sub 1.4");
    shot(Some(&srt), 99.0); // quá cuối → kẹp
    let _ = fs::remove_dir_all(&work);
}
