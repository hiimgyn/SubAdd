<p align="center">
  <img src="docs/brand/banner.png" alt="SubAdd — gắn phụ đề mềm hàng loạt" width="100%">
</p>

<p align="center">
  <b>Thả cả mùa phim vào. Nhận lại từng tập đã có sẵn phụ đề.</b><br>
  Công cụ gắn phụ đề mềm hàng loạt cho Windows, chạy bằng ffmpeg.
</p>

<p align="center">
  <a href="https://github.com/hiimgyn/SubAdd/releases/latest"><img src="https://img.shields.io/github/v/release/hiimgyn/SubAdd?color=8A6BDD&label=t%E1%BA%A3i%20v%E1%BB%81" alt="Bản mới nhất"></a>
  <img src="https://img.shields.io/badge/n%E1%BB%81n%20t%E1%BA%A3ng-Windows%2010%20%7C%2011-B9A3F5" alt="Windows 10 | 11">
  <a href="LICENSE"><img src="https://img.shields.io/badge/gi%E1%BA%A5y%20ph%C3%A9p-GPL--3.0-7B5BD6" alt="GPL-3.0"></a>
  <a href="README.md"><img src="https://img.shields.io/badge/English-read-E06C8A" alt="English"></a>
</p>

<p align="center">
  <img src="docs/screenshots/main-vi.png" alt="Cửa sổ chính SubAdd" width="92%">
</p>

## Vì sao là SubAdd

Bạn có một thư mục phim và một thư mục phụ đề. Tự ghép từng cặp, gõ lệnh ffmpeg mười mấy lần
rồi cầu cho dấu tiếng Việt không bị lỗi: mệt. SubAdd làm tất cả chỉ với một lần kéo thả và
**không encode lại**. Hình và tiếng được chép nguyên vẹn vào MKV, phụ đề thành các track bật/tắt được.

## Tính năng

| | |
|---|---|
| **Nhận diện tập thông minh** | Đọc được `S01E05`, `1x05`, `EP05`, `E05`, `Tập 5`, `第5話` và số đứng cuối tên. Không có số thì ghép theo thứ tự A→Z. File nằm ở thư mục nào cũng được, lẫn lộn cũng được. |
| **Xem trước khi ghép** | Mỗi tập hiện ảnh thu nhỏ và các phụ đề sẽ được gắn. Bỏ chọn, gỡ hay gắn file khác trước khi chạy. |
| **Xem nhanh** | Xem bất kỳ khung hình nào có phụ đề vẽ sẵn, tua bằng phím và đọc danh sách lời thoại bên cạnh. |
| **Chỉnh lệch giờ** | Phụ đề nhanh hay chậm? Dời từng 0,1 s hoặc 1 s và thấy kết quả ngay. |
| **Dịch phụ đề** | Tạo track ngôn ngữ mới từ phụ đề có sẵn (file hoặc track trong video) bằng Google Translate miễn phí, hoặc DeepL, Google Cloud, Azure, OpenAI, Gemini, Claude, hay **AI chạy trên máy** (Ollama, LM Studio). |
| **Không mất chất lượng, rất nhanh** | Chép luồng: tập 700 MB chỉ mất vài giây. Giữ lại track âm thanh và phụ đề sẵn có. |
| **Chăm chút từng chi tiết** | Nhận ngôn ngữ từ tên file (`.vi.srt`, `.eng.ass`…), sửa phụ đề tiếng Việt mã CP1258 cũ, nhận cả file SRT bị mất đuôi, đặt ngôn ngữ bạn chọn làm track mặc định. |
| **27 định dạng video** | mkv, mp4, m4v, mov, avi, wmv, webm, ts, m2ts, mpg, vob, flv, rmvb, 3gp… Phụ đề: srt, ass, ssa, vtt, sup (PGS), idx/sub (VobSub). |
| **Song ngữ** | Tiếng Việt và English, đổi bất cứ lúc nào. |
| **Tự cập nhật** | Kiểm tra GitHub Releases khi mở app, cập nhật bằng một cú bấm. |

## Ảnh chụp

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/preview.png" alt="Xem nhanh và chỉnh lệch giờ"><br><sub><b>Xem nhanh</b>: khung hình thật, phụ đề thật, chỉnh lệch giờ và danh sách lời thoại.</sub></td>
    <td width="50%"><img src="docs/screenshots/translate.png" alt="Dịch phụ đề"><br><sub><b>Dịch phụ đề</b>: miễn phí, dịch máy, AI đám mây hay AI cục bộ.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/running.png" alt="Đang ghép"><br><sub><b>Ghép hàng loạt</b>: tiến độ từng tập, huỷ bất cứ lúc nào.</sub></td>
    <td width="50%"><img src="docs/screenshots/done.png" alt="Hoàn tất"><br><sub><b>Hoàn tất</b>: 12 tập, không encode lại.</sub></td>
  </tr>
</table>

## Cài đặt

1. Tải ở trang [**Releases**](https://github.com/hiimgyn/SubAdd/releases/latest):
   - `SubAdd_x.y.z_x64-setup.exe`: bộ cài, **có sẵn ffmpeg**: cài cho riêng bạn (không cần quyền admin) hoặc cho mọi người vào Program Files, **hoặc**
   - `subadd-gui.exe`: bản portable, chạy luôn.
   - `subadd.exe`: bản dòng lệnh (tuỳ chọn).
2. Mở app. Bộ cài đã kèm ffmpeg. **Bản portable chưa có ffmpeg?** SubAdd đề nghị tải giúp bạn (~120 MB, ffmpeg 9.1 của gyan.dev,
   ghim phiên bản và kiểm SHA-256) vào `%LOCALAPPDATA%\SubAdd\ffmpeg`. Bản CLI tự tải luôn.
   Máy đã có ffmpeg trong `PATH` hoặc cạnh file exe thì dùng luôn bản đó.

Cần Windows 10/11 có WebView2 (Windows 11 và Windows 10 cập nhật đều có sẵn).

## Cách dùng

1. **Kéo thả** thư mục phim và thư mục phụ đề vào cửa sổ (hoặc bấm **Thêm**). Thả lên icon
   SubAdd cũng được.
2. **Kiểm tra** cặp ghép. Biểu tượng con mắt để xem nhanh, đồng hồ để chỉnh lệch giờ,
   <kbd>文A</kbd> để dịch.
3. Bấm **Bắt đầu**. File xuất nằm trong thư mục `subbed` cạnh video, hoặc thư mục bạn chọn.

## Dịch vụ dịch

| Dịch vụ | Key | Ghi chú |
|---|---|---|
| Google Translate | không cần | Miễn phí, endpoint không chính thức, có thể bị giới hạn lượt. |
| DeepL | [DeepL API](https://www.deepl.com/your-account/keys) | Dùng được cả key Free và Pro. |
| Google Cloud Translation | [API key](https://console.cloud.google.com/apis/credentials) | |
| Microsoft Azure Translator | key + vùng | |
| OpenAI | [API key](https://platform.openai.com/api-keys) | Dùng được mọi endpoint tương thích OpenAI. |
| Google Gemini | [API key](https://aistudio.google.com/apikey) | |
| Anthropic Claude | [API key](https://platform.claude.com/settings/keys) | Hoặc không cần key sau khi chạy `ant auth login`. |
| AI cục bộ | không cần | Ollama (`http://localhost:11434/v1`) hoặc LM Studio (`http://localhost:1234/v1`). Dữ liệu không rời khỏi máy. |

API key được lưu trong **Windows Credential Manager**. Key không bao giờ được ghi vào file cài đặt,
không truyền qua dòng lệnh và không hiện lại trên giao diện.

## Dòng lệnh

```text
subadd <thư mục/file…> [-o thư_mục_xuất] [-l vie] [-r] [--overwrite] [--no-default] [--dry-run]
       [--translate eng [--provider google|deepl|google_cloud|azure|openai|gemini|claude|local]]
```

```powershell
# Xem cách ghép tập mà không ghi gì cả
subadd "D:\Phim" "D:\Phim\Subs" --dry-run

# Ghép, đồng thời thêm track tiếng Anh dịch bằng AI cục bộ
subadd "D:\Phim" -l vie --translate eng --provider local

# Lưu API key (đọc từ stdin, không bao giờ từ tham số)
"sk-..." | subadd --set-key openai
```

Chạy `subadd --help` để xem đủ tuỳ chọn và biến môi trường.

## Build từ mã nguồn

```powershell
# Rust 1.85+ (edition 2024), Node.js 18+
cargo test --workspace                       # test thư viện, CLI, end-to-end (cần ffmpeg)
cargo build --release -p subadd              # CLI  -> target\release\subadd.exe
npx @tauri-apps/cli@2 build --config src-tauri/tauri.bundle.json
                                             # GUI  -> target\release\subadd-gui.exe + bộ cài (kèm ffmpeg)
```

Giao diện là HTML/CSS/JS thuần trong `ui/`. Mở `ui/index.html` qua static server bất kỳ để sửa
giao diện với backend giả lập, không cần build Rust.

## Giấy phép

[GPL-3.0](LICENSE) © hiimgyn. Icon: [Lucide](https://lucide.dev) (ISC).
Bộ cài kèm [FFmpeg](https://ffmpeg.org) 9.1 (GPL-3.0, bản build và mã nguồn: [gyan.dev](https://www.gyan.dev/ffmpeg/builds/)).
