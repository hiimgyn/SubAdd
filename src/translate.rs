//! Dịch phụ đề: Google miễn phí, dịch máy có key (DeepL, Google Cloud, Azure), AI (OpenAI, Gemini, Claude) và AI cục bộ
//! (Ollama, LM Studio… qua API kiểu OpenAI). HTTP qua curl.exe có sẵn trong Windows (như update.rs); Claude qua SDK `anthropic`.
// ponytail: Google/Edge là endpoint miễn phí KHÔNG chính thức — có thể đổi, chặn hoặc giới hạn tốc độ bất cứ lúc nào
// (12/2026: translate.googleapis.com client=gtx trả 429 "automated queries" nên dùng clients5 dict-chrome-ex;
// edge.microsoft.com/translate/auth đã trả 404 nên Edge bị ẩn).
use crate::{Cue, SubTrack, Tools, lang_info, tr};
use serde_json::{Value, json};
use std::cell::Cell;
use std::ffi::OsString;
use std::future::IntoFuture;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Google,
    DeepL,
    GoogleCloud,
    Azure,
    OpenAi,
    Gemini,
    Claude,
    Local,
    Edge,
}
use Provider as P;

impl Provider {
    /// Dịch vụ hiển thị cho người dùng, theo thứ tự. Edge ẩn: endpoint token miễn phí đã trả 404 (12/2026).
    pub const ALL: [Provider; 8] = [P::Google, P::DeepL, P::GoogleCloud, P::Azure, P::OpenAi, P::Gemini, P::Claude, P::Local];
    pub fn label(self) -> &'static str {
        match self {
            P::Google => "Google Translate",
            P::DeepL => "DeepL",
            P::GoogleCloud => "Google Cloud Translation",
            P::Azure => "Microsoft Azure Translator",
            P::OpenAi => "OpenAI",
            P::Gemini => "Google Gemini",
            P::Claude => "Anthropic Claude",
            P::Local => tr("AI cục bộ", "Local AI"),
            P::Edge => "Microsoft Edge Translator",
        }
    }
    /// Mã cho cờ CLI, cài đặt và tên mục trong Credential Manager.
    pub fn code(self) -> &'static str {
        match self {
            P::Google => "google",
            P::DeepL => "deepl",
            P::GoogleCloud => "google_cloud",
            P::Azure => "azure",
            P::OpenAi => "openai",
            P::Gemini => "gemini",
            P::Claude => "claude",
            P::Local => "local",
            P::Edge => "edge",
        }
    }
    pub fn from_code(s: &str) -> Option<Provider> {
        Provider::ALL.into_iter().find(|p| p.code().eq_ignore_ascii_case(s.trim()))
    }
    /// "free" (không key) | "mt" (dịch máy, có key) | "llm" (AI, có key) | "local" (AI cục bộ).
    pub fn kind(self) -> &'static str {
        match self {
            P::Google | P::Edge => "free",
            P::DeepL | P::GoogleCloud | P::Azure => "mt",
            P::OpenAi | P::Gemini | P::Claude => "llm",
            P::Local => "local",
        }
    }
    /// Ô cần nhập trong cài đặt (con của "api_key", "region", "endpoint", "model").
    pub fn fields(self) -> &'static [&'static str] {
        match self {
            P::Google | P::Edge => &[],
            P::DeepL | P::GoogleCloud => &["api_key"],
            P::Azure => &["api_key", "region"],
            P::OpenAi => &["api_key", "endpoint", "model"],
            P::Gemini | P::Claude => &["api_key", "model"],
            P::Local => &["endpoint", "model", "api_key"],
        }
    }
    pub fn default_endpoint(self) -> &'static str {
        match self {
            P::OpenAi => "https://api.openai.com/v1",
            P::Local => "http://localhost:11434/v1", // Ollama; LM Studio: http://localhost:1234/v1
            _ => "",
        }
    }
    pub fn default_model(self) -> &'static str {
        match self {
            P::OpenAi => "gpt-6-luna",       // developers.openai.com/api/docs/models: "most efficient … high-volume tasks" (12/2026)
            P::Gemini => "gemini-3.8-flash", // aistudio.google.com/docs/models: Flash ổn định mới nhất (12/2026)
            P::Claude => "claude-opus-5-5",
            _ => "", // Local: tự chọn model đầu tiên máy chủ báo về
        }
    }
    /// Trang lấy API key ("" nếu không cần).
    pub fn key_url(self) -> &'static str {
        match self {
            P::DeepL => "https://www.deepl.com/your-account/keys",
            P::GoogleCloud => "https://console.cloud.google.com/apis/credentials",
            P::Azure => "https://portal.azure.com/#create/Microsoft.CognitiveServicesTextTranslation",
            P::OpenAi => "https://platform.openai.com/api-keys",
            P::Gemini => "https://aistudio.google.com/apikey",
            P::Claude => "https://platform.claude.com/settings/keys",
            P::Google | P::Local | P::Edge => "",
        }
    }
}

/// Cấu hình một dịch vụ. Field rỗng = mặc định (default_endpoint/default_model; key rỗng = không có).
#[derive(Clone, Default, PartialEq)]
pub struct ProviderConfig {
    pub api_key: String,
    pub region: String,
    pub endpoint: String,
    pub model: String,
}

/// Debug tự viết để key không bao giờ lọt vào log.
impl std::fmt::Debug for ProviderConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderConfig")
            .field("api_key", &crate::secret::key_hint(&self.api_key))
            .field("region", &self.region)
            .field("endpoint", &self.endpoint)
            .field("model", &self.model)
            .finish()
    }
}

/// Field đã trim, rỗng → mặc định, endpoint bỏ "/" cuối.
fn resolved(p: Provider, cfg: &ProviderConfig) -> ProviderConfig {
    let or = |v: &str, d: &str| if v.trim().is_empty() { d.to_string() } else { v.trim().to_string() };
    ProviderConfig {
        api_key: cfg.api_key.trim().into(),
        region: cfg.region.trim().into(),
        endpoint: or(&cfg.endpoint, p.default_endpoint()).trim_end_matches('/').into(),
        model: or(&cfg.model, p.default_model()),
    }
}

const GOOGLE_URL: &str = "https://clients5.google.com/translate_a/t?client=dict-chrome-ex";
const EDGE_AUTH: &str = "https://edge.microsoft.com/translate/auth";
const EDGE_URL: &str = "https://api-edge.cognitive.microsofttranslator.com/translate?api-version=3.0";
const AZURE_URL: &str = "https://api.cognitive.microsofttranslator.com/translate?api-version=3.0";
const GCLOUD_URL: &str = "https://translation.googleapis.com/language/translate/v2";
const GEMINI_URL: &str = "https://generativelanguage.googleapis.com/v1beta";
const JSON_CT: &str = "Content-Type: application/json; charset=utf-8";
const DELAY: Duration = Duration::from_millis(200);
/// --max-time (giây): dịch máy / AI trên mạng / AI cục bộ (chạy CPU có thể rất chậm).
const MT_TIME: u32 = 60;
const LLM_TIME: u32 = 300;
const LOCAL_TIME: u32 = 900;

/// (639-2 như lang_info, 639-1, tên tiếng Anh cho prompt AI, mã DeepL — cả 12 đều có trong DeepL 12/2026).
const LANGS: [(&str, &str, &str, &str); 12] = [
    ("vie", "vi", "Vietnamese", "VI"),
    ("eng", "en", "English", "EN"),
    ("jpn", "ja", "Japanese", "JA"),
    ("chi", "zh", "Chinese", "ZH"),
    ("kor", "ko", "Korean", "KO"),
    ("tha", "th", "Thai", "TH"),
    ("ind", "id", "Indonesian", "ID"),
    ("fre", "fr", "French", "FR"),
    ("spa", "es", "Spanish", "ES"),
    ("ger", "de", "German", "DE"),
    ("por", "pt", "Portuguese", "PT"),
    ("rus", "ru", "Russian", "RU"),
];

fn lang_row(code: &str) -> Option<&'static (&'static str, &'static str, &'static str, &'static str)> {
    let c = lang_info(code)?.0;
    LANGS.iter().find(|l| l.0 == c)
}

/// Mã ISO 639-1 từ mã bất kỳ lang_info hiểu ("vie", "vi", "vn" → "vi").
fn iso1(code: &str) -> Option<&'static str> {
    lang_row(code).map(|l| l.1)
}

/// Mã ngôn ngữ theo dịch vụ (`target` = ngôn ngữ đích). AI nhận tên tiếng Anh. None = không hỗ trợ.
fn provider_lang(p: Provider, code: &str, target: bool) -> Option<&'static str> {
    let &(_, c, name, deepl) = lang_row(code)?;
    Some(match (p, c) {
        (P::Google | P::GoogleCloud, "zh") => "zh-CN",
        (P::Edge | P::Azure, "zh") => "zh-Hans",
        // DeepL: đích EN/PT/ZH cần biến thể (EN/PT đơn đã lỗi thời), nguồn thì không.
        (P::DeepL, _) => match (c, target) {
            ("en", true) => "EN-US",
            ("pt", true) => "PT-BR",
            ("zh", true) => "ZH-HANS",
            _ if deepl.is_empty() => return None,
            _ => deepl,
        },
        (P::OpenAi | P::Gemini | P::Claude | P::Local, "zh") if target => "Simplified Chinese",
        (P::OpenAi | P::Gemini | P::Claude | P::Local, _) => name,
        _ => c,
    })
}

/// Dịch danh sách cue, giữ nguyên thời gian. `from`/`to` là mã ISO 639-2 như lang_info ("eng", "vie"); from None = tự nhận diện.
/// on_progress(0..=1). Kiểm tra `cancel` giữa các lô.
pub fn translate_cues(
    provider: Provider,
    cfg: &ProviderConfig,
    cues: &[Cue],
    from: Option<&str>,
    to: &str,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(f32),
) -> Result<Vec<Cue>, String> {
    let fail = |e: String| format!("{} {}: {e}", tr("Lỗi dịch qua", "Translation failed via"), provider.label());
    let to_code = provider_lang(provider, to, true).ok_or_else(|| fail(format!("{} {to}", tr("không hỗ trợ ngôn ngữ", "unsupported language"))))?;
    // Mã nguồn lạ ("und", …) → để dịch vụ tự nhận diện.
    let from_code = from.and_then(|f| provider_lang(provider, f, false));
    let idx: Vec<usize> = (0..cues.len()).filter(|&i| !cues[i].text.trim().is_empty()).collect();
    let texts: Vec<String> = idx.iter().map(|&i| cues[i].text.clone()).collect();
    let mut out = cues.to_vec();
    on_progress(0.0);
    if texts.is_empty() {
        on_progress(1.0);
        return Ok(out);
    }
    let engine = Engine::new(provider, cfg).map_err(fail)?;
    let ranges = match provider {
        P::Google => batches(&texts, |t| urlencode(t).len() + 3, 1800, 100),
        P::Edge | P::Azure => batches(&texts, |t| t.len() + 12, 9000, 100),
        P::DeepL => batches(&texts, str::len, 30_000, 50),
        P::GoogleCloud => batches(&texts, str::len, 5000, 128),
        // Ollama mặc định ngữ cảnh 4096 token → lô nhỏ hơn.
        P::Local => batches(&texts, |t| t.len() + 4, 3000, 20),
        P::OpenAi | P::Gemini | P::Claude => batches(&texts, |t| t.len() + 4, 6000, 40),
    };
    for (k, r) in ranges.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(tr("Đã huỷ", "Cancelled").into());
        }
        if k > 0 && provider.kind() == "free" {
            sleep(DELAY);
        }
        let done = engine.batch(&texts, r.clone(), from_code, to_code).map_err(fail)?;
        for (j, t) in r.clone().zip(done) {
            // Vài dịch vụ trả tiếng Việt dạng NFD (dấu tách rời) → chuẩn hoá NFC cho mọi trình phát.
            out[idx[j]].text = t.trim().nfc().collect();
        }
        on_progress(r.end as f32 / texts.len() as f32);
    }
    on_progress(1.0);
    Ok(out)
}

/// Thử cấu hình bằng cách dịch một câu mẫu sang `to` (639-2).
pub fn test_provider(provider: Provider, cfg: &ProviderConfig, to: &str) -> Result<String, String> {
    let cue = Cue { start_ms: 0, end_ms: 2000, text: "Hello! How are you today?".into() };
    let mut out = translate_cues(provider, cfg, &[cue], Some("eng"), to, &AtomicBool::new(false), |_| {})?;
    Ok(out.remove(0).text)
}

/// Model của dịch vụ AI (OpenAI/Local: GET {endpoint}/models; Gemini: model hỗ trợ generateContent; Claude: SDK).
/// Dịch vụ không phải AI → Ok(vec![]).
pub fn list_models(provider: Provider, cfg: &ProviderConfig) -> Result<Vec<String>, String> {
    let cfg = resolved(provider, cfg);
    let fail = |e: String| format!("{} {}: {e}", tr("Không lấy được danh sách model từ", "Cannot list models from"), provider.label());
    match provider {
        P::OpenAi | P::Local => {
            let mut req = openai_request(&cfg, "", "", Fmt::Plain);
            req.url = format!("{}/models", cfg.endpoint);
            req.body = None;
            let resp = req.send(30).map_err(|e| fail(llm_http_err(provider, &cfg, e)))?;
            let mut ids = parse_model_ids(&resp).ok_or_else(|| fail(invalid(&resp)))?;
            if provider == P::OpenAi {
                // ponytail: lọc theo tên; model mới kiểu khác (không chat) có thể lọt vào danh sách.
                const SKIP: [&str; 12] = ["embedding", "whisper", "tts", "dall-e", "image", "transcribe", "realtime", "moderation", "audio", "search", "sora", "live"];
                ids.retain(|id| !SKIP.iter().any(|s| id.contains(s)));
            }
            ids.sort();
            Ok(ids)
        }
        P::Gemini => {
            need_key(provider, &cfg).map_err(fail)?;
            let req = Req { url: format!("{GEMINI_URL}/models?pageSize=1000"), headers: vec![format!("x-goog-api-key: {}", cfg.api_key)], body: None };
            let resp = req.send(30).map_err(|e| fail(llm_http_err(provider, &cfg, e)))?;
            parse_gemini_models(&resp).ok_or_else(|| fail(invalid(&resp)))
        }
        P::Claude => Claude::new(&cfg.api_key).and_then(|c| c.models()).map_err(fail),
        P::Google | P::DeepL | P::GoogleCloud | P::Azure | P::Edge => Ok(Vec::new()),
    }
}

/// Chia texts thành các lô liên tiếp: tổng size(t) ≤ max_size (lô 1 phần tử được vượt) và ≤ max_items phần tử.
fn batches(texts: &[String], size: impl Fn(&str) -> usize, max_size: usize, max_items: usize) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let (mut start, mut acc) = (0, 0);
    for (i, t) in texts.iter().enumerate() {
        let s = size(t);
        if i > start && (acc + s > max_size || i - start >= max_items) {
            out.push(start..i);
            (start, acc) = (i, 0);
        }
        acc += s;
    }
    if start < texts.len() {
        out.push(start..texts.len());
    }
    out
}

/// Một phiên dịch: cấu hình đã chuẩn hoá + trạng thái (client Claude, kiểu response_format server chấp nhận).
struct Engine {
    p: Provider,
    cfg: ProviderConfig,
    claude: Option<Claude>,
    fmt: Cell<Fmt>,
}

fn need_key(p: Provider, cfg: &ProviderConfig) -> Result<(), String> {
    if cfg.api_key.is_empty() {
        Err(format!("{} {}", tr("chưa nhập API key. Lấy key tại", "no API key set. Get one at"), p.key_url()))
    } else {
        Ok(())
    }
}

impl Engine {
    fn new(p: Provider, cfg: &ProviderConfig) -> Result<Engine, String> {
        let mut cfg = resolved(p, cfg);
        if matches!(p, P::DeepL | P::GoogleCloud | P::Azure | P::OpenAi | P::Gemini) {
            need_key(p, &cfg)?;
        }
        if p == P::Local && cfg.model.is_empty() {
            cfg.model = list_models(p, &cfg)?
                .into_iter()
                .next()
                .ok_or_else(|| format!("{} {}", tr("máy chủ chưa có model nào:", "the server has no models:"), cfg.endpoint))?;
        }
        let claude = if p == P::Claude { Some(Claude::new(&cfg.api_key)?) } else { None };
        Ok(Engine { p, cfg, claude, fmt: Cell::new(Fmt::Schema) })
    }

    fn batch(&self, texts: &[String], r: Range<usize>, from: Option<&str>, to: &str) -> Result<Vec<String>, String> {
        let items = &texts[r.clone()];
        let mt = |req: Req, parse: fn(&str) -> Option<Vec<String>>| {
            let resp = req.send(MT_TIME).map_err(http_err)?;
            parse(&resp).filter(|v| v.len() == items.len()).ok_or_else(|| invalid(&resp))
        };
        match self.p {
            P::Google => google_batch(items, from, to),
            P::Edge => edge_batch(items, from, to),
            P::DeepL => mt(deepl_request(&self.cfg, items, from, to), parse_deepl),
            P::GoogleCloud => mt(gcloud_request(&self.cfg, items, from, to), parse_gcloud),
            P::Azure => mt(azure_request(&self.cfg, items, from, to), parse_edge),
            P::OpenAi | P::Gemini | P::Claude | P::Local => llm_split(texts, r, &mut |ctx, items| {
                let (sys, user) = llm_prompt(ctx, items, from, to);
                match &self.claude {
                    Some(c) => c.translate(&self.cfg.model, sys, user),
                    None if self.p == P::Gemini => {
                        let resp = gemini_request(&self.cfg, &sys, &user).send(LLM_TIME).map_err(|e| Llm::Fatal(llm_http_err(self.p, &self.cfg, e)))?;
                        parse_gemini(&resp)
                    }
                    None => self.openai(&sys, &user),
                }
            }),
        }
    }

    /// Chat completions kiểu OpenAI; server từ chối response_format (400/422) → hạ json_schema → json_object → (Local) prompt thường.
    fn openai(&self, sys: &str, user: &str) -> Result<Vec<String>, Llm> {
        let time = if self.p == P::Local { LOCAL_TIME } else { LLM_TIME };
        loop {
            let fmt = self.fmt.get();
            match openai_request(&self.cfg, sys, user, fmt).send(time) {
                Ok(resp) => return parse_openai(&resp),
                Err((400 | 422, _)) if fmt == Fmt::Schema => self.fmt.set(Fmt::Object),
                Err((400 | 422, _)) if fmt == Fmt::Object && self.p == P::Local => self.fmt.set(Fmt::Plain),
                Err(e) => return Err(Llm::Fatal(llm_http_err(self.p, &self.cfg, e))),
            }
        }
    }
}

// ---------- Dịch máy ----------

/// Một request HTTP (header có thể chứa key → chỉ đi qua file tạm, không lên dòng lệnh).
struct Req {
    url: String,
    headers: Vec<String>,
    body: Option<String>,
}

impl Req {
    fn send(&self, max_time: u32) -> Result<String, (u16, String)> {
        http(&self.url, &self.headers, self.body.as_deref(), max_time)
    }
}

fn deepl_request(cfg: &ProviderConfig, texts: &[String], from: Option<&str>, to: &str) -> Req {
    let host = if cfg.api_key.ends_with(":fx") { "api-free.deepl.com" } else { "api.deepl.com" };
    let mut body = json!({ "text": texts, "target_lang": to, "preserve_formatting": true });
    if let Some(f) = from {
        body["source_lang"] = f.into();
    }
    Req {
        url: format!("https://{host}/v2/translate"),
        headers: vec![format!("Authorization: DeepL-Auth-Key {}", cfg.api_key), JSON_CT.into()],
        body: Some(body.to_string()),
    }
}

/// `{"translations":[{"detected_source_language":"EN","text":"…"}]}`
fn parse_deepl(s: &str) -> Option<Vec<String>> {
    let v: Value = serde_json::from_str(s).ok()?;
    v["translations"].as_array()?.iter().map(|x| x["text"].as_str().map(String::from)).collect()
}

fn gcloud_request(cfg: &ProviderConfig, texts: &[String], from: Option<&str>, to: &str) -> Req {
    let mut body = json!({ "q": texts, "target": to, "format": "text" });
    if let Some(f) = from {
        body["source"] = f.into();
    }
    Req { url: GCLOUD_URL.into(), headers: vec![format!("X-goog-api-key: {}", cfg.api_key), JSON_CT.into()], body: Some(body.to_string()) }
}

/// `{"data":{"translations":[{"translatedText":"…","detectedSourceLanguage":"en"}]}}`
fn parse_gcloud(s: &str) -> Option<Vec<String>> {
    let v: Value = serde_json::from_str(s).ok()?;
    v["data"]["translations"].as_array()?.iter().map(|x| x["translatedText"].as_str().map(String::from)).collect()
}

fn azure_request(cfg: &ProviderConfig, texts: &[String], from: Option<&str>, to: &str) -> Req {
    let mut headers = vec![format!("Ocp-Apim-Subscription-Key: {}", cfg.api_key), JSON_CT.into()];
    if !cfg.region.is_empty() {
        headers.push(format!("Ocp-Apim-Subscription-Region: {}", cfg.region));
    }
    Req { url: ms_url(AZURE_URL, from, to), headers, body: Some(ms_body(texts)) }
}

fn ms_url(base: &str, from: Option<&str>, to: &str) -> String {
    format!("{base}&to={to}{}", from.map(|f| format!("&from={f}")).unwrap_or_default())
}

/// `[{"Text":"…"}, …]` (Azure/Edge).
fn ms_body(texts: &[String]) -> String {
    Value::from(texts.iter().map(|t| json!({ "Text": t })).collect::<Vec<_>>()).to_string()
}

/// Mỗi cue là một tham số q (POST form) → kết quả 1-1, giữ cả xuống dòng trong cue.
fn google_batch(texts: &[String], from: Option<&str>, to: &str) -> Result<Vec<String>, String> {
    let url = format!("{GOOGLE_URL}&sl={}&tl={to}", from.unwrap_or("auto"));
    let body: Vec<String> = texts.iter().map(|t| format!("q={}", urlencode(t))).collect();
    let resp = http(&url, &[], Some(&body.join("&")), MT_TIME).map_err(http_err)?;
    match parse_google(&resp) {
        Some(v) if v.len() == texts.len() => Ok(v),
        // Lệch số dòng → dịch lẻ từng cue.
        _ if texts.len() > 1 => texts
            .iter()
            .map(|t| {
                sleep(DELAY);
                google_batch(std::slice::from_ref(t), from, to).map(|mut v| v.remove(0))
            })
            .collect(),
        _ => Err(invalid(&resp)),
    }
}

/// `["a","b"]` (có sl) hoặc `[["a","en"],…]` (sl=auto).
fn parse_google(s: &str) -> Option<Vec<String>> {
    let v: Value = serde_json::from_str(s).ok()?;
    v.as_array()?.iter().map(|x| x.as_str().or_else(|| x[0].as_str()).map(|t| t.trim().to_string())).collect()
}

static EDGE_TOKEN: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// JWT ẩn danh, sống ~10 phút → dùng lại tối đa 8 phút.
fn edge_token(refresh: bool) -> Result<String, String> {
    let mut cached = EDGE_TOKEN.lock().unwrap_or_else(|e| e.into_inner());
    if !refresh && let Some((tok, at)) = cached.as_ref() && at.elapsed() < Duration::from_secs(480) {
        return Ok(tok.clone());
    }
    let tok = http(EDGE_AUTH, &[], None, MT_TIME).map_err(|e| format!("{} {}", tr("lấy token:", "token:"), e.1))?.trim().to_string();
    if tok.is_empty() {
        return Err(tr("token rỗng", "empty token").into());
    }
    *cached = Some((tok.clone(), Instant::now()));
    Ok(tok)
}

fn edge_batch(texts: &[String], from: Option<&str>, to: &str) -> Result<Vec<String>, String> {
    let (url, body) = (ms_url(EDGE_URL, from, to), ms_body(texts));
    let mut refresh = false;
    loop {
        let headers = [format!("Authorization: Bearer {}", edge_token(refresh)?), JSON_CT.into()];
        match http(&url, &headers, Some(&body), MT_TIME) {
            Err((401, _)) if !refresh => refresh = true, // token hết hạn sớm
            Err(e) => return Err(e.1),
            Ok(resp) => return parse_edge(&resp).filter(|v| v.len() == texts.len()).ok_or_else(|| invalid(&resp)),
        }
    }
}

/// `[{"translations":[{"text":"…","to":"vi"}]}, …]` (Azure/Edge).
fn parse_edge(s: &str) -> Option<Vec<String>> {
    let v: Value = serde_json::from_str(s).ok()?;
    v.as_array()?.iter().map(|x| x["translations"][0]["text"].as_str().map(|t| t.trim().to_string())).collect()
}

// ---------- AI (LLM) ----------

/// Lỗi một lần gọi AI: Fatal = dừng hẳn (key sai, mạng…); Retry = output hỏng → thử lại rồi chia nhỏ; Split = chia nhỏ ngay.
#[derive(Debug)]
enum Llm {
    Fatal(String),
    Retry(String),
    Split(String),
}

/// call(ngữ cảnh, lô) → bản dịch của lô.
type LlmCall<'a> = dyn FnMut(&[String], &[String]) -> Result<Vec<String>, Llm> + 'a;

/// Dịch texts[r] bằng `call(ngữ cảnh, lô)`: sai số dòng/JSON hỏng → thử lại 1 lần, rồi chia đôi lô cho tới từng cue.
fn llm_split(texts: &[String], r: Range<usize>, call: &mut LlmCall) -> Result<Vec<String>, String> {
    let (ctx, items) = (&texts[r.start.saturating_sub(3)..r.start], &texts[r.clone()]);
    let mut why = String::new();
    for _ in 0..2 {
        match call(ctx, items) {
            Ok(v) if v.len() == items.len() => return Ok(v),
            Ok(v) => why = format!("{} {} ≠ {}", tr("số dòng trả về lệch:", "line count mismatch:"), v.len(), items.len()),
            Err(Llm::Fatal(e)) => return Err(e),
            Err(Llm::Retry(e)) => why = e,
            Err(Llm::Split(e)) => {
                why = e;
                break;
            }
        }
    }
    if items.len() == 1 {
        return Err(why);
    }
    let mid = r.start + items.len() / 2;
    let mut out = llm_split(texts, r.start..mid, call)?;
    out.extend(llm_split(texts, mid..r.end, call)?);
    Ok(out)
}

/// (system, user). `from`/`to` là tên tiếng Anh (provider_lang).
fn llm_prompt(ctx: &[String], items: &[String], from: Option<&str>, to: &str) -> (String, String) {
    let sys = format!(
        "You are a professional subtitle translator. Translate each string in \"items\" from {} to {to}. \
         Keep the meaning, tone, names and honorifics natural for subtitles. Keep the line breaks (\\n) inside each item. \
         Do not merge, split or omit items: return exactly one translation per item, in the same order. \
         \"context\" holds the previous subtitle lines for reference only; do not translate or output them. \
         Output ONLY JSON matching the schema {{\"translations\": [string, ...]}}.",
        from.unwrap_or("the auto-detected source language")
    );
    (sys, json!({ "context": ctx, "items": items }).to_string())
}

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": { "translations": { "type": "array", "items": { "type": "string" } } },
        "required": ["translations"],
        "additionalProperties": false
    })
}

/// `{"translations": [...]}` (hoặc mảng trần / object một mảng — model cục bộ hay làm sai). "\\n" dạng chữ → xuống dòng.
fn translations(v: &Value) -> Option<Vec<String>> {
    let arr = if v.is_array() { v } else { v.get("translations").or_else(|| v.as_object()?.values().find(|x| x.is_array()))? };
    arr.as_array()?.iter().map(|x| x.as_str().map(|t| t.replace("\\n", "\n"))).collect()
}

/// JSON đầu tiên trong text: bỏ `<think>…</think>`, rào ```json, chữ thừa trước/sau.
fn parse_translations(s: &str) -> Option<Vec<String>> {
    let s = s.rfind("</think>").map_or(s, |i| &s[i + 8..]);
    let s = &s[s.find(['{', '['])?..];
    let v = serde_json::Deserializer::from_str(s).into_iter::<Value>().next()?.ok()?;
    translations(&v)
}

fn bad_output(s: &str) -> Llm {
    Llm::Retry(format!("{}: {}", tr("AI trả kết quả không hợp lệ", "AI returned invalid output"), s.chars().take(150).collect::<String>()))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Fmt {
    Schema,
    Object,
    Plain,
}

fn openai_request(cfg: &ProviderConfig, sys: &str, user: &str, fmt: Fmt) -> Req {
    let mut body = json!({
        "model": cfg.model,
        "messages": [{ "role": "system", "content": sys }, { "role": "user", "content": user }]
    });
    match fmt {
        Fmt::Schema => body["response_format"] = json!({ "type": "json_schema", "json_schema": { "name": "translations", "strict": true, "schema": schema() } }),
        Fmt::Object => body["response_format"] = json!({ "type": "json_object" }),
        Fmt::Plain => {}
    }
    let mut headers = vec![JSON_CT.to_string()];
    if !cfg.api_key.is_empty() {
        headers.push(format!("Authorization: Bearer {}", cfg.api_key));
    }
    Req { url: format!("{}/chat/completions", cfg.endpoint), headers, body: Some(body.to_string()) }
}

fn parse_openai(s: &str) -> Result<Vec<String>, Llm> {
    let v: Value = serde_json::from_str(s).map_err(|_| bad_output(s))?;
    let ch = &v["choices"][0];
    if ch["finish_reason"] == "length" {
        return Err(Llm::Split(tr("AI dừng vì quá dài", "AI output hit the length limit").into()));
    }
    if let Some(r) = ch["message"]["refusal"].as_str() {
        return Err(Llm::Retry(format!("{} {r}", tr("AI từ chối:", "AI refused:"))));
    }
    let content = ch["message"]["content"].as_str().ok_or_else(|| bad_output(s))?;
    parse_translations(content).ok_or_else(|| bad_output(content))
}

/// `{"data":[{"id":"…"}]}` (OpenAI, Ollama, LM Studio, llama.cpp, vLLM).
fn parse_model_ids(s: &str) -> Option<Vec<String>> {
    let v: Value = serde_json::from_str(s).ok()?;
    v["data"].as_array()?.iter().map(|m| m["id"].as_str().map(String::from)).collect()
}

fn gemini_request(cfg: &ProviderConfig, sys: &str, user: &str) -> Req {
    let body = json!({
        "systemInstruction": { "parts": [{ "text": sys }] },
        "contents": [{ "role": "user", "parts": [{ "text": user }] }],
        "generationConfig": {
            "responseMimeType": "application/json",
            "responseSchema": {
                "type": "OBJECT",
                "properties": { "translations": { "type": "ARRAY", "items": { "type": "STRING" } } },
                "required": ["translations"]
            }
        }
    });
    Req {
        url: format!("{GEMINI_URL}/models/{}:generateContent", cfg.model.trim_start_matches("models/")),
        headers: vec![format!("x-goog-api-key: {}", cfg.api_key), JSON_CT.into()],
        body: Some(body.to_string()),
    }
}

fn parse_gemini(s: &str) -> Result<Vec<String>, Llm> {
    let v: Value = serde_json::from_str(s).map_err(|_| bad_output(s))?;
    if let Some(b) = v["promptFeedback"]["blockReason"].as_str() {
        return Err(Llm::Retry(format!("{} {b}", tr("Gemini chặn nội dung:", "Gemini blocked the content:"))));
    }
    let c = &v["candidates"][0];
    match c["finishReason"].as_str() {
        Some("MAX_TOKENS") => return Err(Llm::Split(tr("AI dừng vì quá dài", "AI output hit the length limit").into())),
        Some(r) if r != "STOP" => return Err(Llm::Retry(format!("{} {r}", tr("Gemini dừng:", "Gemini stopped:")))),
        _ => {}
    }
    let parts = c["content"]["parts"].as_array().ok_or_else(|| bad_output(s))?;
    let text: String = parts.iter().filter(|p| p["thought"] != true).filter_map(|p| p["text"].as_str()).collect();
    parse_translations(&text).ok_or_else(|| bad_output(&text))
}

/// `{"models":[{"name":"models/gemini-…","supportedGenerationMethods":["generateContent",…]}]}`
fn parse_gemini_models(s: &str) -> Option<Vec<String>> {
    let v: Value = serde_json::from_str(s).ok()?;
    let models = v["models"].as_array()?;
    Some(
        models
            .iter()
            .filter(|m| m["supportedGenerationMethods"].as_array().is_some_and(|a| a.iter().any(|x| x == "generateContent")))
            .filter_map(|m| m["name"].as_str().map(|n| n.trim_start_matches("models/").to_string()))
            .collect(),
    )
}

fn local_down(endpoint: &str) -> String {
    format!(
        "{} {endpoint}. {}",
        tr("Không kết nối được máy chủ AI cục bộ tại", "Cannot connect to the local AI server at"),
        tr("Hãy mở Ollama/LM Studio.", "Please start Ollama/LM Studio.")
    )
}

fn llm_http_err(p: Provider, cfg: &ProviderConfig, (code, msg): (u16, String)) -> String {
    match code {
        CONNECT_FAIL if p == P::Local => local_down(&cfg.endpoint),
        404 => format!("{} {} ({msg})", tr("Không tìm thấy model hoặc endpoint:", "Model or endpoint not found:"), cfg.model),
        _ => http_err((code, msg)),
    }
}

/// Claude qua SDK chính thức (async) trên runtime tokio một luồng tạo riêng cho phiên dịch.
struct Claude {
    rt: tokio::runtime::Runtime,
    client: anthropic::Client,
}

impl Claude {
    /// Không có key → SDK tự đọc ANTHROPIC_API_KEY hoặc profile `ant auth login`.
    fn new(key: &str) -> Result<Claude, String> {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
        let client = if key.is_empty() { anthropic::Client::from_env() } else { anthropic::Client::new(key) };
        let client = client.map_err(|e| format!("{} ({e})", tr("chưa nhập API key Anthropic", "no Anthropic API key")))?;
        Ok(Claude { rt, client })
    }

    fn translate(&self, model: &str, sys: String, user: String) -> Result<Vec<String>, Llm> {
        use anthropic::types::beta::messages::{
            BetaEffortLevel, BetaFallbacksParam, BetaJsonOutputFormat, BetaMessageParam, BetaOutputConfig, BetaStopReason, MessageCreateParams,
        };
        // Opus 5.5 không tắt được thinking → không gửi thinking/temperature; effort thấp vì dịch đơn giản.
        let params = MessageCreateParams::new(model, [BetaMessageParam::user(user)], 16000)
            .system(sys)
            .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Low).format(BetaJsonOutputFormat::new(schema())))
            .add_beta("server-side-fallback-2026-07-01")
            .fallbacks(BetaFallbacksParam::Default);
        let msg = self.rt.block_on(self.client.beta().messages().create(params).into_future()).map_err(|e| Llm::Fatal(claude_err(e, model)))?;
        match msg.stop_reason {
            Some(BetaStopReason::Refusal) => return Err(Llm::Retry(tr("Claude từ chối dịch đoạn này", "Claude refused this batch").into())),
            Some(BetaStopReason::MaxTokens) => return Err(Llm::Split(tr("AI dừng vì quá dài", "AI output hit the length limit").into())),
            _ => {}
        }
        // parse_output đọc phần sau khối fallback cuối (nếu server đã chuyển model).
        let v: Value = msg.parse_output().map_err(|e| Llm::Retry(e.to_string()))?;
        translations(&v).ok_or_else(|| bad_output(&v.to_string()))
    }

    fn models(&self) -> Result<Vec<String>, String> {
        let params = anthropic::types::models::ModelListParams::new().limit(100);
        let page = self.rt.block_on(self.client.models().list(params).into_future()).map_err(|e| claude_err(e, ""))?;
        Ok(page.iter().map(|m| m.id.clone()).collect())
    }
}

fn claude_err(e: anthropic::CallError, model: &str) -> String {
    use anthropic::ApiErrorKind as K;
    match &e {
        anthropic::CallError::Api(a) => match a.kind() {
            K::Authentication | K::PermissionDenied => format!("{} ({e})", tr("API key sai hoặc không có quyền", "Invalid API key or access denied")),
            K::RateLimit | K::Overloaded => format!("{} ({e})", tr("Bị giới hạn tốc độ hoặc quá tải, thử lại sau", "Rate limited or overloaded, try again later")),
            K::NotFound => format!("{} {model} ({e})", tr("Không tìm thấy model:", "Model not found:")),
            _ => e.to_string(),
        },
        _ => e.to_string(),
    }
}

// ---------- HTTP qua curl ----------

static TMP_N: AtomicUsize = AtomicUsize::new(0);
/// Mã lỗi giả: curl không kết nối được (máy chủ chưa chạy) — không thử lại.
const CONNECT_FAIL: u16 = 1;

/// Tham số curl. Header (có thể chứa key) và body chỉ đi qua file (`-H @file`, `--data-binary @file`).
fn curl_args(url: &str, header_file: Option<&Path>, body_file: Option<&Path>, max_time: u32) -> Vec<OsString> {
    let mut a: Vec<OsString> = ["-sS", "-L", "--max-time", &max_time.to_string(), "-w", "\n%{http_code}"].map(OsString::from).into();
    let at = |p: &Path| {
        let mut s = OsString::from("@");
        s.push(p);
        s
    };
    if let Some(h) = header_file {
        a.extend(["-H".into(), at(h)]);
    }
    if let Some(b) = body_file {
        a.extend(["--data-binary".into(), at(b)]);
    }
    a.push(url.into());
    a
}

/// GET (body None) hoặc POST; header và body đi qua file tạm UTF-8 (key không lên dòng lệnh; xoá file sau đó).
/// Thử lại tối đa 3 lần (1s, 2s, 4s) khi lỗi mạng/429/5xx. Err = (mã HTTP | 0 lỗi curl | CONNECT_FAIL; thông báo).
fn http(url: &str, headers: &[String], body: Option<&str>, max_time: u32) -> Result<String, (u16, String)> {
    let n = TMP_N.fetch_add(1, Ordering::Relaxed);
    let file = |ext: &str| std::env::temp_dir().join(format!("subadd-tr-{}-{n}.{ext}", std::process::id()));
    let hdr = (!headers.is_empty()).then(|| file("hdr"));
    let data = body.map(|_| file("body"));
    let written = hdr
        .as_ref()
        .map_or(Ok(()), |h| fs::write(h, headers.join("\r\n") + "\r\n"))
        .and_then(|()| data.as_ref().zip(body).map_or(Ok(()), |(d, b)| fs::write(d, b)));
    let mut res = Err((0, String::new()));
    if let Err(e) = written {
        res = Err((0, e.to_string()));
    } else {
        let args = curl_args(url, hdr.as_deref(), data.as_deref(), max_time);
        for attempt in 0..4 {
            if attempt > 0 {
                sleep(Duration::from_secs(1 << (attempt - 1)));
            }
            res = send(curl().args(&args));
            if !matches!(res, Err((c, _)) if c == 0 || c == 429 || c >= 500) {
                break;
            }
        }
    }
    for f in [hdr, data].into_iter().flatten() {
        let _ = fs::remove_file(f);
    }
    res
}

fn send(cmd: &mut Command) -> Result<String, (u16, String)> {
    let out = cmd.output().map_err(|e| (0, format!("curl: {e}")))?;
    if !out.status.success() {
        let code = if out.status.code() == Some(7) { CONNECT_FAIL } else { 0 };
        return Err((code, format!("curl: {}", String::from_utf8_lossy(&out.stderr).trim())));
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let (body, code) = s.rsplit_once('\n').unwrap_or(("", &s));
    match code.trim().parse::<u16>() {
        Ok(200..=299) => Ok(body.to_string()),
        Ok(c) => Err((c, format!("HTTP {c} {}", snippet(body)).trim().to_string())),
        Err(_) => Err((0, tr("phản hồi không hợp lệ", "invalid response").into())),
    }
}

/// Lỗi HTTP → thông báo song ngữ dễ hiểu.
fn http_err((code, msg): (u16, String)) -> String {
    match code {
        401 | 403 => format!("{} ({msg})", tr("API key sai hoặc không có quyền", "Invalid API key or access denied")),
        456 => tr("Đã hết hạn mức ký tự DeepL của tháng này", "DeepL character quota exceeded").into(),
        429 => format!("{} ({msg})", tr("Bị giới hạn tốc độ hoặc hết hạn mức, thử lại sau", "Rate limited or quota exceeded, try again later")),
        _ => msg,
    }
}

fn invalid(resp: &str) -> String {
    format!("{}: {}", tr("phản hồi không hợp lệ", "invalid response"), snippet(resp))
}

fn curl() -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new("curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// Đầu phản hồi để kèm vào lỗi: `error.message`/`message` nếu là JSON lỗi, bỏ trang HTML.
fn snippet(s: &str) -> String {
    let s = s.trim();
    if let Ok(v) = serde_json::from_str::<Value>(s) {
        let v = if v.is_array() { &v[0] } else { &v }; // Gemini đôi khi bọc lỗi trong mảng
        if let Some(m) = [&v["error"]["message"], &v["message"], &v["error"]].into_iter().find_map(Value::as_str) {
            return m.chars().take(200).collect();
        }
    }
    if s.starts_with('<') { String::new() } else { s.chars().take(150).collect() }
}

/// Percent-encode UTF-8 (giữ A-Z a-z 0-9 - _ . ~).
fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Tên file sub dịch: cạnh `base` (file sub nguồn hoặc video), "<stem gốc không hậu tố ngôn ngữ>.<mã 639-1>.srt".
pub fn translated_path(base: &Path, to: &str) -> PathBuf {
    let stem = base.file_stem().unwrap_or_default().to_string_lossy();
    let stem = match stem.rsplit_once('.') {
        Some((b, suf)) if !b.is_empty() && lang_info(suf).is_some() => b,
        _ => &stem,
    };
    base.with_file_name(format!("{stem}.{}.srt", iso1(to).unwrap_or(to)))
}

/// read_cues → translate_cues → write_srt vào translated_path(src.path, to). Trả về SubTrack của file mới (qua sub_track).
pub fn translate_file(
    tools: &Tools,
    provider: Provider,
    cfg: &ProviderConfig,
    src: &SubTrack,
    to: &str,
    cancel: &AtomicBool,
    on_progress: impl FnMut(f32),
) -> Result<SubTrack, String> {
    let dst = translated_path(&src.path, to);
    let canon = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    if canon(&dst) == canon(&src.path) {
        return Err(format!("{} {}", tr("File dịch sẽ ghi đè file gốc:", "Translation would overwrite the source:"), dst.display()));
    }
    let cues = crate::read_cues(tools, src)?;
    if cues.is_empty() {
        return Err(format!("{} {}", tr("Sub không có dòng chữ nào:", "Subtitle has no text lines:"), src.path.display()));
    }
    let out = translate_cues(provider, cfg, &cues, src.lang.as_deref(), to, cancel, on_progress)?;
    crate::write_srt(&out, &dst).map_err(|e| format!("{} {e}", tr("Không ghi được file sub:", "Cannot write subtitle file:")))?;
    Ok(crate::sub_track(dst))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    fn key_cfg(key: &str) -> ProviderConfig {
        ProviderConfig { api_key: key.into(), ..Default::default() }
    }

    fn body(r: &Req) -> Value {
        serde_json::from_str(r.body.as_deref().unwrap()).unwrap()
    }

    #[test]
    fn provider_tables() {
        let codes: Vec<_> = Provider::ALL.iter().map(|p| p.code()).collect();
        assert_eq!(codes, ["google", "deepl", "google_cloud", "azure", "openai", "gemini", "claude", "local"]);
        for p in Provider::ALL {
            assert_eq!(Provider::from_code(p.code()), Some(p));
            assert!(!p.label().is_empty());
            assert!(p.fields().iter().all(|f| ["api_key", "region", "endpoint", "model"].contains(f)), "{p:?}");
            assert_eq!(p.fields().contains(&"api_key"), !p.key_url().is_empty() || p == P::Local, "{p:?}");
            assert_eq!(p.fields().contains(&"endpoint"), !p.default_endpoint().is_empty(), "{p:?}");
        }
        assert_eq!(Provider::from_code("GOOGLE_CLOUD"), Some(P::GoogleCloud));
        assert_eq!(Provider::from_code("edge"), None); // tạm ẩn
        assert_eq!(Provider::from_code("bing"), None);
        assert_eq!(P::Edge.code(), "edge");
        let kinds: Vec<_> = Provider::ALL.iter().map(|p| p.kind()).collect();
        assert_eq!(kinds, ["free", "mt", "mt", "mt", "llm", "llm", "llm", "local"]);
        assert_eq!(P::Azure.fields(), ["api_key", "region"]);
        assert_eq!(P::Local.default_endpoint(), "http://localhost:11434/v1");
        assert_eq!(P::Claude.default_model(), "claude-opus-5-5");
    }

    #[test]
    fn config_debug_hides_key() {
        let d = format!("{:?}", key_cfg("sk-secret-abcd"));
        assert!(!d.contains("sk-secret") && d.contains("abcd"), "{d}");
    }

    #[test]
    fn resolve_defaults() {
        let c = resolved(P::Local, &ProviderConfig { endpoint: " http://localhost:1234/v1/ ".into(), ..Default::default() });
        assert_eq!((c.endpoint.as_str(), c.model.as_str()), ("http://localhost:1234/v1", ""));
        let c = resolved(P::OpenAi, &ProviderConfig { api_key: " k ".into(), model: "gpt-x".into(), ..Default::default() });
        assert_eq!((c.api_key.as_str(), c.endpoint.as_str(), c.model.as_str()), ("k", "https://api.openai.com/v1", "gpt-x"));
    }

    #[test]
    fn codes() {
        assert_eq!(provider_lang(P::Google, "vie", true), Some("vi"));
        assert_eq!(provider_lang(P::Edge, "eng", true), Some("en"));
        assert_eq!(provider_lang(P::Google, "chi", true), Some("zh-CN"));
        assert_eq!(provider_lang(P::GoogleCloud, "chi", true), Some("zh-CN"));
        assert_eq!(provider_lang(P::Azure, "chi", true), Some("zh-Hans"));
        assert_eq!(provider_lang(P::Azure, "jpn", false), Some("ja"));
        assert_eq!(provider_lang(P::Google, "ger", true), Some("de"));
        assert_eq!(provider_lang(P::Google, "und", true), None);
        // DeepL: đích cần biến thể, nguồn không
        assert_eq!(provider_lang(P::DeepL, "vie", true), Some("VI"));
        assert_eq!(provider_lang(P::DeepL, "eng", true), Some("EN-US"));
        assert_eq!(provider_lang(P::DeepL, "eng", false), Some("EN"));
        assert_eq!(provider_lang(P::DeepL, "por", true), Some("PT-BR"));
        assert_eq!(provider_lang(P::DeepL, "chi", true), Some("ZH-HANS"));
        assert_eq!(provider_lang(P::DeepL, "chi", false), Some("ZH"));
        assert_eq!(provider_lang(P::DeepL, "tha", true), Some("TH"));
        // AI: tên tiếng Anh
        assert_eq!(provider_lang(P::Claude, "vie", true), Some("Vietnamese"));
        assert_eq!(provider_lang(P::Local, "chi", true), Some("Simplified Chinese"));
        assert_eq!(provider_lang(P::Gemini, "chi", false), Some("Chinese"));
        for (c, ..) in LANGS {
            for p in Provider::ALL {
                assert!(provider_lang(p, c, true).is_some() && provider_lang(p, c, false).is_some(), "{p:?} {c}");
            }
        }
    }

    #[test]
    fn encode() {
        assert_eq!(urlencode("a b&c=d\nđ~"), "a%20b%26c%3Dd%0A%C4%91~");
    }

    #[test]
    fn google_parse() {
        let v = parse_google(r#"["Xin chào đằng đó.","Bạn có khỏe không?\nTôi ổn."]"#).unwrap();
        assert_eq!(v, ["Xin chào đằng đó.", "Bạn có khỏe không?\nTôi ổn."]);
        assert_eq!(parse_google(r#"[["Xin chào","en"],["Tạm biệt ","en"]]"#).unwrap(), ["Xin chào", "Tạm biệt"]);
        assert_eq!(parse_google("<html>Sorry</html>"), None);
    }

    #[test]
    fn edge_parse() {
        let s = r#"[{"translations":[{"text":"Xin chào.","to":"vi"}]},{"translations":[{"text":"Khỏe không?\nỔn.","to":"vi"}]}]"#;
        assert_eq!(parse_edge(s).unwrap(), ["Xin chào.", "Khỏe không?\nỔn."]);
        assert_eq!(parse_edge(r#"{"error":{"code":401001,"message":"bad key"}}"#), None);
    }

    #[test]
    fn deepl_req_and_parse() {
        let t = s(&["Hello", "Two\nlines"]);
        let r = deepl_request(&key_cfg("abc:fx"), &t, Some("EN"), "VI");
        assert_eq!(r.url, "https://api-free.deepl.com/v2/translate");
        assert_eq!(r.headers[0], "Authorization: DeepL-Auth-Key abc:fx");
        assert_eq!(body(&r), json!({"text": ["Hello", "Two\nlines"], "target_lang": "VI", "source_lang": "EN", "preserve_formatting": true}));
        let r = deepl_request(&key_cfg("abc"), &t, None, "EN-US");
        assert_eq!(r.url, "https://api.deepl.com/v2/translate");
        assert!(body(&r).get("source_lang").is_none());
        let resp = r#"{"translations":[{"detected_source_language":"EN","text":"Xin chào"},{"detected_source_language":"EN","text":"Hai\ndòng"}]}"#;
        assert_eq!(parse_deepl(resp).unwrap(), ["Xin chào", "Hai\ndòng"]);
        assert_eq!(parse_deepl(r#"{"message":"Quota Exceeded"}"#), None);
    }

    #[test]
    fn gcloud_req_and_parse() {
        let r = gcloud_request(&key_cfg("AIza1"), &s(&["Hi"]), Some("en"), "vi");
        assert_eq!(r.url, GCLOUD_URL);
        assert_eq!(r.headers[0], "X-goog-api-key: AIza1");
        assert_eq!(body(&r), json!({"q": ["Hi"], "target": "vi", "source": "en", "format": "text"}));
        let resp = r#"{"data":{"translations":[{"translatedText":"Chào","detectedSourceLanguage":"en"},{"translatedText":"Hai\ndòng"}]}}"#;
        assert_eq!(parse_gcloud(resp).unwrap(), ["Chào", "Hai\ndòng"]);
        assert_eq!(parse_gcloud(r#"{"error":{"code":400,"message":"API key not valid."}}"#), None);
    }

    #[test]
    fn azure_req() {
        let cfg = ProviderConfig { api_key: "k1".into(), region: "southeastasia".into(), ..Default::default() };
        let r = azure_request(&cfg, &s(&["Hi", "Yo"]), Some("en"), "zh-Hans");
        assert_eq!(r.url, format!("{AZURE_URL}&to=zh-Hans&from=en"));
        assert_eq!(r.headers, ["Ocp-Apim-Subscription-Key: k1", JSON_CT, "Ocp-Apim-Subscription-Region: southeastasia"]);
        assert_eq!(body(&r), json!([{"Text": "Hi"}, {"Text": "Yo"}]));
        let r = azure_request(&key_cfg("k1"), &s(&["Hi"]), None, "vi");
        assert_eq!(r.url, format!("{AZURE_URL}&to=vi"));
        assert_eq!(r.headers.len(), 2);
    }

    #[test]
    fn llm_prompt_shape() {
        let (sys, user) = llm_prompt(&s(&["Prev"]), &s(&["A\nB", "C"]), None, "Vietnamese");
        assert!(sys.contains("to Vietnamese") && sys.contains("auto-detected") && sys.contains("JSON"));
        assert_eq!(serde_json::from_str::<Value>(&user).unwrap(), json!({"context": ["Prev"], "items": ["A\nB", "C"]}));
    }

    #[test]
    fn openai_req_and_parse() {
        let cfg = resolved(P::OpenAi, &key_cfg("sk-1"));
        let r = openai_request(&cfg, "SYS", "USER", Fmt::Schema);
        assert_eq!(r.url, "https://api.openai.com/v1/chat/completions");
        assert_eq!(r.headers, [JSON_CT, "Authorization: Bearer sk-1"]);
        assert_eq!(
            body(&r),
            json!({
                "model": "gpt-6-luna",
                "messages": [{"role": "system", "content": "SYS"}, {"role": "user", "content": "USER"}],
                "response_format": {"type": "json_schema", "json_schema": {"name": "translations", "strict": true, "schema": schema()}}
            })
        );
        assert_eq!(body(&openai_request(&cfg, "", "", Fmt::Object))["response_format"], json!({"type": "json_object"}));
        let local = resolved(P::Local, &ProviderConfig { model: "qwen3:8b".into(), ..Default::default() });
        let r = openai_request(&local, "", "", Fmt::Plain);
        assert_eq!(r.url, "http://localhost:11434/v1/chat/completions");
        assert_eq!(r.headers, [JSON_CT]); // không key → không Authorization
        assert!(body(&r).get("response_format").is_none());

        let resp = r#"{"id":"chatcmpl-1","object":"chat.completion","choices":[{"index":0,"message":{"role":"assistant","content":"{\"translations\":[\"Xin chào\",\"Hai\\ndòng\"]}","refusal":null},"finish_reason":"stop"}]}"#;
        assert_eq!(parse_openai(resp).unwrap(), ["Xin chào", "Hai\ndòng"]);
        let cut = r#"{"choices":[{"message":{"content":"{\"translations\":[\"Xin"},"finish_reason":"length"}]}"#;
        assert!(matches!(parse_openai(cut), Err(Llm::Split(_))));
        let refused = r#"{"choices":[{"message":{"content":null,"refusal":"I can't help"},"finish_reason":"stop"}]}"#;
        assert!(matches!(parse_openai(refused), Err(Llm::Retry(_))));
        assert!(matches!(parse_openai("not json"), Err(Llm::Retry(_))));
    }

    #[test]
    fn sloppy_local_output() {
        // Ollama/LM Studio: rào ```json, <think>, chữ thừa, mảng trần, khoá khác, "\n" dạng chữ
        let fenced = "Here you go:\n```json\n{\"translations\": [\"Một\", \"Hai\"]}\n```\nHope it helps {x}";
        assert_eq!(parse_translations(fenced).unwrap(), ["Một", "Hai"]);
        let think = "<think>The user wants {json}... [maybe]</think>\n{\"translations\":[\"A\"]}";
        assert_eq!(parse_translations(think).unwrap(), ["A"]);
        assert_eq!(parse_translations("[\"A\", \"B\\\\nC\"]").unwrap(), ["A", "B\nC"]);
        assert_eq!(parse_translations("{\"translation\": [\"X\"]}").unwrap(), ["X"]);
        assert_eq!(parse_translations("{\"translations\": [1, 2]}"), None);
        assert_eq!(parse_translations("Xin lỗi, tôi không thể."), None);
        let ollama = r#"{"id":"chatcmpl-42","object":"chat.completion","created":1,"model":"qwen3:8b","system_fingerprint":"fp_ollama","choices":[{"index":0,"message":{"role":"assistant","content":"```json\n{\"translations\":[\"Chào\"]}\n```"},"finish_reason":"stop"}]}"#;
        assert_eq!(parse_openai(ollama).unwrap(), ["Chào"]);
    }

    #[test]
    fn gemini_req_and_parse() {
        let cfg = resolved(P::Gemini, &ProviderConfig { api_key: "AIza2".into(), model: "models/gemini-x".into(), ..Default::default() });
        let r = gemini_request(&cfg, "SYS", "USER");
        assert_eq!(r.url, format!("{GEMINI_URL}/models/gemini-x:generateContent"));
        assert_eq!(r.headers[0], "x-goog-api-key: AIza2");
        let b = body(&r);
        assert_eq!(b["systemInstruction"], json!({"parts": [{"text": "SYS"}]}));
        assert_eq!(b["contents"], json!([{"role": "user", "parts": [{"text": "USER"}]}]));
        assert_eq!(b["generationConfig"]["responseMimeType"], "application/json");
        assert_eq!(b["generationConfig"]["responseSchema"]["properties"]["translations"]["items"]["type"], "STRING");

        let ok = r#"{"candidates":[{"content":{"parts":[{"text":"thinking…","thought":true},{"text":"{\"translations\": [\"Chào\", \"Hai\\ndòng\"]}"}],"role":"model"},"finishReason":"STOP","index":0}],"usageMetadata":{"promptTokenCount":10},"modelVersion":"gemini-3.8-flash"}"#;
        assert_eq!(parse_gemini(ok).unwrap(), ["Chào", "Hai\ndòng"]);
        let cut = r#"{"candidates":[{"content":{"parts":[{"text":"{\"tran"}]},"finishReason":"MAX_TOKENS"}]}"#;
        assert!(matches!(parse_gemini(cut), Err(Llm::Split(_))));
        assert!(matches!(parse_gemini(r#"{"promptFeedback":{"blockReason":"SAFETY"}}"#), Err(Llm::Retry(_))));
        assert!(matches!(parse_gemini(r#"{"candidates":[{"finishReason":"RECITATION"}]}"#), Err(Llm::Retry(_))));

        let models = r#"{"models":[{"name":"models/gemini-3.8-flash","supportedGenerationMethods":["generateContent","countTokens"]},{"name":"models/gemini-embedding-001","supportedGenerationMethods":["embedContent"]}]}"#;
        assert_eq!(parse_gemini_models(models).unwrap(), ["gemini-3.8-flash"]);
    }

    #[test]
    fn model_ids() {
        let ollama = r#"{"object":"list","data":[{"id":"qwen3:8b","object":"model","created":1,"owned_by":"library"},{"id":"gemma3:4b","object":"model"}]}"#;
        assert_eq!(parse_model_ids(ollama).unwrap(), ["qwen3:8b", "gemma3:4b"]);
        assert_eq!(parse_model_ids(r#"{"error":"x"}"#), None);
    }

    #[test]
    fn error_snippets() {
        assert_eq!(snippet(r#"{"error":{"code":400,"message":"API key not valid.","status":"INVALID_ARGUMENT"}}"#), "API key not valid.");
        assert_eq!(snippet(r#"[{"error":{"message":"bad"}}]"#), "bad");
        assert_eq!(snippet(r#"{"message":"Quota Exceeded"}"#), "Quota Exceeded");
        assert_eq!(snippet(r#"{"error":"model 'x' not found"}"#), "model 'x' not found");
        assert_eq!(snippet("<html>x</html>"), "");
        assert!(http_err((456, String::new())).contains("DeepL"));
        assert!(llm_http_err(P::Local, &resolved(P::Local, &ProviderConfig::default()), (CONNECT_FAIL, "curl: (7)".into())).contains("localhost:11434"));
    }

    #[test]
    fn curl_argv_has_no_secrets() {
        let cfg = ProviderConfig { api_key: "SECRET-KEY-123".into(), region: "r".into(), ..Default::default() };
        for r in [
            deepl_request(&cfg, &s(&["x"]), None, "VI"),
            azure_request(&cfg, &s(&["x"]), None, "vi"),
            gcloud_request(&cfg, &s(&["x"]), None, "vi"),
            gemini_request(&resolved(P::Gemini, &cfg), "s", "u"),
            openai_request(&resolved(P::OpenAi, &cfg), "s", "u", Fmt::Schema),
        ] {
            assert!(r.headers.iter().any(|h| h.contains("SECRET-KEY-123")));
            let args = curl_args(&r.url, Some(Path::new("C:/t/h.hdr")), Some(Path::new("C:/t/b.body")), 60);
            let argv: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
            assert!(argv.iter().all(|a| !a.contains("SECRET")), "{argv:?}");
            assert!(argv.windows(2).any(|w| w == ["-H", "@C:/t/h.hdr"]) && argv.windows(2).any(|w| w == ["--data-binary", "@C:/t/b.body"]));
            assert_eq!(argv.last(), Some(&r.url));
        }
        assert!(!curl_args("u", None, None, 5).iter().any(|a| a == "-H" || a == "--data-binary"));
    }

    #[test]
    fn batching() {
        let t = s(&["aaaa", "bb", "cccccc", "d", "e", "f"]);
        assert_eq!(batches(&t, str::len, 6, 100), [0..2, 2..3, 3..6]);
        assert_eq!(batches(&t, str::len, 100, 4), [0..4, 4..6]);
        assert_eq!(batches(&t[..1], str::len, 1, 1), vec![0..1]); // lô 1 phần tử được vượt giới hạn
        assert!(batches(&[], str::len, 10, 10).is_empty());
    }

    #[test]
    fn llm_halving() {
        let t = s(&["a", "b", "c", "d", "e"]);
        // Model "hỏng" khi lô > 2 phần tử: lệch số dòng → thử lại 1 lần → chia đôi.
        let mut calls = Vec::new();
        let out = llm_split(&t, 0..5, &mut |ctx, items| {
            calls.push((ctx.to_vec(), items.to_vec()));
            if items.len() > 2 { Ok(vec!["?".into()]) } else { Ok(items.iter().map(|x| x.to_uppercase()).collect()) }
        })
        .unwrap();
        assert_eq!(out, ["A", "B", "C", "D", "E"]);
        let sizes: Vec<usize> = calls.iter().map(|c| c.1.len()).collect();
        assert_eq!(sizes, [5, 5, 2, 3, 3, 1, 2]);
        assert_eq!(calls[3].0, s(&["a", "b"])); // ngữ cảnh = tối đa 3 dòng nguồn trước lô
        assert_eq!(calls.last().unwrap().0, s(&["a", "b", "c"]));

        // Split: chia ngay không thử lại; Fatal: dừng ngay.
        let mut n = 0;
        let out = llm_split(&t[..2], 0..2, &mut |_, items| {
            n += 1;
            if items.len() > 1 { Err(Llm::Split("long".into())) } else { Ok(items.to_vec()) }
        });
        assert_eq!((out.unwrap().len(), n), (2, 3));
        let mut n = 0;
        let out = llm_split(&t, 0..5, &mut |_, _| {
            n += 1;
            Err(Llm::Fatal("bad key".into()))
        });
        assert_eq!((out.unwrap_err(), n), ("bad key".to_string(), 1));
        // Cue đơn vẫn hỏng sau 2 lần → lỗi
        let out = llm_split(&t[..1], 0..1, &mut |_, _| Err(Llm::Retry("garbage".into())));
        assert_eq!(out.unwrap_err(), "garbage");
    }

    #[test]
    fn empty_cues_untouched_without_network() {
        let cues = vec![Cue { start_ms: 0, end_ms: 1, text: " ".into() }];
        let mut p = Vec::new();
        let cfg = ProviderConfig::default();
        let out = translate_cues(P::Google, &cfg, &cues, None, "vie", &AtomicBool::new(false), |f| p.push(f)).unwrap();
        assert_eq!(out, cues);
        assert_eq!(p, [0.0, 1.0]);
        assert!(translate_cues(P::Google, &cfg, &cues, None, "xyz", &AtomicBool::new(false), |_| {}).is_err());
    }

    #[test]
    fn missing_key_fails_without_network() {
        let cues = vec![Cue { start_ms: 0, end_ms: 1, text: "Hi".into() }];
        for p in [P::DeepL, P::GoogleCloud, P::Azure, P::OpenAi, P::Gemini] {
            let e = translate_cues(p, &ProviderConfig::default(), &cues, None, "vie", &AtomicBool::new(false), |_| {}).unwrap_err();
            assert!(e.contains(p.label()) && e.contains(p.key_url()), "{e}");
        }
        assert_eq!(list_models(P::DeepL, &ProviderConfig::default()), Ok(vec![]));
        assert!(list_models(P::Gemini, &ProviderConfig::default()).is_err());
    }

    #[test]
    fn paths() {
        let p = |b: &str, to: &str| translated_path(Path::new(b), to);
        assert_eq!(p("D:/a/Show.E01.en.srt", "vie"), Path::new("D:/a/Show.E01.vi.srt"));
        assert_eq!(p("D:/a/Show.E01.mkv", "vie"), Path::new("D:/a/Show.E01.vi.srt"));
        assert_eq!(p("D:/a/Show.E01.ass", "jpn"), Path::new("D:/a/Show.E01.ja.srt"));
        assert_eq!(p("Movie.2023.ENG.srt", "chi"), Path::new("Movie.2023.zh.srt"));
        assert_eq!(p("x.vi.srt", "vie"), Path::new("x.vi.srt")); // translate_file từ chối trường hợp này
        // detect_lang (scan) nhận ra hậu tố mới
        for to in ["vie", "eng", "jpn", "chi", "kor", "tha", "ind", "fre", "spa", "ger", "por", "rus"] {
            assert_eq!(crate::sub_track(p("Show.mkv", to)).lang.as_deref(), Some(to), "{to}");
        }
    }

    /// Mạng thật: `cargo test --lib -- --ignored --nocapture smoke_`. Dịch vụ cần key mà không có key (env/Credential Manager) → bỏ qua.
    fn smoke(p: Provider) {
        let cfg = crate::secret::env_config(p);
        if p.kind() != "free" && p != P::Local && cfg.api_key.is_empty() {
            println!("SKIP {}: no key", p.code());
            return;
        }
        if p == P::Local && let Err(e) = list_models(p, &cfg) {
            println!("SKIP local: {e}");
            return;
        }
        let cues: Vec<Cue> = ["Where are you going?", "I'll be back\nbefore dinner.", "Thank you very much."]
            .iter()
            .enumerate()
            .map(|(i, t)| Cue { start_ms: i as i64 * 1000, end_ms: i as i64 * 1000 + 900, text: t.to_string() })
            .collect();
        if p.kind() != "mt" && p.kind() != "free" {
            println!("models: {:?}", list_models(p, &cfg));
        }
        let out = translate_cues(p, &cfg, &cues, Some("eng"), "vie", &AtomicBool::new(false), |_| {}).unwrap();
        println!("{}: {out:#?}", p.label());
        assert_eq!(out.len(), 3);
        assert!(out.iter().zip(&cues).all(|(a, b)| a.start_ms == b.start_ms && a.end_ms == b.end_ms && a.text != b.text));
    }

    #[test]
    #[ignore]
    fn smoke_google() {
        smoke(P::Google);
    }
    #[test]
    #[ignore]
    fn smoke_edge() {
        smoke(P::Edge);
    }
    #[test]
    #[ignore]
    fn smoke_deepl() {
        smoke(P::DeepL);
    }
    #[test]
    #[ignore]
    fn smoke_google_cloud() {
        smoke(P::GoogleCloud);
    }
    #[test]
    #[ignore]
    fn smoke_azure() {
        smoke(P::Azure);
    }
    #[test]
    #[ignore]
    fn smoke_openai() {
        smoke(P::OpenAi);
    }
    #[test]
    #[ignore]
    fn smoke_gemini() {
        smoke(P::Gemini);
    }
    #[test]
    #[ignore]
    fn smoke_claude() {
        smoke(P::Claude);
    }
    #[test]
    #[ignore]
    fn smoke_local() {
        smoke(P::Local);
    }

    /// Đường lỗi thật (key giả, không tốn tiền): `cargo test --lib -- --ignored --nocapture bad_key_`
    #[test]
    #[ignore]
    fn bad_key_errors() {
        let cfg = key_cfg("invalid-test-key");
        for p in [P::DeepL, P::GoogleCloud, P::OpenAi, P::Gemini, P::Claude] {
            let e = test_provider(p, &cfg, "vie").unwrap_err();
            println!("{}: {e}", p.code());
            assert!(!e.contains("invalid-test-key"));
        }
        let e = list_models(P::Claude, &cfg).unwrap_err();
        println!("claude models: {e}");
        let e = test_provider(P::Local, &ProviderConfig { endpoint: "http://localhost:9".into(), model: "m".into(), ..Default::default() }, "vie").unwrap_err();
        println!("local: {e}");
        assert!(e.contains("localhost:9"));
    }
}
