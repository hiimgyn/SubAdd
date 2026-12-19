use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use subadd::i18n::{self, Lang};
use subadd::translate::{self, Provider, ProviderConfig};
use subadd::secret;
use subadd::{Existing, Job, Options, Status, SubTrack, Tools, lang_info, tr, update};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE_VI: &str = "Cách dùng: subadd <thư mục/file…> [-o thư_mục_ra] [-l vie] [-r] [--overwrite] [--no-default] [--dry-run] [--translate vie [--provider google]]
  -o            thư mục ra (mặc định: <thư mục video>\\subbed)
  -l            ngôn ngữ sub (vie, eng, …)
  -r            quét cả thư mục con
  --overwrite   ghi đè file ra đã có (mặc định: bỏ qua)
  --no-default  không đặt sub mới làm mặc định
  --dry-run     chỉ xem cách ghép, không chạy ffmpeg
  --translate   dịch sub (file hoặc track có sẵn trong video) sang ngôn ngữ này rồi ghép thêm
  --provider    dịch vụ dịch: google (mặc định, miễn phí) | deepl | google_cloud | azure | openai | gemini | claude | local
  --model       model AI (openai, gemini, claude, local)
  --endpoint    địa chỉ API (openai, local; vd http://localhost:1234/v1 cho LM Studio)
  --region      vùng Azure (vd southeastasia)
  --set-key <dịch vụ>        nhập API key từ stdin, cất vào Windows Credential Manager (để trống = xoá)
  --list-models <dịch vụ>    liệt kê model AI
  --test-provider <dịch vụ>  dịch thử một câu (sang ngôn ngữ --translate, mặc định vie)
  --ui vi|en    ngôn ngữ giao diện
  --update      cập nhật lên bản mới nhất
  --version     in phiên bản
API key KHÔNG nhận qua tham số dòng lệnh (lộ trong danh sách tiến trình): dùng --set-key hoặc biến môi trường
  DEEPL_API_KEY, GOOGLE_API_KEY (Cloud Translation), AZURE_TRANSLATOR_KEY + AZURE_TRANSLATOR_REGION,
  OPENAI_API_KEY + OPENAI_BASE_URL + OPENAI_MODEL, GEMINI_API_KEY (hoặc GOOGLE_GEMINI_API_KEY) + GEMINI_MODEL,
  ANTHROPIC_API_KEY + ANTHROPIC_MODEL (không có key thì dùng profile `ant auth login`), SUBADD_LOCAL_ENDPOINT + SUBADD_LOCAL_MODEL
  (biến môi trường ghi đè key đã lưu; --model/--endpoint/--region ghi đè biến môi trường)
(Có thể kéo thả thư mục/file video và sub vào subadd.exe)";

const USAGE_EN: &str = "Usage: subadd <folder/file…> [-o out_dir] [-l vie] [-r] [--overwrite] [--no-default] [--dry-run] [--translate vie [--provider google]]
  -o            output folder (default: <video folder>\\subbed)
  -l            subtitle language (vie, eng, …)
  -r            scan subfolders too
  --overwrite   overwrite existing output files (default: skip)
  --no-default  don't make the new subtitle the default track
  --dry-run     only show the pairing, don't run ffmpeg
  --translate   translate subtitles (files or tracks in the video) to this language and mux them too
  --provider    translation service: google (default, free) | deepl | google_cloud | azure | openai | gemini | claude | local
  --model       AI model (openai, gemini, claude, local)
  --endpoint    API base URL (openai, local; e.g. http://localhost:1234/v1 for LM Studio)
  --region      Azure region (e.g. southeastasia)
  --set-key <service>        read an API key from stdin and store it in Windows Credential Manager (empty = delete)
  --list-models <service>    list AI models
  --test-provider <service>  translate a sample sentence (to the --translate language, default vie)
  --ui vi|en    interface language
  --update      update to the latest version
  --version     print version
API keys are NOT accepted as command-line arguments (visible in the process list): use --set-key or environment variables
  DEEPL_API_KEY, GOOGLE_API_KEY (Cloud Translation), AZURE_TRANSLATOR_KEY + AZURE_TRANSLATOR_REGION,
  OPENAI_API_KEY + OPENAI_BASE_URL + OPENAI_MODEL, GEMINI_API_KEY (or GOOGLE_GEMINI_API_KEY) + GEMINI_MODEL,
  ANTHROPIC_API_KEY + ANTHROPIC_MODEL (without a key the `ant auth login` profile is used), SUBADD_LOCAL_ENDPOINT + SUBADD_LOCAL_MODEL
  (environment variables override the stored key; --model/--endpoint/--region override environment variables)
(You can drag and drop video/subtitle folders or files onto subadd.exe)";

#[derive(Debug)]
struct Cli {
    inputs: Vec<PathBuf>,
    opts: Options,
    recursive: bool,
    dry_run: bool,
    update: bool,
    version: bool,
    help: bool,
    /// Mã ISO 639-2 cần dịch sang.
    translate: Option<String>,
    provider: Provider,
    /// --model/--endpoint/--region (ghi đè env_config).
    model: Option<String>,
    endpoint: Option<String>,
    region: Option<String>,
    set_key: Option<Provider>,
    list_models: Option<Provider>,
    test_provider: Option<Provider>,
}

impl Cli {
    /// Cấu hình dịch vụ `p`: Credential Manager → biến môi trường → cờ dòng lệnh.
    fn provider_config(&self, p: Provider) -> ProviderConfig {
        let mut c = secret::env_config(p);
        for (dst, src) in [(&mut c.model, &self.model), (&mut c.endpoint, &self.endpoint), (&mut c.region, &self.region)] {
            if let Some(v) = src {
                dst.clone_from(v);
            }
        }
        c
    }
}

/// Ngôn ngữ giao diện từ `--ui`, đọc trước khi parse để cả thông báo lỗi parse cũng đúng ngôn ngữ.
fn ui_lang(args: &[String]) -> Option<Lang> {
    let i = args.iter().position(|a| a == "--ui")?;
    Lang::from_code(args.get(i + 1)?)
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Cli, String> {
    let mut cli = Cli {
        inputs: Vec::new(),
        opts: Options::default(),
        recursive: false,
        dry_run: false,
        update: false,
        version: false,
        help: false,
        translate: None,
        provider: Provider::Google,
        model: None,
        endpoint: None,
        region: None,
        set_key: None,
        list_models: None,
        test_provider: None,
    };
    let codes = || Provider::ALL.map(|p| p.code()).join("|");
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(format!("{} {a}", tr("Thiếu giá trị cho", "Missing value for")));
        match a.as_str() {
            "-o" => cli.opts.out_dir = Some(value()?.into()),
            "-l" => {
                let v = value()?;
                let (code, _) = lang_info(&v).ok_or(format!("{} {v}", tr("Không rõ ngôn ngữ:", "Unknown language:")))?;
                cli.opts.lang = code.into();
            }
            "--translate" => {
                let v = value()?;
                let (code, _) = lang_info(&v).ok_or(format!("{} {v}", tr("Không rõ ngôn ngữ:", "Unknown language:")))?;
                cli.translate = Some(code.into());
            }
            "--provider" | "--set-key" | "--list-models" | "--test-provider" => {
                let v = value()?;
                let p = Provider::from_code(&v).ok_or(format!("{} {v} ({})", tr("Không rõ dịch vụ dịch:", "Unknown translation service:"), codes()))?;
                match a.as_str() {
                    "--provider" => cli.provider = p,
                    "--set-key" => cli.set_key = Some(p),
                    "--list-models" => cli.list_models = Some(p),
                    _ => cli.test_provider = Some(p),
                }
            }
            "--model" => cli.model = Some(value()?),
            "--endpoint" => cli.endpoint = Some(value()?),
            "--region" => cli.region = Some(value()?),
            "--ui" => {
                let v = value()?;
                Lang::from_code(&v).ok_or(format!("{} {v} (vi|en)", tr("Không rõ ngôn ngữ giao diện:", "Unknown UI language:")))?;
            }
            "-r" => cli.recursive = true,
            "--overwrite" => cli.opts.existing = Existing::Overwrite,
            "--no-default" => cli.opts.set_default = false,
            "--dry-run" => cli.dry_run = true,
            "--update" => cli.update = true,
            "--version" => cli.version = true,
            "-h" | "--help" => cli.help = true,
            _ if a.starts_with('-') => return Err(format!("{} {a}", tr("Tuỳ chọn không rõ:", "Unknown option:"))),
            _ => cli.inputs.push(a.into()),
        }
    }
    Ok(cli)
}

fn main() -> ExitCode {
    update::cleanup_old();
    let args: Vec<String> = std::env::args().skip(1).collect();
    i18n::set_lang(ui_lang(&args).unwrap_or_else(i18n::system_lang));
    let code = run_cli(args);
    // Giữ cửa sổ console khi chạy bằng kéo thả; không chặn khi bị pipe/redirect.
    // ponytail: cũng dừng khi gõ lệnh trong terminal; muốn tránh thì kiểm tra GetConsoleProcessList == 1.
    if io::stdin().is_terminal() && io::stdout().is_terminal() {
        println!("\n{}", tr("Nhấn Enter để thoát...", "Press Enter to exit..."));
        let _ = io::stdin().read_line(&mut String::new());
    }
    ExitCode::from(code)
}

fn run_cli(args: Vec<String>) -> u8 {
    let usage = tr(USAGE_VI, USAGE_EN);
    let cli = match parse_args(args.into_iter()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}\n\n{usage}");
            return 2;
        }
    };
    if cli.help {
        println!("{usage}");
        return 0;
    }
    if cli.version {
        println!("subadd v{VERSION}");
        return 0;
    }
    if cli.update {
        return self_update();
    }
    if let Some(p) = cli.set_key {
        return set_key(p);
    }
    if let Some(p) = cli.list_models {
        return report(translate::list_models(p, &cli.provider_config(p)).map(|m| m.join("\n")));
    }
    if let Some(p) = cli.test_provider {
        let to = cli.translate.as_deref().unwrap_or("vie");
        return report(translate::test_provider(p, &cli.provider_config(p), to).map(|t| format!("{}: {t}", p.label())));
    }
    if cli.inputs.is_empty() {
        println!("{usage}");
        return 2;
    }

    let scan = subadd::scan(&cli.inputs, cli.recursive);
    let plan = subadd::plan(scan.videos, scan.subs);
    println!("{} {}\n", tr("Ghép theo:", "Matched by:"), plan.mode.label());
    for job in &plan.jobs {
        let subs: Vec<String> = job.subs.iter().map(sub_label).collect();
        println!("  {}  <=  {}", name(&job.video), subs.join(", "));
    }
    let warnings = [
        (tr("video không có sub:", "video without subtitle:"), &plan.unmatched_videos),
        (tr("sub không khớp video nào:", "subtitle matches no video:"), &plan.unmatched_subs),
        (tr("không đọc được:", "cannot read:"), &scan.unreadable),
    ];
    for (msg, paths) in warnings {
        for p in paths {
            eprintln!("{} {msg} {}", tr("CẢNH BÁO:", "WARNING:"), p.display());
        }
    }
    let mut jobs = plan.jobs;
    // Dry-run không cần ffmpeg, trừ khi phải đọc track sub trong video để dịch.
    let need_tools = !cli.dry_run || cli.translate.is_some();
    let tools = match need_tools.then(|| Tools::locate().or_else(|_| fetch_ffmpeg())).transpose() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    if let (Some(to), Some(tools)) = (&cli.translate, &tools) {
        let cfg = cli.provider_config(cli.provider);
        translate_jobs(tools, &mut jobs, &plan.unmatched_videos, to, cli.provider, &cfg, cli.dry_run);
    }
    if jobs.is_empty() {
        eprintln!("\n{}", tr("Không có cặp video/sub nào để ghép.", "No video/subtitle pairs to mux."));
        return 1;
    }
    let Some(tools) = tools.filter(|_| !cli.dry_run) else { return 0 };
    let n = jobs.len();
    let (mut ok, mut skipped, mut failed) = (0, 0, 0);
    println!();
    subadd::run(&tools, &jobs, &cli.opts, &AtomicBool::new(false), |i, st| {
        let head = format!("\r[{}/{n}] {}", i + 1, name(&jobs[i].video));
        match st {
            Status::Pending => {}
            Status::Running(p) => {
                print!("{head} {:.0}%", p * 100.0);
                let _ = io::stdout().flush();
            }
            Status::Done(out) => {
                ok += 1;
                println!("{head}: ✓ {}", out.display());
            }
            Status::Skipped(why) => {
                skipped += 1;
                println!("{head}: {} {why}", tr("bỏ qua:", "skipped:"));
            }
            Status::Failed(e) => {
                failed += 1;
                println!("{head}: {} {e}", tr("lỗi:", "error:"));
            }
            Status::Cancelled => {
                failed += 1;
                println!("{head}: {}", tr("đã huỷ", "cancelled"));
            }
        }
    });
    println!(
        "\n{} {ok} OK, {skipped} {}, {failed} {}",
        tr("Xong:", "Done:"),
        tr("bỏ qua", "skipped"),
        tr("lỗi", "failed")
    );
    u8::from(failed > 0)
}

/// Dịch sub cho mỗi job chưa có sub ngôn ngữ `to`: nguồn là sub text đầu tiên của job, không có thì track text
/// trong video (video chưa ghép được sub cũng thử cách này). Sub dịch được gắn vào job để ghép. Lỗi chỉ cảnh báo.
/// dry_run: chỉ in việc sẽ làm (gắn SubTrack dự kiến để job vẫn được tính).
/// Thiếu ffmpeg → tự tải về %LOCALAPPDATA%\SubAdd\ffmpeg, in tiến độ ra stderr.
fn fetch_ffmpeg() -> Result<Tools, String> {
    eprintln!("{}", tr("Chưa có ffmpeg — đang tải bản essentials (~120 MB)…", "ffmpeg not found — downloading the essentials build (~120 MB)…"));
    let mut last = u64::MAX;
    let r = subadd::update::download_ffmpeg(|got, total| {
        let pct = (got * 100).checked_div(total).unwrap_or(0);
        if pct != last {
            last = pct;
            eprint!("\r  {pct:>3}%  {} / {} MB", got >> 20, total >> 20);
        }
    });
    eprintln!();
    r
}

fn translate_jobs(tools: &Tools, jobs: &mut Vec<Job>, extra: &[PathBuf], to: &str, provider: Provider, cfg: &ProviderConfig, dry_run: bool) {
    jobs.extend(extra.iter().map(|v| Job { video: v.clone(), subs: Vec::new(), enabled: true }));
    let lang_name = lang_info(to).map_or(to, |l| l.1);
    println!("\n{} {lang_name} ({}):", tr("Dịch sub sang", "Translating subtitles to"), provider.label());
    let cancel = AtomicBool::new(false);
    let is_to = |l: Option<&str>| l.and_then(lang_info).is_some_and(|l| l.0 == to);
    for job in jobs.iter_mut().filter(|j| j.enabled && !j.subs.iter().any(|s| is_to(s.lang.as_deref()))) {
        let head = format!("  {}", name(&job.video));
        let progress = |f: f32| {
            print!("\r{head}  {:.0}%", f * 100.0);
            let _ = io::stdout().flush();
        };
        let text_sub = job.subs.iter().find(|s| !s.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("sup") || e.eq_ignore_ascii_case("idx")));
        let res = if let Some(src) = text_sub.cloned() {
            println!("{head}  <=  {}", sub_label(&src));
            if dry_run {
                Ok(subadd::sub_track(translate::translated_path(&src.path, to)))
            } else {
                translate::translate_file(tools, provider, cfg, &src, to, &cancel, progress)
            }
        } else {
            let emb = subadd::embedded_text_subs(tools, &job.video);
            let Some(e) = emb.first().filter(|_| !emb.iter().any(|e| is_to(e.lang.as_deref()))) else { continue };
            println!("{head}  <=  {} #{} [{}{}]", tr("track trong video", "embedded track"), e.index, e.codec, e.lang.as_deref().map(|l| format!(", {l}")).unwrap_or_default());
            let dst = translate::translated_path(&job.video, to);
            if dry_run {
                Ok(subadd::sub_track(dst))
            } else {
                subadd::read_embedded_cues(tools, &job.video, e.index)
                    .and_then(|c| translate::translate_cues(provider, cfg, &c, e.lang.as_deref(), to, &cancel, progress))
                    .and_then(|c| subadd::write_srt(&c, &dst).map_err(|e| format!("{} {e}", tr("Không ghi được file sub:", "Cannot write subtitle file:"))))
                    .map(|()| subadd::sub_track(dst))
            }
        };
        match res {
            Ok(t) => {
                println!("\r{head}  {} {}", if dry_run { "=>" } else { "✓" }, name(&t.path));
                job.subs.push(t);
            }
            Err(e) => eprintln!("\r{head}  {} {e}", tr("CẢNH BÁO:", "WARNING:")),
        }
    }
    jobs.retain(|j| !j.subs.is_empty());
}

/// Đọc key một dòng từ stdin rồi cất vào Credential Manager ("" = xoá).
fn set_key(p: Provider) -> u8 {
    eprint!("{} {} ({}): ", tr("Dán API key cho", "Paste the API key for"), p.label(), tr("để trống = xoá", "empty = delete"));
    let _ = io::stderr().flush();
    let mut key = String::new();
    if let Err(e) = io::stdin().read_line(&mut key) {
        eprintln!("{e}");
        return 1;
    }
    let key = key.trim();
    let done = secret::save_key(p, key).map(|()| match key {
        "" => tr("Đã xoá API key.", "API key deleted.").to_string(),
        k => format!("{} {}", tr("Đã lưu API key", "API key saved"), secret::key_hint(k)),
    });
    report(done)
}

/// In kết quả (stdout) hoặc lỗi (stderr) → mã thoát.
fn report(r: Result<String, String>) -> u8 {
    match r {
        Ok(s) => {
            println!("{s}");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn self_update() -> u8 {
    let rel = match update::check_latest() {
        Ok(None) => {
            println!("{} (v{VERSION})", tr("Bạn đang dùng bản mới nhất", "You're on the latest version"));
            return 0;
        }
        Ok(Some(rel)) => rel,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    println!("{} v{} {}", tr("Có bản mới", "New version"), rel.version, tr("— đang tải…", "— downloading…"));
    match update::apply(&rel) {
        Ok(update::Applied::Replaced) => {
            println!("{} v{}. {}", tr("Đã cập nhật lên", "Updated to"), rel.version, tr("Hãy chạy lại subadd.", "Please run subadd again."));
            0
        }
        Ok(update::Applied::Installer) => {
            println!("{}", tr("Đã mở bộ cài bản mới.", "The new version's installer has been started."));
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// "Phim.vi.srt [vie, CP1258]"
fn sub_label(s: &SubTrack) -> String {
    let tags: Vec<&str> = s.lang.as_deref().into_iter().chain(s.charenc).collect();
    if tags.is_empty() { name(&s.path) } else { format!("{} [{}]", name(&s.path), tags.join(", ")) }
}

fn name(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    fn parse(s: &str) -> Result<Cli, String> {
        parse_args(args(s).into_iter())
    }

    #[test]
    fn flags_and_inputs() {
        let c = parse("a -r b.mkv --overwrite --no-default --dry-run -o out --ui en c").unwrap();
        assert_eq!(c.inputs, [PathBuf::from("a"), "b.mkv".into(), "c".into()]);
        assert!(c.recursive && c.dry_run && !c.opts.set_default && !c.update && !c.version);
        assert_eq!(c.opts.existing, Existing::Overwrite);
        assert_eq!(c.opts.out_dir, Some("out".into()));
        let c = parse("--update --version").unwrap();
        assert!(c.update && c.version && c.inputs.is_empty());
    }

    #[test]
    fn defaults() {
        let c = parse("a").unwrap();
        assert!(!c.recursive && !c.dry_run && c.opts.set_default && c.opts.out_dir.is_none());
        assert_eq!(c.opts.existing, Existing::Skip);
        assert_eq!(c.opts.lang, "vie");
    }

    #[test]
    fn lang_normalised() {
        // lang_info do thư viện cung cấp; chỉ kiểm tra CLI dùng mã chuẩn hoá của nó.
        let want = lang_info("vi").map(|l| l.0.to_string());
        assert_eq!(parse("-l vi a").ok().map(|c| c.opts.lang), want);
    }

    #[test]
    fn ui() {
        assert_eq!(ui_lang(&args("a --ui en b")), Some(Lang::En));
        assert_eq!(ui_lang(&args("--ui VI")), Some(Lang::Vi));
        assert_eq!(ui_lang(&args("a --ui")), None);
        assert!(parse("--ui fr").is_err());
    }

    #[test]
    fn translate_flags() {
        let c = parse("a --translate vi --provider GOOGLE").unwrap();
        assert_eq!(c.translate, lang_info("vi").map(|l| l.0.to_string()));
        assert_eq!(c.provider, Provider::Google);
        assert!(parse("a --provider edge").is_err()); // Edge tạm ẩn
        let c = parse("a").unwrap();
        assert_eq!((c.translate, c.provider), (None, Provider::Google));
        assert!(parse("a --translate").is_err());
        assert!(parse("a --translate xyz").is_err());
        assert!(parse("a --provider bing").unwrap_err().contains("google_cloud"));
        assert!(parse("a --provider").is_err());
        for p in Provider::ALL {
            assert_eq!(parse(&format!("a --provider {}", p.code())).unwrap().provider, p);
        }
    }

    #[test]
    fn provider_flags() {
        let c = parse("a --provider local --model qwen3:8b --endpoint http://localhost:1234/v1 --region sea").unwrap();
        assert_eq!(c.provider, Provider::Local);
        assert_eq!((c.model.as_deref(), c.endpoint.as_deref(), c.region.as_deref()), (Some("qwen3:8b"), Some("http://localhost:1234/v1"), Some("sea")));
        // cờ ghi đè cấu hình (env/keyring của "local" không có region/key → so sánh field cờ)
        let cfg = c.provider_config(Provider::Local);
        assert_eq!((cfg.model.as_str(), cfg.endpoint.as_str(), cfg.region.as_str()), ("qwen3:8b", "http://localhost:1234/v1", "sea"));
        let c = parse("--set-key deepl").unwrap();
        assert_eq!((c.set_key, c.provider), (Some(Provider::DeepL), Provider::Google));
        assert_eq!(parse("--list-models OPENAI").unwrap().list_models, Some(Provider::OpenAi));
        assert_eq!(parse("--test-provider claude --translate en").unwrap().test_provider, Some(Provider::Claude));
        assert!(parse("--set-key").is_err());
        assert!(parse("--list-models xyz").is_err());
        // key không bao giờ nhận qua argv
        assert!(parse("a --api-key sk-123").is_err());
        assert!(parse("a --key sk-123").is_err());
    }

    #[test]
    fn errors() {
        assert!(parse("a -o").unwrap_err().contains("-o"));
        assert!(parse("a -l").is_err());
        assert!(parse("a --bogus").is_err());
        assert_eq!(parse("-l xyz a").is_err(), lang_info("xyz").is_none());
    }
}
