//! Tìm ffmpeg/ffprobe, dựng lệnh, chạy job với tiến độ + huỷ.
use crate::{Job, SubTrack, lang_info, tr};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::{env, fs, thread};

#[derive(Debug, Clone)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Tools {
    /// Thư mục exe, rồi bản tự tải (`tools_dir`), rồi PATH. Err là thông báo theo ngôn ngữ giao diện.
    pub fn locate() -> Result<Tools, String> {
        let exe_dir = env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
        let path: Vec<PathBuf> = env::var_os("PATH").map(|p| env::split_paths(&p).collect()).unwrap_or_default();
        let dirs: Vec<PathBuf> = exe_dir.into_iter().chain(tools_dir()).chain(path).collect();
        let find = |name: &str| {
            dirs.iter().map(|d| d.join(format!("{name}{}", env::consts::EXE_SUFFIX))).find(|p| p.is_file())
        };
        match (find("ffmpeg"), find("ffprobe")) {
            (Some(ffmpeg), Some(ffprobe)) => Ok(Tools { ffmpeg, ffprobe }),
            _ => Err(tr(
                "Chưa có ffmpeg. Bấm Tải ffmpeg, hoặc đặt ffmpeg.exe và ffprobe.exe cạnh SubAdd.",
                "ffmpeg is missing. Click Get ffmpeg, or put ffmpeg.exe and ffprobe.exe next to SubAdd.",
            )
            .into()),
        }
    }
}

/// Nơi SubAdd tự tải ffmpeg về: %LOCALAPPDATA%\SubAdd\ffmpeg.
pub fn tools_dir() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("SubAdd").join("ffmpeg"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Existing {
    #[default]
    Skip,
    Overwrite,
}

#[derive(Debug, Clone)]
pub struct Options {
    pub lang: String,
    pub out_dir: Option<PathBuf>,
    pub existing: Existing,
    pub set_default: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { lang: "vie".into(), out_dir: None, existing: Existing::Skip, set_default: true }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Pending,
    Running(f32),
    Done(PathBuf),
    Skipped(String),
    Failed(String),
    Cancelled,
}

/// out_dir hoặc <thư mục video>\subbed, + <stem video>.mkv
pub fn output_path(video: &Path, opts: &Options) -> PathBuf {
    let dir = opts.out_dir.clone().unwrap_or_else(|| video.parent().unwrap_or(Path::new(".")).join("subbed"));
    // Không dùng with_extension: stem "Show.S01E01" sẽ mất ".S01E01".
    let mut name = video.file_stem().unwrap_or_default().to_os_string();
    name.push(".mkv");
    dir.join(name)
}

/// Chạy tuần tự, chặn luồng. Gọi on(chỉ_số_job, status). Job tắt không có sự kiện.
/// Kiểm tra `cancel` giữa các job và trên mỗi dòng tiến độ.
pub fn run(tools: &Tools, jobs: &[Job], opts: &Options, cancel: &AtomicBool, mut on: impl FnMut(usize, Status)) {
    // ponytail: tuần tự có chủ ý — stream copy bị giới hạn bởi ổ đĩa, chạy song song chỉ làm chậm thêm.
    for (i, job) in jobs.iter().enumerate().filter(|(_, j)| j.enabled) {
        let st = mux(tools, job, opts, cancel, &mut |s| on(i, s));
        on(i, st);
    }
}

/// Xử lý một job, trả trạng thái cuối; `progress` nhận các Running(..).
fn mux(tools: &Tools, job: &Job, opts: &Options, cancel: &AtomicBool, progress: &mut dyn FnMut(Status)) -> Status {
    if cancel.load(Ordering::Relaxed) {
        return Status::Cancelled;
    }
    if job.subs.is_empty() {
        return Status::Skipped(tr("Không có sub", "No subtitles").into());
    }
    let dst = output_path(&job.video, opts);
    let canon = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    if canon(&dst) == canon(&job.video) {
        return Status::Failed(tr("File ra trùng file gốc", "Output would overwrite the source").into());
    }
    if dst.exists() && opts.existing == Existing::Skip {
        return Status::Skipped(tr("Đã có file ra", "Output already exists").into());
    }
    if let Some(dir) = dst.parent()
        && let Err(e) = fs::create_dir_all(dir)
    {
        return Status::Failed(format!("{} {e}", tr("Không tạo được thư mục ra:", "Cannot create output folder:")));
    }
    let probe = match probe(tools, &job.video) {
        Ok(p) => p,
        Err(e) => return Status::Failed(e),
    };
    progress(Status::Running(0.0));

    // Sub chuyển mã + offset âm: -copypriorss chỉ bỏ cue âm khi stream copy → chuyển trước ra file UTF-8 copy được.
    let mut job = job.clone();
    let _tmp_dir = if job.subs.iter().any(|s| s.offset_ms < 0 && new_codec(s).is_some()) {
        let dir = match TempDir::new() {
            Ok(d) => d,
            Err(e) => return Status::Failed(format!("{} {e}", tr("Không tạo được thư mục tạm:", "Cannot create temp folder:"))),
        };
        for (k, s) in job.subs.iter_mut().enumerate() {
            let Some(c) = new_codec(s).filter(|_| s.offset_ms < 0) else { continue };
            let conv = dir.0.join(format!("{k}.{c}"));
            let mut cmd = command(&tools.ffmpeg);
            cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y"]);
            if let Some(enc) = s.charenc {
                cmd.args(["-sub_charenc", enc]);
            }
            let out = cmd.arg("-i").arg(&s.path).args(["-map", "0:s:0", "-c:s", c]).arg(&conv).stdin(Stdio::null()).output();
            match out {
                Ok(o) if o.status.success() => (s.path, s.charenc) = (conv, None),
                Ok(o) => return Status::Failed(tail(&String::from_utf8_lossy(&o.stderr), 300)),
                Err(e) => return Status::Failed(format!("{} {e}", tr("Không chạy được ffmpeg:", "Cannot run ffmpeg:"))),
            }
        }
        Some(dir)
    } else {
        None
    };

    let tmp = dst.with_extension("mkv.part");
    let spawned = command(&tools.ffmpeg)
        .args(ffmpeg_args(&job, &probe, opts, &tmp))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => return Status::Failed(format!("{} {e}", tr("Không chạy được ffmpeg:", "Cannot run ffmpeg:"))),
    };
    // Đọc stderr ở luồng riêng để pipe đầy không làm ffmpeg treo.
    let mut stderr = child.stderr.take().expect("stderr piped");
    let err_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf);
        buf
    });

    let mut last = 0.0;
    for line in BufReader::new(child.stdout.take().expect("stdout piped")).lines().map_while(Result::ok) {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = err_reader.join();
            let _ = fs::remove_file(&tmp);
            return Status::Cancelled;
        }
        if let Some(f) = parse_progress(&line, probe.duration)
            && f - last >= 0.01
        {
            last = f;
            progress(Status::Running(f));
        }
    }
    let ok = child.wait().is_ok_and(|s| s.success());
    let err = String::from_utf8_lossy(&err_reader.join().unwrap_or_default()).into_owned();
    if ok {
        match fs::rename(&tmp, &dst) {
            Ok(()) => Status::Done(dst),
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                Status::Failed(format!("{} {e}", tr("Không đổi tên được file tạm:", "Cannot rename temp file:")))
            }
        }
    } else {
        let _ = fs::remove_file(&tmp);
        let tail = tail(&err, 300);
        Status::Failed(if tail.is_empty() { tr("ffmpeg báo lỗi", "ffmpeg failed").into() } else { tail })
    }
}

/// Command không bật cửa sổ console trên Windows.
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

/// Thư mục tạm riêng mỗi lần gọi, tự xoá khi drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> std::io::Result<TempDir> {
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = env::temp_dir().join(format!("subadd-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d)?;
        Ok(TempDir(d))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// ~n ký tự cuối, đã trim.
fn tail(s: &str, n: usize) -> String {
    let s = s.trim();
    let skip = s.chars().count().saturating_sub(n);
    s.chars().skip(skip).collect::<String>().trim().to_string()
}

#[derive(Debug, Default, PartialEq)]
struct Probe {
    duration: Option<f64>,
    /// (chỉ số stream, codec_name) của các stream phụ đề.
    subs: Vec<(u32, String)>,
}

fn probe(tools: &Tools, video: &Path) -> Result<Probe, String> {
    let out = command(&tools.ffprobe)
        .args(["-v", "error", "-show_entries", "format=duration:stream=index,codec_type,codec_name", "-of", "default"])
        .arg(video)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{} {e}", tr("Không chạy được ffprobe:", "Cannot run ffprobe:")))?;
    if !out.status.success() {
        return Err(format!("{} {}", tr("ffprobe lỗi:", "ffprobe failed:"), tail(&String::from_utf8_lossy(&out.stderr), 300)));
    }
    Ok(parse_probe(&String::from_utf8_lossy(&out.stdout)))
}

fn parse_probe(out: &str) -> Probe {
    let mut p = Probe::default();
    let (mut index, mut codec, mut kind) = (None, String::new(), String::new());
    for line in out.lines().map(str::trim) {
        match line.split_once('=') {
            Some(("index", v)) => index = v.parse().ok(),
            Some(("codec_name", v)) => codec = v.to_string(),
            Some(("codec_type", v)) => kind = v.to_string(),
            Some(("duration", v)) => p.duration = v.parse().ok(),
            _ if line == "[/STREAM]" => {
                if let (Some(i), "subtitle") = (index.take(), kind.as_str()) {
                    p.subs.push((i, std::mem::take(&mut codec)));
                }
                (codec, kind) = (String::new(), String::new());
            }
            _ => {}
        }
    }
    p
}

fn ext(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Codec ra cho sub mới: None = copy. Sub có charenc phải giải mã lại (copy giữ nguyên byte CP1258 → lỗi font).
fn new_codec(t: &SubTrack) -> Option<&'static str> {
    match (crate::scan::sub_ext(&t.path).as_str(), t.charenc.is_some()) {
        ("vtt" | "sub", _) | ("srt", true) => Some("srt"),
        ("ass" | "ssa", true) => Some("ass"),
        _ => None,
    }
}

/// Sub cũ: Some(None) = copy, Some(Some(c)) = chuyển sang c, None = bỏ (mkv không chứa được).
fn old_codec(codec: &str) -> Option<Option<&'static str>> {
    match codec {
        "subrip" | "ass" | "ssa" | "webvtt" | "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle" => Some(None),
        "mov_text" | "text" | "microdvd" | "subviewer" | "sami" => Some(Some("srt")),
        _ => None,
    }
}

fn ffmpeg_args(job: &Job, probe: &Probe, opts: &Options, tmp: &Path) -> Vec<OsString> {
    let mut a: Vec<OsString> = Vec::new();
    macro_rules! push { ($($x:expr),* $(,)?) => { $(a.push(OsString::from($x));)* } }

    // Sub đúng ngôn ngữ chọn (hoặc chưa rõ) lên đầu → thành s:0 (mặc định).
    let mut subs: Vec<&SubTrack> = job.subs.iter().collect();
    subs.sort_by_key(|s| s.lang.as_deref().is_some_and(|l| l != opts.lang));
    let old: Vec<(u32, Option<&str>)> =
        probe.subs.iter().filter_map(|(i, c)| old_codec(c).map(|c| (*i, c))).collect();

    push!("-hide_banner", "-nostdin", "-loglevel", "error", "-nostats", "-progress", "pipe:1", "-y");
    // Container cũ hay thiếu pts → mkv báo lỗi timestamp.
    if ["avi", "divx", "mpg", "mpeg", "mpe", "vob"].contains(&ext(&job.video).as_str()) {
        push!("-fflags", "+genpts");
    }
    push!("-i", &job.video);
    for s in &subs {
        if let Some(enc) = s.charenc {
            push!("-sub_charenc", enc);
        }
        // seek_timestamp: ffmpeg mặc định dời input về 0 theo gói đầu → sup/idx có cue đầu ở 1:30 sẽ bị kéo về 0.
        push!("-seek_timestamp", "1");
        if s.offset_ms != 0 {
            push!("-itsoffset", secs(s.offset_ms));
        }
        push!("-i", &s.path);
    }
    // 0:V = video trừ ảnh bìa (attached_pic): stream ảnh bìa chỉ có 1 khung, ffmpeg tưởng nó luôn đi chậm nhất nên chỉ
    // đọc file video, file sub ngoài bị đọc trễ → cue dồn về cuối file, PotPlayer… chỉ thấy cue đầu. Ảnh bìa bị bỏ.
    push!("-map", "0:V?", "-map", "0:a?");
    for k in 1..=subs.len() {
        push!("-map", format!("{k}:0"));
    }
    for (i, _) in &old {
        push!("-map", format!("0:{i}"));
    }
    push!("-map", "0:t?", "-c", "copy");
    let codecs = subs.iter().map(|s| new_codec(s)).chain(old.iter().map(|(_, c)| *c));
    for (k, c) in codecs.enumerate() {
        if let Some(c) = c {
            push!(format!("-c:s:{k}"), c);
        }
    }
    // Offset âm: cue bắt đầu trước 0 bị bỏ (nếu không, mkv dời CẢ file cho khỏi âm). Chỉ tác dụng với stream copy —
    // sub cần chuyển mã đã được mux() chuyển trước thành file copy được.
    for (k, _) in subs.iter().enumerate().filter(|(_, s)| s.offset_ms < 0) {
        push!(format!("-copypriorss:s:{k}"), "0");
    }
    if opts.set_default {
        push!("-disposition:s", "0", "-disposition:s:0", "default");
    }
    // Sub chưa rõ ngôn ngữ coi là ngôn ngữ đã chọn (như khi sắp xếp ở trên), không để track "und".
    for (k, s) in subs.iter().enumerate() {
        let lang = s.lang.as_deref().unwrap_or(&opts.lang);
        push!(format!("-metadata:s:s:{k}"), format!("language={lang}"));
        if let Some((_, title)) = lang_info(lang) {
            push!(format!("-metadata:s:s:{k}"), format!("title={title}"));
        }
    }
    push!("-max_muxing_queue_size", "4096", "-f", "matroska", tmp);
    a
}

/// ms → giây cho ffmpeg, "-2.000".
fn secs(ms: i64) -> String {
    format!("{:.3}", ms as f64 / 1000.0)
}

/// `out_time_us=` (hoặc `out_time_ms=`, ffmpeg cũng ghi µs) → tỉ lệ 0..=1.
fn parse_progress(line: &str, duration: Option<f64>) -> Option<f32> {
    let v = line.strip_prefix("out_time_us=").or_else(|| line.strip_prefix("out_time_ms="))?;
    let us: f64 = v.trim().parse().ok()?;
    let d = duration.filter(|d| *d > 0.0)?;
    Some((us / 1e6 / d).clamp(0.0, 1.0) as f32)
}

// ---- Xem nhanh ----

/// Thời lượng video (giây), None nếu không đọc được.
pub fn duration(tools: &Tools, video: &Path) -> Option<f64> {
    probe(tools, video).ok()?.duration
}

/// Ảnh PNG một khung hình tại `at` giây (thời gian video) có in sub `sub` (đã áp sub.offset_ms), rộng tối đa `max_width`.
/// sub None = chỉ khung hình. Sub dạng ảnh (sup/idx) dùng overlay.
pub fn preview_frame(tools: &Tools, video: &Path, sub: Option<&SubTrack>, at: f64, max_width: u32) -> Result<Vec<u8>, String> {
    let png = render(tools, video, sub, at.max(0.0), max_width)?;
    if !png.is_empty() {
        return Ok(png);
    }
    // -ss quá cuối → ffmpeg chạy xong mà không ra khung nào: kẹp về duration−0.5s (chỉ tốn ffprobe khi cần).
    let png = match duration(tools, video) {
        Some(d) if at > d - 0.5 => render(tools, video, sub, (d - 0.5).max(0.0), max_width)?,
        _ => png,
    };
    if png.is_empty() { Err(tr("Không lấy được khung hình", "No frame decoded").into()) } else { Ok(png) }
}

fn render(tools: &Tools, video: &Path, sub: Option<&SubTrack>, at: f64, max_width: u32) -> Result<Vec<u8>, String> {
    let fail = |e: String| format!("{} {e}", tr("Không tạo được ảnh xem trước:", "Cannot render preview:"));
    // Sub chữ: chép vào thư mục tạm, ffmpeg chạy tại đó và gọi file bằng tên tương đối.
    let dir = match sub.filter(|s| is_text(&s.path)) {
        Some(s) => {
            let d = TempDir::new().map_err(|e| fail(e.to_string()))?;
            fs::copy(&s.path, d.0.join(text_name(&s.path))).map_err(|e| fail(e.to_string()))?;
            Some(d)
        }
        None => None,
    };
    let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let sub = sub.map(|s| SubTrack { path: abs(&s.path), ..s.clone() });
    let mut cmd = command(&tools.ffmpeg);
    cmd.args(preview_args(&abs(video), sub.as_ref(), at, max_width)).stdin(Stdio::null());
    if let Some(d) = &dir {
        cmd.current_dir(&d.0);
    }
    let out = cmd.output().map_err(|e| fail(e.to_string()))?;
    if !out.status.success() {
        return Err(fail(tail(&String::from_utf8_lossy(&out.stderr), 300)));
    }
    Ok(out.stdout)
}

/// Sub dạng chữ (libass vẽ được); còn lại (sup, idx) là ảnh.
fn is_text(p: &Path) -> bool {
    matches!(crate::scan::sub_ext(p).as_str(), "srt" | "ass" | "ssa" | "vtt" | "sub")
}

/// Tên ASCII tương đối của sub chữ trong thư mục tạm — tránh escape đường dẫn Windows trong filtergraph.
fn text_name(p: &Path) -> String {
    format!("s.{}", crate::scan::sub_ext(p))
}

fn preview_args(video: &Path, sub: Option<&SubTrack>, at: f64, max_width: u32) -> Vec<OsString> {
    let mut a: Vec<OsString> = Vec::new();
    macro_rules! push { ($($x:expr),* $(,)?) => { $(a.push(OsString::from($x));)* } }
    // -ss trước -i: seek nhanh; khung ra có PTS ≈ 0 ứng với thời gian video `at` (đã chuẩn hoá về 0 như khi mux).
    push!("-hide_banner", "-nostdin", "-loglevel", "error", "-ss", format!("{at:.3}"), "-i", video);
    // Không phóng to, giữ tỉ lệ hiển thị (cả video pixel không vuông như DVD).
    let scale = format!("scale='min(iw*sar,{})':'ow/dar',setsar=1", max_width.max(1));
    // PTS khung + shift = thời gian tính theo sub.
    let shift = at - sub.map_or(0, |s| s.offset_ms) as f64 / 1000.0;
    match sub {
        None => {
            push!("-map", "0:v:0", "-vf", scale);
        }
        Some(s) if is_text(&s.path) => {
            let enc = s.charenc.map(|e| format!(":charenc={e}")).unwrap_or_default();
            let vf = format!(
                "setpts=PTS+({shift:.3})/TB,subtitles=f={}{enc},setpts=PTS-({shift:.3})/TB,{scale}",
                text_name(&s.path)
            );
            push!("-map", "0:v:0", "-vf", vf);
        }
        Some(s) => {
            push!("-seek_timestamp", "1", "-itsoffset", format!("{:.3}", -shift), "-i", &s.path);
            push!("-filter_complex", format!("[1:s][0:v:0]scale2ref[s][v];[v][s]overlay=eof_action=pass,{scale}"));
        }
    }
    push!("-frames:v", "1", "-f", "image2pipe", "-c:v", "png", "-");
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(path: &str, lang: Option<&str>, charenc: Option<&'static str>) -> SubTrack {
        SubTrack { path: path.into(), lang: lang.map(Into::into), charenc, offset_ms: 0 }
    }

    fn args(video: &str, subs: Vec<SubTrack>, old: &[(u32, &str)], opts: &Options) -> String {
        let job = Job { video: video.into(), subs, enabled: true };
        let probe = Probe { duration: Some(1.0), subs: old.iter().map(|(i, c)| (*i, c.to_string())).collect() };
        let a = ffmpeg_args(&job, &probe, opts, Path::new("t.part"));
        a.iter().map(|s| s.to_string_lossy()).collect::<Vec<_>>().join(" ")
    }

    const HEAD: &str = "-hide_banner -nostdin -loglevel error -nostats -progress pipe:1 -y";
    const TAIL: &str = "-max_muxing_queue_size 4096 -f matroska t.part";

    fn vie_meta(k: usize) -> String {
        let title = lang_info("vie").unwrap().1;
        format!("-metadata:s:s:{k} language=vie -metadata:s:s:{k} title={title}")
    }

    #[test]
    fn mkv_old_ass_new_vie_srt() {
        let a = args("v.mkv", vec![track("v.vi.srt", Some("vie"), None)], &[(2, "ass")], &Options::default());
        let want = format!(
            "{HEAD} -i v.mkv -seek_timestamp 1 -i v.vi.srt -map 0:V? -map 0:a? -map 1:0 -map 0:2 -map 0:t? -c copy \
             -disposition:s 0 -disposition:s:0 default {} {TAIL}",
            vie_meta(0)
        );
        assert_eq!(a, want);
    }

    #[test]
    fn mp4_mov_text_becomes_srt_and_unknown_dropped() {
        let a = args("v.mp4", vec![track("v.srt", None, None)], &[(2, "mov_text"), (3, "dvb_teletext")], &Options::default());
        let want = format!(
            "{HEAD} -i v.mp4 -seek_timestamp 1 -i v.srt -map 0:V? -map 0:a? -map 1:0 -map 0:2 -map 0:t? -c copy -c:s:1 srt \
             -disposition:s 0 -disposition:s:0 default {} {TAIL}",
            vie_meta(0) // sub chưa rõ ngôn ngữ → ngôn ngữ đã chọn
        );
        assert_eq!(a, want);
    }

    #[test]
    fn avi_genpts_before_first_input() {
        let a = args("v.AVI", vec![track("v.srt", None, None)], &[], &Options::default());
        assert!(a.starts_with(&format!("{HEAD} -fflags +genpts -i v.AVI ")), "{a}");
    }

    #[test]
    fn charenc_before_its_input_and_transcoded() {
        let subs = vec![track("v.ass", None, None), track("v.srt", None, Some("CP1258"))];
        let a = args("v.mkv", subs, &[], &Options::default());
        assert!(a.contains("-i v.ass -sub_charenc CP1258 -seek_timestamp 1 -i v.srt "), "{a}");
        assert!(a.contains("-c copy -c:s:1 srt "), "{a}");
        let a = args("v.mkv", vec![track("v.ass", None, Some("CP1258"))], &[], &Options::default());
        assert!(a.contains("-c copy -c:s:0 ass "), "{a}");
    }

    #[test]
    fn offsets_shift_input_and_drop_negative_cues() {
        let mut v = track("v.vi.srt", Some("vie"), None);
        v.offset_ms = 1500;
        let mut e = track("v.en.srt", Some("eng"), None);
        e.offset_ms = -2000;
        let a = args("v.mkv", vec![v, e], &[], &Options::default());
        let want = format!(
            "{HEAD} -i v.mkv -seek_timestamp 1 -itsoffset 1.500 -i v.vi.srt -seek_timestamp 1 -itsoffset -2.000 -i v.en.srt \
             -map 0:V? -map 0:a? -map 1:0 -map 2:0 -map 0:t? -c copy -copypriorss:s:1 0 \
             -disposition:s 0 -disposition:s:0 default {} -metadata:s:s:1 language=eng -metadata:s:s:1 title={} {TAIL}",
            vie_meta(0),
            lang_info("eng").unwrap().1
        );
        assert_eq!(a, want);
    }

    #[test]
    fn preview_arg_building() {
        let s = |v: Vec<OsString>| v.iter().map(|s| s.to_string_lossy()).collect::<Vec<_>>().join(" ");
        let head = "-hide_banner -nostdin -loglevel error -ss 5.000 -i v.mkv";
        let scale = "scale='min(iw*sar,640)':'ow/dar',setsar=1";
        let end = "-frames:v 1 -f image2pipe -c:v png -";
        assert_eq!(s(preview_args(Path::new("v.mkv"), None, 5.0, 640)), format!("{head} -map 0:v:0 -vf {scale} {end}"));

        let mut t = track("D:/x/Phim Việt.SRT", None, Some("CP1258"));
        t.offset_ms = 1500; // khung 5s ↔ sub 3.5s
        assert_eq!(
            s(preview_args(Path::new("v.mkv"), Some(&t), 5.0, 640)),
            format!("{head} -map 0:v:0 -vf setpts=PTS+(3.500)/TB,subtitles=f=s.srt:charenc=CP1258,setpts=PTS-(3.500)/TB,{scale} {end}")
        );

        let mut t = track("x.sup", None, None);
        t.offset_ms = -2000; // khung 5s ↔ sub 7s → sub dời -7s
        assert_eq!(
            s(preview_args(Path::new("v.mkv"), Some(&t), 5.0, 640)),
            format!("{head} -seek_timestamp 1 -itsoffset -7.000 -i x.sup -filter_complex [1:s][0:v:0]scale2ref[s][v];[v][s]overlay=eof_action=pass,{scale} {end}")
        );
        assert!(!is_text(Path::new("a.idx")) && is_text(Path::new("a.sub")));
    }

    #[test]
    fn no_default_means_no_disposition() {
        let opts = Options { set_default: false, ..Options::default() };
        let a = args("v.mkv", vec![track("v.srt", None, None)], &[], &opts);
        assert!(!a.contains("-disposition"), "{a}");
    }

    #[test]
    fn chosen_lang_first() {
        let subs = vec![track("e.srt", Some("eng"), None), track("v.srt", Some("vie"), None)];
        let a = args("v.mkv", subs, &[], &Options::default());
        assert!(a.contains("-i v.mkv -seek_timestamp 1 -i v.srt -seek_timestamp 1 -i e.srt "), "{a}");
        assert!(a.contains("-metadata:s:s:0 language=vie ") && a.contains("-metadata:s:s:1 language=eng "), "{a}");
    }

    #[test]
    fn vtt_and_microdvd_become_srt() {
        let a = args("v.mkv", vec![track("v.vtt", None, None), track("v.sub", None, None)], &[], &Options::default());
        assert!(a.contains("-c copy -c:s:0 srt -c:s:1 srt "), "{a}");
    }

    #[test]
    fn probe_parsing() {
        let out = "[STREAM]\nindex=0\ncodec_name=h264\ncodec_type=video\n[/STREAM]\n\
                   [STREAM]\nindex=1\ncodec_name=aac\ncodec_type=audio\n[/STREAM]\n\
                   [STREAM]\nindex=2\ncodec_name=ass\ncodec_type=subtitle\n[/STREAM]\n\
                   [STREAM]\nindex=3\ncodec_name=unknown\ncodec_type=data\n[/STREAM]\n\
                   [STREAM]\nindex=4\ncodec_name=mov_text\ncodec_type=subtitle\n[/STREAM]\n\
                   [FORMAT]\nduration=1420.512000\n[/FORMAT]\n";
        let p = parse_probe(out);
        assert_eq!(p.duration, Some(1420.512));
        assert_eq!(p.subs, vec![(2, "ass".to_string()), (4, "mov_text".to_string())]);
        assert_eq!(parse_probe("[FORMAT]\r\nduration=N/A\r\n[/FORMAT]\r\n").duration, None);
    }

    #[test]
    fn progress_parsing() {
        assert_eq!(parse_progress("out_time_us=5000000", Some(10.0)), Some(0.5));
        assert_eq!(parse_progress("out_time_ms=2500000", Some(10.0)), Some(0.25));
        assert_eq!(parse_progress("out_time_us=99000000", Some(10.0)), Some(1.0));
        assert_eq!(parse_progress("out_time_us=-500", Some(10.0)), Some(0.0));
        assert_eq!(parse_progress("out_time_us=N/A", Some(10.0)), None);
        assert_eq!(parse_progress("out_time_us=5000000", None), None);
        assert_eq!(parse_progress("progress=continue", Some(10.0)), None);
    }

    #[test]
    fn output_paths() {
        let v = Path::new("D:/phim/Show.S01E01.mp4");
        assert_eq!(output_path(v, &Options::default()), Path::new("D:/phim/subbed/Show.S01E01.mkv"));
        let opts = Options { out_dir: Some("E:/ra".into()), ..Options::default() };
        assert_eq!(output_path(v, &opts), Path::new("E:/ra/Show.S01E01.mkv"));
    }

    /// Chạy thật với ffmpeg trên PATH: `cargo test --lib -- --ignored smoke`
    #[test]
    #[ignore]
    fn smoke() {
        let tools = Tools::locate().unwrap();
        let dir = env::temp_dir().join("subadd_smoke");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // mkv có ảnh bìa đính kèm (ffmpeg đọc thành stream video attached_pic) như các bản rip phim.
        let cover = dir.join("cover.png");
        let ok = Command::new(&tools.ffmpeg).args(["-v", "error", "-f", "lavfi", "-i", "color=red:s=32x32", "-frames:v", "1"]).arg(&cover).status().unwrap();
        assert!(ok.success());
        let video = dir.join("x.mkv");
        let ok = Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=d=20:s=64x48:r=10", "-f", "lavfi", "-i", "sine=d=20"])
            .args(["-c:v", "mpeg4", "-c:a", "aac", "-attach"])
            .arg(&cover)
            .args(["-metadata:s:t", "mimetype=image/png"])
            .arg(&video)
            .status()
            .unwrap();
        assert!(ok.success());
        // "Tiếng Việt" bằng CP1258 (ê + dấu tổ hợp): ế = EA EC, ệ = EA F2
        let mut srt = b"1\n00:00:00,000 --> 00:00:01,000\nTi\xea\xecng Vi\xea\xf2t\n".to_vec();
        srt.extend_from_slice(b"\n2\n00:00:02,000 --> 00:00:03,000\nhello\n");
        fs::write(dir.join("x.vi.srt"), &srt).unwrap();
        // Sub UTF-8 đi đường stream copy (sub CP1258 ở trên thì chuyển mã).
        fs::write(dir.join("x.en.srt"), "1\n00:00:00,000 --> 00:00:01,000\nhi\n\n2\n00:00:02,000 --> 00:00:03,000\nhello\n").unwrap();
        let job = Job {
            video: video.clone(),
            subs: vec![
                track(dir.join("x.vi.srt").to_str().unwrap(), Some("vie"), Some("CP1258")),
                track(dir.join("x.en.srt").to_str().unwrap(), Some("eng"), None),
            ],
            enabled: true,
        };
        let opts = Options::default();
        let mut events = Vec::new();
        run(&tools, std::slice::from_ref(&job), &opts, &AtomicBool::new(false), |_, s| events.push(s));
        let dst = output_path(&video, &opts);
        assert_eq!(events.last(), Some(&Status::Done(dst.clone())), "{events:?}");
        assert!(events.iter().any(|s| matches!(s, Status::Running(f) if *f > 0.5)), "{events:?}");
        assert!(!dst.with_extension("mkv.part").exists());
        let p = probe(&tools, &dst).unwrap();
        assert_eq!(p.subs, vec![(2, "subrip".to_string()), (3, "subrip".to_string())]);
        let txt = Command::new(&tools.ffmpeg).args(["-v", "error", "-i"]).arg(&dst).args(["-map", "0:s:0", "-f", "srt", "-"]).output().unwrap();
        assert!(String::from_utf8_lossy(&txt.stdout).contains("Tiếng Việt"), "{}", String::from_utf8_lossy(&txt.stdout));
        // Cue lúc 2s (của 20s) phải nằm gần đầu file, không bị dồn về sau: player đọc tuần tự sẽ chỉ thấy cue đầu.
        let size = fs::metadata(&dst).unwrap().len();
        for s in ["s:0", "s:1"] {
            let out = Command::new(&tools.ffprobe)
                .args(["-v", "error", "-select_streams", s, "-show_entries", "packet=pos", "-of", "csv=p=0"])
                .arg(&dst)
                .output()
                .unwrap();
            let pos: Vec<u64> = String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.trim().parse().ok()).collect();
            assert!(pos.len() == 2 && pos[1] < size / 4, "{s}: packets at {pos:?} of {size} bytes");
        }

        // Đã có file ra → Skip
        events.clear();
        run(&tools, std::slice::from_ref(&job), &opts, &AtomicBool::new(false), |_, s| events.push(s));
        assert_eq!(events, vec![Status::Skipped("Đã có file ra".into())]);

        // Huỷ giữa chừng → không còn .part
        let opts = Options { existing: Existing::Overwrite, out_dir: Some(dir.join("c")), ..Options::default() };
        let cancel = AtomicBool::new(false);
        events.clear();
        run(&tools, std::slice::from_ref(&job), &opts, &cancel, |_, s| {
            if matches!(s, Status::Running(_)) {
                cancel.store(true, Ordering::Relaxed);
            }
            events.push(s)
        });
        assert_eq!(events.last(), Some(&Status::Cancelled), "{events:?}");
        assert!(!output_path(&video, &opts).with_extension("mkv.part").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
