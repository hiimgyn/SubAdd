//! Trạng thái backend + chuyển sang AppState JSON (docs/GUI_API.md). Thuần, không phụ thuộc Tauri.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use subadd::i18n::Lang;
use subadd::translate::{Provider, ProviderConfig};
use subadd::{Existing, MatchMode, Options, Plan, Status, SubTrack, Tools, lang_info, tr};

/// Mã ngôn ngữ cho `languages` (cùng thứ tự bảng LANGS trong lõi).
pub const LANG_CODES: [&str; 12] = [
    "vie", "eng", "jpn", "chi", "kor", "tha", "ind", "fre", "spa", "ger", "por", "rus",
];

pub struct Backend {
    pub inputs: Vec<PathBuf>,
    pub recursive: bool,
    pub plan: Plan,
    pub counts: (usize, usize),
    pub unreadable: Vec<PathBuf>,
    pub statuses: Vec<Status>,
    pub opts: Options,
    pub provider: Provider,
    pub to: String,
    /// region/endpoint/model theo mã provider (lưu settings). KHÔNG chứa key.
    pub providers: BTreeMap<String, ProviderFields>,
    /// Gợi ý key (secret::key_hint) theo mã provider; có mục = đã có key. Key thật chỉ nằm trong Credential Manager.
    pub key_hints: BTreeMap<String, String>,
    pub ui_lang: Lang,
    pub tools: Result<Tools, String>,
    /// Some(0..=1) khi đang tự tải ffmpeg.
    pub tools_dl: Option<f64>,
    pub running: bool,
    pub translating: bool,
    pub cancel: Arc<AtomicBool>,
    // ponytail: cache không giới hạn theo phiên; thêm LRU nếu người dùng nạp hàng nghìn video.
    pub thumbs: HashMap<PathBuf, String>,
    pub durations: HashMap<PathBuf, Option<f64>>,
    /// Số thứ tự yêu cầu `preview` mới nhất theo video (bỏ yêu cầu cũ khi người dùng kéo thanh thời gian).
    pub preview_gen: HashMap<PathBuf, u64>,
    pub update: Option<subadd::update::Release>,
}

/// Cài đặt lưu ra JSON. Field thiếu/sai → mặc định.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub lang: Option<String>,
    pub out_dir: Option<PathBuf>,
    pub existing: Option<String>,
    pub set_default: Option<bool>,
    pub recursive: Option<bool>,
    pub ui_lang: Option<String>,
    pub provider: Option<String>,
    pub to: Option<String>,
    pub providers: Option<BTreeMap<String, ProviderFields>>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProviderFields {
    pub region: String,
    pub endpoint: String,
    pub model: String,
}

/// Tham số `set_options` — chỉ field có mặt mới đổi.
#[derive(Debug, Default, Deserialize)]
pub struct OptionsPatch {
    pub lang: Option<String>,
    pub out_dir: Option<String>,
    pub existing: Option<String>,
    pub set_default: Option<bool>,
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn name(p: &Path) -> String {
    p.file_name()
        .map_or_else(|| s(p), |n| n.to_string_lossy().into_owned())
}

fn paths(v: &[PathBuf]) -> Vec<String> {
    v.iter().map(|p| s(p)).collect()
}

fn existing_code(e: Existing) -> &'static str {
    match e {
        Existing::Skip => "skip",
        Existing::Overwrite => "overwrite",
    }
}

fn parse_existing(v: &str) -> Option<Existing> {
    match v {
        "skip" => Some(Existing::Skip),
        "overwrite" => Some(Existing::Overwrite),
        _ => None,
    }
}

fn lang_code(v: &str) -> Result<String, String> {
    lang_info(v)
        .map(|l| l.0.to_string())
        .ok_or_else(|| format!("{} {v}", tr("Không rõ ngôn ngữ:", "Unknown language:")))
}

fn bad_index() -> String {
    tr("Chỉ số không hợp lệ", "Invalid index").into()
}

pub fn is_image_sub(p: &Path) -> bool {
    p.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("sup") || e.eq_ignore_ascii_case("idx"))
}

pub fn status_json(st: &Status) -> Value {
    match st {
        Status::Pending => json!({"kind": "pending"}),
        Status::Running(p) => json!({"kind": "running", "progress": p}),
        Status::Done(out) => json!({"kind": "done", "output": s(out)}),
        Status::Skipped(m) => json!({"kind": "skipped", "message": m}),
        Status::Failed(m) => json!({"kind": "failed", "message": m}),
        Status::Cancelled => json!({"kind": "cancelled"}),
    }
}

fn sub_json(t: &SubTrack) -> Value {
    let info = t.lang.as_deref().and_then(lang_info);
    json!({
        "path": s(&t.path),
        "name": name(&t.path),
        "lang": t.lang,
        "lang_title": info.map(|i| i.1),
        "charenc": t.charenc,
        "offset_ms": t.offset_ms,
        "kind": if is_image_sub(&t.path) { "image" } else { "text" },
    })
}

pub fn languages() -> Value {
    LANG_CODES
        .iter()
        .filter_map(|c| lang_info(c))
        .map(|(code, title)| json!({"code": code, "title": title}))
        .collect()
}

impl Backend {
    pub fn from_settings(st: Settings, system: Lang, tools: Result<Tools, String>) -> Backend {
        let mut opts = Options::default();
        if let Some(l) = st.lang.as_deref().and_then(lang_info) {
            opts.lang = l.0.into();
        }
        opts.out_dir = st.out_dir;
        if let Some(e) = st.existing.as_deref().and_then(parse_existing) {
            opts.existing = e;
        }
        if let Some(d) = st.set_default {
            opts.set_default = d;
        }
        Backend {
            inputs: Vec::new(),
            recursive: st.recursive.unwrap_or(false),
            plan: subadd::plan(Vec::new(), Vec::new()),
            counts: (0, 0),
            unreadable: Vec::new(),
            statuses: Vec::new(),
            opts,
            provider: st
                .provider
                .as_deref()
                .and_then(Provider::from_code)
                .unwrap_or(Provider::Google),
            to: st
                .to
                .as_deref()
                .and_then(lang_info)
                .map_or("vie", |l| l.0)
                .into(),
            ui_lang: st
                .ui_lang
                .as_deref()
                .and_then(Lang::from_code)
                .unwrap_or(system),
            tools,
            tools_dl: None,
            running: false,
            translating: false,
            cancel: Arc::new(AtomicBool::new(false)),
            thumbs: HashMap::new(),
            durations: HashMap::new(),
            preview_gen: HashMap::new(),
            update: None,
            providers: st.providers.unwrap_or_default(),
            key_hints: BTreeMap::new(),
        }
    }

    pub fn settings(&self) -> Settings {
        Settings {
            lang: Some(self.opts.lang.clone()),
            out_dir: self.opts.out_dir.clone(),
            existing: Some(existing_code(self.opts.existing).into()),
            set_default: Some(self.opts.set_default),
            recursive: Some(self.recursive),
            ui_lang: Some(self.ui_lang.code().into()),
            provider: Some(self.provider.code().into()),
            to: Some(self.to.clone()),
            providers: Some(self.providers.clone()),
        }
    }

    pub fn to_json(&self) -> Value {
        let jobs: Vec<Value> = self
            .plan
            .jobs
            .iter()
            .enumerate()
            .map(|(i, j)| {
                json!({
                    "video": s(&j.video),
                    "name": name(&j.video),
                    "enabled": j.enabled,
                    "subs": j.subs.iter().map(sub_json).collect::<Vec<_>>(),
                    "output": s(&subadd::output_path(&j.video, &self.opts)),
                    "status": status_json(self.statuses.get(i).unwrap_or(&Status::Pending)),
                })
            })
            .collect();
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "ui_lang": self.ui_lang.code(),
            "inputs": paths(&self.inputs),
            "recursive": self.recursive,
            "counts": {"videos": self.counts.0, "subs": self.counts.1},
            "mode": match self.plan.mode { MatchMode::Episode => "episode", MatchMode::Sorted => "sorted" },
            "mode_label": self.plan.mode.label(),
            "jobs": jobs,
            "unmatched_videos": paths(&self.plan.unmatched_videos),
            "unmatched_subs": paths(&self.plan.unmatched_subs),
            "unreadable": paths(&self.unreadable),
            "options": {
                "lang": self.opts.lang,
                "lang_title": lang_info(&self.opts.lang).map(|l| l.1),
                "out_dir": self.opts.out_dir.as_deref().map(s),
                "existing": existing_code(self.opts.existing),
                "set_default": self.opts.set_default,
            },
            "translate": {"provider": self.provider.code(), "to": self.to, "providers": self.providers_json()},
            "tools": {"ok": self.tools.is_ok(), "message": self.tools.as_ref().err(), "downloading": self.tools_dl},
            "running": self.running,
            "translating": self.translating,
        })
    }

    /// Lỗi nếu đang ghép/dịch (mọi sửa đổi danh sách job bị khoá để chỉ số job trong sự kiện không lệch).
    pub fn idle(&self) -> Result<(), String> {
        if self.running || self.translating {
            Err(tr(
                "Đang xử lý, hãy đợi hoặc huỷ trước",
                "Busy — wait or cancel first",
            )
            .into())
        } else {
            Ok(())
        }
    }

    pub fn rescan(&mut self) {
        let sc = subadd::scan(&self.inputs, self.recursive);
        self.counts = (sc.videos.len(), sc.subs.len());
        self.unreadable = sc.unreadable;
        self.plan = subadd::plan(sc.videos, sc.subs);
        self.statuses = vec![Status::Pending; self.plan.jobs.len()];
    }

    pub fn add_paths(&mut self, new: impl IntoIterator<Item = PathBuf>) {
        for p in new {
            if !self.inputs.contains(&p) {
                self.inputs.push(p);
            }
        }
        self.rescan();
    }

    pub fn set_enabled(&mut self, job: usize, enabled: bool) -> Result<(), String> {
        self.plan.jobs.get_mut(job).ok_or_else(bad_index)?.enabled = enabled;
        Ok(())
    }

    pub fn set_offset(&mut self, job: usize, sub: usize, ms: i64) -> Result<(), String> {
        let j = self.plan.jobs.get_mut(job).ok_or_else(bad_index)?;
        j.subs.get_mut(sub).ok_or_else(bad_index)?.offset_ms = ms;
        Ok(())
    }

    /// Bỏ sub khỏi job, đưa về unmatched_subs.
    pub fn remove_sub(&mut self, job: usize, sub: usize) -> Result<(), String> {
        let j = self.plan.jobs.get_mut(job).ok_or_else(bad_index)?;
        if sub >= j.subs.len() {
            return Err(bad_index());
        }
        let t = j.subs.remove(sub);
        self.plan.unmatched_subs.push(t.path);
        Ok(())
    }

    /// Gắn sub vào job: lấy từ unmatched_subs hoặc chuyển từ job khác (giữ offset); file sub mới thì đọc lại.
    pub fn attach_sub(&mut self, job: usize, path: PathBuf) -> Result<(), String> {
        if job >= self.plan.jobs.len() {
            return Err(bad_index());
        }
        if self.plan.jobs[job].subs.iter().any(|t| t.path == path) {
            return Ok(());
        }
        let track = if let Some(i) = self.plan.unmatched_subs.iter().position(|p| *p == path) {
            subadd::sub_track(self.plan.unmatched_subs.remove(i))
        } else if let Some((ji, si)) = self.plan.jobs.iter().enumerate().find_map(|(ji, j)| {
            j.subs
                .iter()
                .position(|t| t.path == path)
                .map(|si| (ji, si))
        }) {
            self.plan.jobs[ji].subs.remove(si)
        } else if path
            .extension()
            .is_some_and(|e| subadd::SUB_EXT.iter().any(|x| e.eq_ignore_ascii_case(x)))
        {
            subadd::sub_track(path)
        } else {
            return Err(format!(
                "{} {}",
                tr("Không phải file phụ đề:", "Not a subtitle file:"),
                path.display()
            ));
        };
        self.plan.jobs[job].subs.push(track);
        Ok(())
    }

    pub fn set_options(&mut self, p: OptionsPatch) -> Result<(), String> {
        let lang = p.lang.as_deref().map(lang_code).transpose()?;
        let existing = match p.existing.as_deref() {
            Some(v) => Some(parse_existing(v).ok_or_else(|| format!("existing: {v}"))?),
            None => None,
        };
        if let Some(l) = lang {
            self.opts.lang = l;
        }
        if let Some(d) = p.out_dir {
            self.opts.out_dir = (!d.trim().is_empty()).then(|| PathBuf::from(d));
        }
        if let Some(e) = existing {
            self.opts.existing = e;
        }
        if let Some(d) = p.set_default {
            self.opts.set_default = d;
        }
        Ok(())
    }

    pub fn set_translate(
        &mut self,
        provider: Option<&str>,
        to: Option<&str>,
    ) -> Result<(), String> {
        let provider = provider.map(provider_code).transpose()?;
        let to = to.map(lang_code).transpose()?;
        if let Some(p) = provider {
            self.provider = p;
        }
        if let Some(t) = to {
            self.to = t;
        }
        Ok(())
    }

    pub fn providers_json(&self) -> Value {
        Provider::ALL
            .iter()
            .map(|&p| {
                let f = self.providers.get(p.code()).cloned().unwrap_or_default();
                let hint = self.key_hints.get(p.code());
                json!({
                    "code": p.code(),
                    "label": p.label(),
                    "kind": p.kind(),
                    "fields": p.fields(),
                    "has_key": hint.is_some(),
                    "key_hint": hint.map_or("", String::as_str),
                    "region": f.region,
                    "endpoint": f.endpoint,
                    "model": f.model,
                    "default_endpoint": p.default_endpoint(),
                    "default_model": p.default_model(),
                    "key_url": p.key_url(),
                })
            })
            .collect()
    }

    /// Đổi region/endpoint/model (chỉ field có mặt). Key xử lý riêng qua secret.
    pub fn set_provider_fields(
        &mut self,
        p: Provider,
        region: Option<String>,
        endpoint: Option<String>,
        model: Option<String>,
    ) {
        let f = self.providers.entry(p.code().into()).or_default();
        for (dst, v) in [
            (&mut f.region, region),
            (&mut f.endpoint, endpoint),
            (&mut f.model, model),
        ] {
            if let Some(v) = v {
                *dst = v.trim().to_string();
            }
        }
    }

    pub fn set_key_hint(&mut self, p: Provider, key: &str) {
        if key.is_empty() {
            self.key_hints.remove(p.code());
        } else {
            self.key_hints
                .insert(p.code().into(), subadd::secret::key_hint(key));
        }
    }

    /// Cấu hình đầy đủ cho lõi; `api_key` lấy từ Credential Manager bởi người gọi.
    pub fn provider_config(&self, p: Provider, api_key: String) -> ProviderConfig {
        let f = self.providers.get(p.code()).cloned().unwrap_or_default();
        ProviderConfig {
            api_key,
            region: f.region,
            endpoint: f.endpoint,
            model: f.model,
        }
    }

    /// Err nếu provider dịch máy/AI cần key mà chưa có (Claude được phép trống: SDK tự lấy từ env/đăng nhập).
    pub fn check_key(&self, p: Provider) -> Result<(), String> {
        let needs = matches!(p.kind(), "mt" | "llm") && p != Provider::Claude;
        if needs && !self.key_hints.contains_key(p.code()) {
            return Err(format!(
                "{} {}",
                tr("Chưa nhập API key cho", "No API key set for"),
                p.label()
            ));
        }
        Ok(())
    }
}

pub fn provider_code(p: &str) -> Result<Provider, String> {
    Provider::from_code(p).ok_or_else(|| {
        format!(
            "{} {p}",
            tr(
                "Dịch vụ dịch không hỗ trợ:",
                "Unsupported translation provider:"
            )
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use subadd::Job;

    fn backend() -> Backend {
        let mut b = Backend::from_settings(Settings::default(), Lang::Vi, Err("no ffmpeg".into()));
        let t = |p: &str| subadd::sub_track(PathBuf::from(p));
        b.plan.jobs = vec![
            Job {
                video: "C:\\v\\A - 01.mkv".into(),
                subs: vec![t("C:\\v\\A - 01.vi.srt")],
                enabled: true,
            },
            Job {
                video: "C:\\v\\A - 02.mkv".into(),
                subs: vec![t("C:\\v\\A - 02.vi.sup")],
                enabled: true,
            },
        ];
        b.plan.unmatched_subs = vec!["C:\\v\\extra.en.ass".into()];
        b.statuses = vec![Status::Pending, Status::Failed("x".into())];
        b
    }

    #[test]
    fn json_shape() {
        let v = backend().to_json();
        assert_eq!(v["ui_lang"], "vi");
        assert_eq!(v["jobs"][0]["name"], "A - 01.mkv");
        assert_eq!(v["jobs"][0]["subs"][0]["lang"], "vie");
        assert_eq!(v["jobs"][0]["subs"][0]["kind"], "text");
        assert_eq!(v["jobs"][1]["subs"][0]["kind"], "image");
        assert_eq!(v["jobs"][0]["output"], "C:\\v\\subbed\\A - 01.mkv");
        assert_eq!(
            v["jobs"][1]["status"],
            json!({"kind": "failed", "message": "x"})
        );
        assert_eq!(v["options"]["out_dir"], Value::Null);
        assert_eq!(v["options"]["existing"], "skip");
        assert_eq!(v["translate"]["provider"], "google");
        assert_eq!(
            v["translate"]["providers"].as_array().unwrap().len(),
            Provider::ALL.len()
        );
        assert_eq!(v["translate"]["providers"][0]["has_key"], false);
        assert_eq!(v["tools"], json!({"ok": false, "message": "no ffmpeg", "downloading": null}));
        assert_eq!(v["mode"], "sorted"); // plan rỗng
        assert!(v["jobs"][0]["subs"][0]["charenc"].is_null());
    }

    #[test]
    fn remove_and_attach() {
        let mut b = backend();
        b.remove_sub(0, 0).unwrap();
        assert!(b.plan.jobs[0].subs.is_empty());
        assert_eq!(b.plan.unmatched_subs.len(), 2);
        assert!(b.remove_sub(0, 0).is_err());
        assert!(b.remove_sub(9, 0).is_err());

        // từ unmatched
        b.attach_sub(0, "C:\\v\\extra.en.ass".into()).unwrap();
        assert_eq!(b.plan.jobs[0].subs[0].lang.as_deref(), Some("eng"));
        assert_eq!(b.plan.unmatched_subs.len(), 1);
        // từ job khác, giữ offset
        b.set_offset(1, 0, -500).unwrap();
        b.attach_sub(0, "C:\\v\\A - 02.vi.sup".into()).unwrap();
        assert!(b.plan.jobs[1].subs.is_empty());
        assert_eq!(b.plan.jobs[0].subs[1].offset_ms, -500);
        // gắn lại cùng job: không nhân đôi
        b.attach_sub(0, "C:\\v\\A - 02.vi.sup".into()).unwrap();
        assert_eq!(b.plan.jobs[0].subs.len(), 2);
        // file mới / không phải sub
        b.attach_sub(1, "C:\\v\\new.vtt".into()).unwrap();
        assert_eq!(b.plan.jobs[1].subs.len(), 1);
        assert!(b.attach_sub(1, "C:\\v\\x.txt".into()).is_err());
        assert!(b.attach_sub(5, "C:\\v\\new.vtt".into()).is_err());
    }

    #[test]
    fn enable_offset_options() {
        let mut b = backend();
        b.set_enabled(1, false).unwrap();
        assert!(!b.plan.jobs[1].enabled);
        assert!(b.set_enabled(2, true).is_err());
        assert!(b.set_offset(0, 1, 5).is_err());

        b.set_options(OptionsPatch {
            lang: Some("en".into()),
            out_dir: Some("D:\\out".into()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(b.opts.lang, "eng");
        assert_eq!(b.to_json()["jobs"][0]["output"], "D:\\out\\A - 01.mkv");
        b.set_options(OptionsPatch {
            out_dir: Some(String::new()),
            existing: Some("overwrite".into()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(b.opts.out_dir, None);
        assert_eq!(b.opts.existing, Existing::Overwrite);
        assert!(
            b.set_options(OptionsPatch {
                lang: Some("klingon".into()),
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            b.set_options(OptionsPatch {
                existing: Some("x".into()),
                ..Default::default()
            })
            .is_err()
        );

        b.set_translate(Some("google"), Some("en")).unwrap();
        assert_eq!(b.to_json()["translate"]["to"], "eng");
        assert!(b.set_translate(Some("bing"), None).is_err());
        assert!(b.set_translate(Some("edge"), None).is_err());
        b.set_translate(Some("deepl"), None).unwrap();
        assert_eq!(b.to_json()["translate"]["provider"], "deepl");

        b.running = true;
        assert!(b.idle().is_err());
    }

    #[test]
    fn settings_roundtrip() {
        let mut b = backend();
        b.set_options(OptionsPatch {
            lang: Some("jpn".into()),
            out_dir: Some("D:\\o".into()),
            ..Default::default()
        })
        .unwrap();
        b.recursive = true;
        b.ui_lang = Lang::En;
        let st = b.settings();
        let txt = serde_json::to_string(&st).unwrap();
        let back: Settings = serde_json::from_str(&txt).unwrap();
        assert_eq!(back, st);
        let b2 = Backend::from_settings(back, Lang::Vi, Err(String::new()));
        assert_eq!(b2.settings(), st);
        // hỏng/thiếu → mặc định, ui_lang theo hệ thống
        let b3 = Backend::from_settings(
            serde_json::from_str(r#"{"existing":"???","provider":"bing"}"#).unwrap(),
            Lang::En,
            Err(String::new()),
        );
        assert_eq!(b3.ui_lang, Lang::En);
        assert_eq!(b3.opts.existing, Existing::Skip);
        assert_eq!(b3.to, "vie");
        assert_eq!(b3.provider, Provider::Google);
    }

    #[test]
    fn languages_list() {
        let v = languages();
        assert_eq!(v.as_array().unwrap().len(), LANG_CODES.len());
        assert_eq!(v[0]["code"], "vie");
    }
}

#[cfg(test)]
mod provider_tests {
    use super::*;

    #[test]
    fn provider_config_and_keys() {
        let mut b = Backend::from_settings(Settings::default(), Lang::En, Err(String::new()));
        b.set_provider_fields(
            Provider::Local,
            None,
            Some(" http://x:1/v1 ".into()),
            Some("qwen".into()),
        );
        b.set_provider_fields(Provider::Local, None, None, Some("llama".into()));
        let cfg = b.provider_config(Provider::Local, String::new());
        assert_eq!(
            (cfg.endpoint.as_str(), cfg.model.as_str()),
            ("http://x:1/v1", "llama")
        );
        assert_eq!(b.provider_config(Provider::DeepL, "k".into()).api_key, "k");

        assert!(b.check_key(Provider::Google).is_ok());
        assert!(b.check_key(Provider::Local).is_ok());
        assert!(b.check_key(Provider::Claude).is_ok());
        assert!(b.check_key(Provider::DeepL).is_err());
        b.set_key_hint(Provider::DeepL, "secret-1234");
        assert!(b.check_key(Provider::DeepL).is_ok());
        let txt = b.to_json().to_string();
        assert!(!txt.contains("secret-1234"), "key must never leak");
        let deepl = &b.to_json()["translate"]["providers"][1];
        assert_eq!(deepl["code"], "deepl");
        assert_eq!(deepl["has_key"], true);
        b.set_key_hint(Provider::DeepL, "");
        assert!(b.check_key(Provider::DeepL).is_err());

        // settings lưu fields, không lưu key
        let st = b.settings();
        assert_eq!(st.providers.as_ref().unwrap()["local"].model, "llama");
        assert!(!serde_json::to_string(&st).unwrap().contains("secret"));
        let b2 = Backend::from_settings(st, Lang::En, Err(String::new()));
        assert_eq!(
            b2.provider_config(Provider::Local, String::new()).model,
            "llama"
        );
    }
}
