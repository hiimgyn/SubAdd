# SubAdd GUI — hợp đồng backend ↔ frontend (Tauri 2.13)

Bố cục repo:

```
Cargo.toml            workspace (members ".", "src-tauri") + crate lib/CLI `subadd`
src/                  thư viện lõi + CLI
src-tauri/            crate `subadd-gui` (Tauri backend) — dùng `subadd = { path = ".." }`
ui/                   frontend tĩnh (HTML/CSS/JS thuần, ES modules, KHÔNG bundler/npm)
ui/assets/            logo, minh hoạ (SVG)
```

Frontend gọi backend qua `window.__TAURI__` (`app.withGlobalTauri = true`):
`const { invoke } = window.__TAURI__.core; const { listen } = window.__TAURI__.event;`
Khi mở `ui/index.html` trong trình duyệt thường (không có `__TAURI__`), frontend dùng `ui/mock.js` mô phỏng đúng hợp đồng này.

Mọi tên field JSON dưới đây là **snake_case**. Đường dẫn là chuỗi tuyệt đối.

## AppState (mọi lệnh thay đổi trạng thái đều trả về AppState đầy đủ)

```jsonc
{
  "version": "1.0.0",
  "ui_lang": "vi",                       // "vi" | "en"
  "inputs": ["D:\\Anime\\Show"],
  "recursive": false,
  "counts": { "videos": 12, "subs": 13 },
  "mode": "episode",                     // "episode" | "sorted"
  "mode_label": "số tập",                // đã dịch theo ui_lang
  "jobs": [{
    "video": "D:\\Anime\\Show\\Show - 01.mkv",
    "name": "Show - 01.mkv",
    "enabled": true,
    "subs": [{
      "path": "D:\\Anime\\Subs\\Show.E01.vi.srt",
      "name": "Show.E01.vi.srt",
      "lang": "vie",                     // null nếu không rõ
      "lang_title": "Tiếng Việt",        // null nếu không rõ
      "charenc": null,                   // vd "CP1258"
      "offset_ms": 0,
      "kind": "text"                     // "text" | "image" (sup/idx)
    }],
    "output": "D:\\Anime\\Show\\subbed\\Show - 01.mkv",
    "status": { "kind": "pending" }      // xem JobStatus
  }],
  "unmatched_videos": ["…"],
  "unmatched_subs": ["…"],
  "unreadable": ["…"],
  "options": {
    "lang": "vie", "lang_title": "Tiếng Việt",
    "out_dir": null,                     // null = "<thư mục video>\\subbed"
    "existing": "skip",                  // "skip" | "overwrite"
    "set_default": true
  },
  "translate": {
    "provider": "google", "to": "vie",
    "providers": [{                      // theo thứ tự hiển thị
      "code": "deepl",                   // google | deepl | google_cloud | azure | openai | gemini | claude | local
      "label": "DeepL",
      "kind": "mt",                      // "free" (không key) | "mt" (dịch máy, có key) | "llm" (AI, có key) | "local" (AI cục bộ)
      "fields": ["api_key"],             // ô cần nhập: api_key | region | endpoint | model
      "has_key": true, "key_hint": "••••3f:fx",   // KHÔNG BAO GIỜ trả key thật
      "region": "", "endpoint": "", "model": "",
      "default_endpoint": "", "default_model": "",
      "key_url": "https://www.deepl.com/your-account/keys"  // nơi lấy key ("" nếu không cần)
    }]
  },
  "tools": { "ok": true, "message": null, "downloading": null },  // ok=false → message giải thích thiếu ffmpeg; downloading = 0..1 khi đang tự tải
  "running": false,                      // đang ghép
  "translating": false                   // đang dịch
}
```

JobStatus: `{"kind":"pending"}` · `{"kind":"running","progress":0.42}` · `{"kind":"done","output":"…"}` ·
`{"kind":"skipped","message":"…"}` · `{"kind":"failed","message":"…"}` · `{"kind":"cancelled"}`

## Lệnh (`invoke(name, args)`; tham số camelCase theo quy ước Tauri: `jobIndex`, `subIndex`, `offsetMs`…)

| Lệnh | Tham số | Trả về |
|---|---|---|
| `get_state` | – | AppState |
| `download_ffmpeg` | – | AppState ngay; tải nền, tiến độ qua sự kiện `state` (`tools.downloading`), xong thì `tools.ok` |
| `add_paths` | `paths: string[]` | AppState |
| `pick_folders` / `pick_files` | – | AppState (hộp thoại hệ thống, rồi thêm) |
| `clear_inputs` | – | AppState |
| `set_recursive` | `value: bool` | AppState |
| `set_job_enabled` | `jobIndex, enabled` | AppState |
| `set_all_enabled` | `enabled` | AppState |
| `remove_sub` | `jobIndex, subIndex` | AppState (sub về `unmatched_subs`) |
| `attach_sub` | `jobIndex, path` | AppState (lấy từ unmatched hoặc job khác) |
| `set_sub_offset` | `jobIndex, subIndex, offsetMs` | AppState |
| `set_options` | `options: {lang?, out_dir?, existing?, set_default?}` (chỉ field có mặt; `out_dir: ""` = mặc định) | AppState |
| `pick_out_dir` | – | AppState |
| `set_ui_lang` | `lang: "vi"\|"en"` | AppState |
| `set_translate` | `provider?: Provider::code (google, deepl, google_cloud, azure, openai, gemini, claude, local), to?: string (639-2)` | AppState |
| `set_provider_config` | `provider, apiKey?, region?, endpoint?, model?` (chỉ field có mặt; `apiKey: ""` = xoá key) | AppState — key cất trong Windows Credential Manager, phần còn lại trong settings |
| `list_models` | `provider` | `string[]` (AI/LLM: lấy danh sách model từ dịch vụ/máy chủ cục bộ) |
| `test_provider` | `provider` | `string` — bản dịch câu mẫu sang `translate.to`; reject với thông điệp lỗi |
| `start` | – | AppState (`running=true`; tiến độ qua sự kiện) |
| `cancel` | – | () — huỷ ghép hoặc dịch đang chạy |
| `translate` | `jobIndexes: number[] \| null` (null = mọi job bật) | AppState (`translating=true`) |
| `thumbnail` | `jobIndex` | `string` data URL PNG (rộng 320, khung ở ~15% thời lượng; backend cache) |
| `video_info` | `jobIndex` | `{ "duration": number \| null }` |
| `preview` | `jobIndex, subIndex: number\|null, at: number` (giây) | `string` data URL PNG (rộng ≤ 960, đã in sub + offset) |
| `sub_cues` | `jobIndex, subIndex` | `[{start_ms, end_ms, text}]` (đã áp offset) |
| `languages` | – | `[{code:"vie", title:"Tiếng Việt"}, …]` (danh sách ngôn ngữ hỗ trợ, đã dịch) |
| `open_path` | `path` | () — mở thư mục/tệp trong Explorer |
| `open_url` | `url` | () |
| `check_update` | – | `{version, page_url} \| null` |
| `apply_update` | – | () — tải, thay exe, khởi động lại; lỗi → reject với thông điệp |

Lỗi: lệnh reject với chuỗi thông điệp đã dịch theo `ui_lang`.

## Sự kiện (`listen(name, e => e.payload)`)

| Sự kiện | Payload |
|---|---|
| `state` | AppState — phát khi trạng thái đổi ngoài một lệnh (kết thúc ghép/dịch, sub dịch xong được gắn vào job) |
| `job-status` | `{ "job_index": 3, "status": JobStatus }` — tiến độ ghép (tần suất cao) |
| `translate-status` | `{ "job_index": 3, "kind": "running"\|"done"\|"failed"\|"skipped", "progress": 0.5, "message": null }` |
| `update-available` | `{version, page_url}` — backend tự kiểm tra lúc khởi động |

Kéo thả: frontend nghe `window.__TAURI__.webview.getCurrentWebview().onDragDropEvent` (type `enter`/`over`/`drop`/`leave`; `drop` có `paths`) rồi gọi `add_paths`.
Cửa sổ: không viền, trong suốt, hiệu ứng acrylic; frontend tự vẽ title bar (`data-tauri-drag-region`, nút thu nhỏ/phóng to/đóng qua `window.__TAURI__.window.getCurrentWindow()`).
