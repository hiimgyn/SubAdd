#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Backend Tauri của SubAdd — hợp đồng lệnh/sự kiện: docs/GUI_API.md.
mod state;

use base64::Engine;
use serde_json::{Value, json};
use state::{Backend, OptionsPatch, Settings, is_image_sub, provider_code, status_json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::{fs, thread};
use subadd::i18n::{self, Lang};
use subadd::translate::{self, Provider, ProviderConfig};
use subadd::{Job, SubTrack, Tools, secret, tr, update};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder};
use tauri_plugin_opener::OpenerExt;

type Shared = Mutex<Backend>;
type Res<T = Value> = Result<T, String>;

fn lock(m: &Shared) -> MutexGuard<'_, Backend> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Chạy việc chặn (ffmpeg, mạng, hộp thoại) ngoài luồng chính.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

fn settings_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|d| d.join("settings.json"))
}

fn save(app: &AppHandle, b: &Backend) {
    if let Some(p) = settings_path(app) {
        let _ = fs::create_dir_all(p.parent().unwrap_or(Path::new(".")));
        let _ = fs::write(
            p,
            serde_json::to_vec_pretty(&b.settings()).unwrap_or_default(),
        );
    }
}

fn emit_state(app: &AppHandle) {
    let v = lock(&app.state::<Shared>()).to_json();
    let _ = app.emit("state", v);
}

/// Sửa danh sách job (khoá khi đang ghép/dịch).
fn edit(st: &Shared, f: impl FnOnce(&mut Backend) -> Res<()>) -> Res {
    let mut b = lock(st);
    b.idle()?;
    f(&mut b)?;
    Ok(b.to_json())
}

/// Đổi cài đặt rồi lưu.
fn set(app: &AppHandle, f: impl FnOnce(&mut Backend) -> Res<()>) -> Res {
    let st = app.state::<Shared>();
    let mut b = lock(&st);
    f(&mut b)?;
    save(app, &b);
    Ok(b.to_json())
}

fn tools_and_job(app: &AppHandle, job: usize) -> Res<(Tools, Job)> {
    let st = app.state::<Shared>();
    let b = lock(&st);
    let tools = b.tools.clone()?;
    let job = b
        .plan
        .jobs
        .get(job)
        .cloned()
        .ok_or_else(|| tr("Chỉ số không hợp lệ", "Invalid index").to_string())?;
    Ok((tools, job))
}

fn png_url(png: &[u8]) -> String {
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    )
}

fn dialog(app: &AppHandle) -> FileDialogBuilder<tauri::Wry> {
    let d = app.dialog().file();
    match app.get_webview_window("main") {
        Some(w) => d.set_parent(&w),
        None => d,
    }
}

// ---- Danh sách / ghép cặp ----

#[tauri::command]
fn get_state(st: State<Shared>) -> Value {
    lock(&st).to_json()
}

#[tauri::command]
fn add_paths(st: State<Shared>, paths: Vec<PathBuf>) -> Res {
    edit(&st, |b| {
        b.add_paths(paths);
        Ok(())
    })
}

#[tauri::command]
async fn pick_folders(app: AppHandle) -> Res {
    blocking(move || {
        let picked = dialog(&app).blocking_pick_folders().unwrap_or_default();
        edit(&app.state(), |b| {
            b.add_paths(picked.into_iter().filter_map(|p| p.into_path().ok()));
            Ok(())
        })
    })
    .await
}

#[tauri::command]
async fn pick_files(app: AppHandle) -> Res {
    blocking(move || {
        let exts: Vec<&str> = subadd::VIDEO_EXT
            .iter()
            .chain(subadd::SUB_EXT)
            .copied()
            .collect();
        let picked = dialog(&app)
            .add_filter(tr("Video và phụ đề", "Videos and subtitles"), &exts)
            .blocking_pick_files()
            .unwrap_or_default();
        edit(&app.state(), |b| {
            b.add_paths(picked.into_iter().filter_map(|p| p.into_path().ok()));
            Ok(())
        })
    })
    .await
}

#[tauri::command]
fn clear_inputs(st: State<Shared>) -> Res {
    edit(&st, |b| {
        b.inputs.clear();
        b.rescan();
        Ok(())
    })
}

#[tauri::command]
fn set_recursive(app: AppHandle, value: bool) -> Res {
    lock(&app.state()).idle()?;
    set(&app, |b| {
        b.recursive = value;
        b.rescan();
        Ok(())
    })
}

#[tauri::command]
fn set_job_enabled(st: State<Shared>, job_index: usize, enabled: bool) -> Res {
    edit(&st, |b| b.set_enabled(job_index, enabled))
}

#[tauri::command]
fn set_all_enabled(st: State<Shared>, enabled: bool) -> Res {
    edit(&st, |b| {
        b.plan.jobs.iter_mut().for_each(|j| j.enabled = enabled);
        Ok(())
    })
}

#[tauri::command]
fn remove_sub(st: State<Shared>, job_index: usize, sub_index: usize) -> Res {
    edit(&st, |b| b.remove_sub(job_index, sub_index))
}

#[tauri::command]
fn attach_sub(st: State<Shared>, job_index: usize, path: PathBuf) -> Res {
    edit(&st, |b| b.attach_sub(job_index, path))
}

#[tauri::command]
fn set_sub_offset(st: State<Shared>, job_index: usize, sub_index: usize, offset_ms: i64) -> Res {
    edit(&st, |b| b.set_offset(job_index, sub_index, offset_ms))
}

// ---- Cài đặt ----

#[tauri::command]
fn set_options(app: AppHandle, options: OptionsPatch) -> Res {
    set(&app, |b| b.set_options(options))
}

#[tauri::command]
async fn pick_out_dir(app: AppHandle) -> Res {
    blocking(move || {
        let picked = dialog(&app)
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok());
        set(&app, |b| {
            if picked.is_some() {
                b.opts.out_dir = picked;
            }
            Ok(())
        })
    })
    .await
}

/// Tự tải ffmpeg (chạy nền); tiến độ đi qua `state.tools.downloading`.
#[tauri::command]
fn download_ffmpeg(app: AppHandle) -> Res {
    {
        let st = app.state::<Shared>();
        let mut b = lock(&st);
        if b.tools.is_ok() || b.tools_dl.is_some() {
            return Ok(b.to_json());
        }
        b.tools_dl = Some(0.0);
    }
    let a = app.clone();
    thread::spawn(move || {
        let mut last = -1.0;
        let r = update::download_ffmpeg(|got, total| {
            let f = if total > 0 { got as f64 / total as f64 } else { 0.0 };
            if f - last >= 0.01 {
                last = f;
                lock(&a.state::<Shared>()).tools_dl = Some(f);
                emit_state(&a);
            }
        });
        {
            let st = a.state::<Shared>();
            let mut b = lock(&st);
            b.tools_dl = None;
            b.tools = r;
        }
        emit_state(&a);
    });
    Ok(lock(&app.state::<Shared>()).to_json())
}

#[tauri::command]
fn set_ui_lang(app: AppHandle, lang: String) -> Res {
    let l = Lang::from_code(&lang).ok_or_else(|| format!("{lang} (vi|en)"))?;
    i18n::set_lang(l);
    set(&app, |b| {
        b.ui_lang = l;
        // thông báo thiếu ffmpeg được dịch lúc locate
        if b.tools.is_err() {
            b.tools = Tools::locate();
        }
        Ok(())
    })
}

#[tauri::command]
fn set_translate(app: AppHandle, provider: Option<String>, to: Option<String>) -> Res {
    set(&app, |b| {
        b.set_translate(provider.as_deref(), to.as_deref())
    })
}

#[tauri::command]
fn set_provider_config(
    app: AppHandle,
    provider: String,
    api_key: Option<String>,
    region: Option<String>,
    endpoint: Option<String>,
    model: Option<String>,
) -> Res {
    let p = provider_code(&provider)?;
    if let Some(k) = &api_key {
        secret::save_key(p, k.trim())?;
    }
    set(&app, |b| {
        if let Some(k) = &api_key {
            b.set_key_hint(p, k.trim());
        }
        b.set_provider_fields(p, region, endpoint, model);
        Ok(())
    })
}

/// Provider + cấu hình đầy đủ (kèm key từ Credential Manager) + ngôn ngữ đích.
fn provider_ctx(app: &AppHandle, provider: &str) -> Res<(Provider, ProviderConfig, String)> {
    let p = provider_code(provider)?;
    let st = app.state::<Shared>();
    let b = lock(&st);
    b.check_key(p)?;
    Ok((
        p,
        b.provider_config(p, secret::load_key(p).unwrap_or_default()),
        b.to.clone(),
    ))
}

#[tauri::command]
async fn list_models(app: AppHandle, provider: String) -> Res<Vec<String>> {
    blocking(move || {
        let (p, cfg, _) = provider_ctx(&app, &provider)?;
        translate::list_models(p, &cfg)
    })
    .await
}

#[tauri::command]
async fn test_provider(app: AppHandle, provider: String) -> Res<String> {
    blocking(move || {
        let (p, cfg, to) = provider_ctx(&app, &provider)?;
        translate::test_provider(p, &cfg, &to)
    })
    .await
}

#[tauri::command]
fn languages() -> Value {
    state::languages()
}

// ---- Ghép ----

#[tauri::command]
fn start(app: AppHandle) -> Res {
    let st = app.state::<Shared>();
    let mut b = lock(&st);
    b.idle()?;
    let tools = b.tools.clone()?;
    // Giữ nguyên chỉ số job; job không có sub thì tắt trong bản chụp.
    let jobs: Vec<Job> = b
        .plan
        .jobs
        .iter()
        .map(|j| Job {
            enabled: j.enabled && !j.subs.is_empty(),
            ..j.clone()
        })
        .collect();
    if !jobs.iter().any(|j| j.enabled) {
        return Err(tr(
            "Không có video nào có sub để ghép",
            "No enabled video has subtitles",
        )
        .into());
    }
    for (s, j) in b.statuses.iter_mut().zip(&jobs) {
        if j.enabled {
            *s = subadd::Status::Pending;
        }
    }
    b.running = true;
    b.cancel.store(false, Ordering::Relaxed);
    let (opts, cancel) = (b.opts.clone(), b.cancel.clone());
    let app2 = app.clone();
    thread::spawn(move || {
        subadd::run(&tools, &jobs, &opts, &cancel, |i, s| {
            let _ = app2.emit(
                "job-status",
                json!({"job_index": i, "status": status_json(&s)}),
            );
            if let Some(slot) = lock(&app2.state()).statuses.get_mut(i) {
                *slot = s;
            }
        });
        lock(&app2.state()).running = false;
        emit_state(&app2);
    });
    Ok(b.to_json())
}

#[tauri::command]
fn cancel(st: State<Shared>) {
    lock(&st).cancel.store(true, Ordering::Relaxed);
}

// ---- Dịch ----

/// Sub text đầu tiên, nếu không có thì luồng sub text đầu tiên trong video. Ok(None) = không có gì để dịch.
fn translate_job(
    tools: &Tools,
    provider: Provider,
    cfg: &ProviderConfig,
    to: &str,
    job: &Job,
    cancel: &AtomicBool,
    progress: impl FnMut(f32),
) -> Res<Option<SubTrack>> {
    let mut track = if let Some(src) = job.subs.iter().find(|t| !is_image_sub(&t.path)) {
        translate::translate_file(tools, provider, cfg, src, to, cancel, progress)?
    } else {
        let Some(emb) = subadd::embedded_text_subs(tools, &job.video)
            .into_iter()
            .next()
        else {
            return Ok(None);
        };
        let cues = subadd::read_embedded_cues(tools, &job.video, emb.index)?;
        let out = translate::translate_cues(
            provider,
            cfg,
            &cues,
            emb.lang.as_deref(),
            to,
            cancel,
            progress,
        )?;
        let dst = translate::translated_path(&job.video, to);
        subadd::write_srt(&out, &dst).map_err(|e| e.to_string())?;
        subadd::sub_track(dst)
    };
    track.lang = Some(to.to_string());
    Ok(Some(track))
}

#[tauri::command]
fn translate(app: AppHandle, job_indexes: Option<Vec<usize>>) -> Res {
    let st = app.state::<Shared>();
    let mut b = lock(&st);
    b.idle()?;
    let tools = b.tools.clone()?;
    let idx: Vec<usize> = match job_indexes {
        Some(v) => v,
        None => (0..b.plan.jobs.len())
            .filter(|&i| b.plan.jobs[i].enabled)
            .collect(),
    };
    let work: Vec<(usize, Job)> = idx
        .into_iter()
        .map(|i| b.plan.jobs.get(i).cloned().map(|j| (i, j)))
        .collect::<Option<_>>()
        .ok_or_else(|| tr("Chỉ số không hợp lệ", "Invalid index").to_string())?;
    let provider = b.provider;
    b.check_key(provider)?;
    let cfg = b.provider_config(provider, secret::load_key(provider).unwrap_or_default());
    b.translating = true;
    b.cancel.store(false, Ordering::Relaxed);
    let (to, cancel) = (b.to.clone(), b.cancel.clone());
    let app2 = app.clone();
    thread::spawn(move || {
        let emit = |i: usize, kind: &str, progress: Option<f32>, message: Option<&str>| {
            let _ = app2.emit(
                "translate-status",
                json!({"job_index": i, "kind": kind, "progress": progress, "message": message}),
            );
        };
        for (i, job) in work {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            if job
                .subs
                .iter()
                .any(|t| t.lang.as_deref() == Some(to.as_str()))
            {
                emit(
                    i,
                    "skipped",
                    None,
                    Some(tr(
                        "Đã có sub ngôn ngữ đích",
                        "Already has a subtitle in the target language",
                    )),
                );
                continue;
            }
            emit(i, "running", Some(0.0), None);
            match translate_job(&tools, provider, &cfg, &to, &job, &cancel, |p| {
                emit(i, "running", Some(p), None)
            }) {
                Ok(Some(track)) => {
                    {
                        let st = app2.state::<Shared>();
                        let mut b = lock(&st);
                        if let Some(j) = b.plan.jobs.iter_mut().find(|j| j.video == job.video)
                            && !j.subs.iter().any(|t| t.path == track.path)
                        {
                            j.subs.push(track);
                        }
                    }
                    emit(i, "done", Some(1.0), None);
                    emit_state(&app2);
                }
                Ok(None) => emit(
                    i,
                    "skipped",
                    None,
                    Some(tr(
                        "Không có sub dạng text để dịch",
                        "No text subtitle to translate",
                    )),
                ),
                Err(e) => emit(i, "failed", None, Some(&e)),
            }
        }
        lock(&app2.state()).translating = false;
        emit_state(&app2);
    });
    Ok(b.to_json())
}

// ---- Xem nhanh ----

/// Thời lượng, đọc một lần mỗi video.
fn duration(app: &AppHandle, tools: &Tools, video: &Path) -> Option<f64> {
    if let Some(d) = lock(&app.state()).durations.get(video) {
        return *d;
    }
    let d = subadd::duration(tools, video);
    lock(&app.state()).durations.insert(video.to_path_buf(), d);
    d
}

/// Giới hạn số ffmpeg làm thumbnail chạy cùng lúc.
static THUMB_SLOTS: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());
const MAX_THUMBS: usize = 2;

#[tauri::command]
async fn thumbnail(app: AppHandle, job_index: usize) -> Res<String> {
    blocking(move || {
        let (tools, job) = tools_and_job(&app, job_index)?;
        let cached = || lock(&app.state()).thumbs.get(&job.video).cloned();
        if let Some(url) = cached() {
            return Ok(url);
        }
        let (m, cv) = &THUMB_SLOTS;
        let mut n = cv
            .wait_while(m.lock().unwrap_or_else(|e| e.into_inner()), |n| {
                *n >= MAX_THUMBS
            })
            .unwrap_or_else(|e| e.into_inner());
        *n += 1;
        drop(n);
        let res = cached().map(Ok).unwrap_or_else(|| {
            let at = duration(&app, &tools, &job.video).map_or(0.0, |d| d * 0.15);
            let url = png_url(&subadd::preview_frame(&tools, &job.video, None, at, 320)?);
            lock(&app.state())
                .thumbs
                .insert(job.video.clone(), url.clone());
            Ok(url)
        });
        *m.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        cv.notify_one();
        res
    })
    .await
}

#[tauri::command]
async fn video_info(app: AppHandle, job_index: usize) -> Res {
    blocking(move || {
        let (tools, job) = tools_and_job(&app, job_index)?;
        Ok(json!({"duration": duration(&app, &tools, &job.video)}))
    })
    .await
}

// ponytail: một khoá chung cho mọi preview (chỉ có một khung xem); khoá theo video nếu cần xem song song.
static PREVIEW_LOCK: Mutex<()> = Mutex::new(());

/// Yêu cầu bị thay bởi yêu cầu mới hơn trong lúc chờ → reject với thông điệp này (frontend bỏ qua).
#[tauri::command]
async fn preview(
    app: AppHandle,
    job_index: usize,
    sub_index: Option<usize>,
    at: f64,
) -> Res<String> {
    blocking(move || {
        let (tools, job) = tools_and_job(&app, job_index)?;
        let sub = match sub_index {
            Some(i) => Some(
                job.subs
                    .get(i)
                    .ok_or_else(|| tr("Chỉ số không hợp lệ", "Invalid index").to_string())?,
            ),
            None => None,
        };
        let gen_now = || {
            lock(&app.state())
                .preview_gen
                .get(&job.video)
                .copied()
                .unwrap_or(0)
        };
        let mine = gen_now() + 1;
        lock(&app.state())
            .preview_gen
            .insert(job.video.clone(), mine);
        let _guard = PREVIEW_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if gen_now() != mine {
            return Err(tr("Đã có yêu cầu xem mới hơn", "Superseded by a newer preview").into());
        }
        Ok(png_url(&subadd::preview_frame(
            &tools, &job.video, sub, at, 960,
        )?))
    })
    .await
}

/// Các track sub có sẵn trong video (badge ở danh sách, so sánh trong xem nhanh).
#[tauri::command]
async fn video_subs(app: AppHandle, job_index: usize) -> Res {
    blocking(move || {
        let (tools, job) = tools_and_job(&app, job_index)?;
        Ok(subadd::embedded_subs(&tools, &job.video)
            .iter()
            .map(|e| json!({"index": e.index, "lang": e.lang, "codec": e.codec, "title": e.title, "text": e.is_text()}))
            .collect())
    })
    .await
}

/// Cue của một track sub text trong video (đọc cả file: vài giây với phim dài).
#[tauri::command]
async fn embedded_cues(app: AppHandle, job_index: usize, stream_index: u32) -> Res {
    blocking(move || {
        let (tools, job) = tools_and_job(&app, job_index)?;
        let cues = subadd::read_embedded_cues(&tools, &job.video, stream_index)?;
        Ok(cues
            .iter()
            .map(|c| json!({"start_ms": c.start_ms, "end_ms": c.end_ms, "text": c.text}))
            .collect())
    })
    .await
}

#[tauri::command]
async fn sub_cues(app: AppHandle, job_index: usize, sub_index: usize) -> Res {
    blocking(move || {
        let (tools, job) = tools_and_job(&app, job_index)?;
        let sub = job
            .subs
            .get(sub_index)
            .ok_or_else(|| tr("Chỉ số không hợp lệ", "Invalid index").to_string())?;
        let cues = subadd::read_cues(&tools, sub)?;
        Ok(cues
            .iter()
            .map(|c| json!({"start_ms": c.start_ms, "end_ms": c.end_ms, "text": c.text}))
            .collect())
    })
    .await
}

// ---- Hệ thống ----

#[tauri::command]
fn open_path(app: AppHandle, path: PathBuf) -> Res<()> {
    let r = if path.is_file() {
        app.opener().reveal_item_in_dir(&path)
    } else {
        app.opener().open_path(path.to_string_lossy(), None::<&str>)
    };
    r.map_err(|e| e.to_string())
}

#[tauri::command]
fn open_url(app: AppHandle, url: String) -> Res<()> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(format!("URL: {url}"));
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

fn release_json(r: &update::Release) -> Value {
    json!({"version": r.version, "page_url": r.page_url})
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Res {
    blocking(move || {
        if let Some(r) = &lock(&app.state()).update {
            return Ok(release_json(r));
        }
        let rel = update::check_latest()?;
        lock(&app.state()).update.clone_from(&rel);
        Ok(rel.as_ref().map_or(Value::Null, release_json))
    })
    .await
}

#[tauri::command]
async fn apply_update(app: AppHandle) -> Res<()> {
    blocking(move || {
        let cached = lock(&app.state()).update.clone();
        let rel = match cached {
            Some(r) => r,
            None => update::check_latest()?
                .ok_or_else(|| tr("Đang dùng bản mới nhất", "Already up to date").to_string())?,
        };
        match update::apply(&rel)? {
            update::Applied::Replaced => app.restart(),
            update::Applied::Installer => app.exit(0),
        }
        Ok(())
    })
    .await
}

fn main() {
    update::cleanup_old();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let settings: Settings = settings_path(&handle)
                .and_then(|p| fs::read(p).ok())
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            let mut b = Backend::from_settings(settings, i18n::system_lang(), Err(String::new()));
            i18n::set_lang(b.ui_lang);
            for p in Provider::ALL {
                if let Some(k) = secret::load_key(p) {
                    b.set_key_hint(p, &k);
                }
            }
            b.tools = Tools::locate();
            // Thư mục/tệp truyền khi mở app (kéo thả lên icon, "Open with") → nạp sẵn.
            let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).filter(|p| p.exists()).collect();
            if !args.is_empty() {
                b.add_paths(args);
            }
            app.manage(Mutex::new(b));
            thread::spawn(move || {
                if let Ok(Some(rel)) = update::check_latest() {
                    let _ = handle.emit("update-available", release_json(&rel));
                    lock(&handle.state()).update = Some(rel);
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            add_paths,
            download_ffmpeg,
            pick_folders,
            pick_files,
            clear_inputs,
            set_recursive,
            set_job_enabled,
            set_all_enabled,
            remove_sub,
            attach_sub,
            set_sub_offset,
            set_options,
            pick_out_dir,
            set_ui_lang,
            set_translate,
            set_provider_config,
            list_models,
            test_provider,
            languages,
            start,
            cancel,
            translate,
            thumbnail,
            video_info,
            preview,
            sub_cues,
            video_subs,
            embedded_cues,
            open_path,
            open_url,
            check_update,
            apply_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running SubAdd");
}
