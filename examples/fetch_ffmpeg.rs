//! Tải ffmpeg.exe + ffprobe.exe (bản ghim, kiểm SHA-256) vào src-tauri/ffmpeg để đóng gói vào bộ cài.
//! Chạy tự động trước `tauri build --config src-tauri/tauri.bundle.json`; đã có thì bỏ qua.
use std::path::Path;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src-tauri").join("ffmpeg");
    if dir.join("ffmpeg.exe").is_file() && dir.join("ffprobe.exe").is_file() {
        return;
    }
    let mut last = u64::MAX;
    let r = subadd::update::download_ffmpeg_to(&dir, |got, total| {
        let pct = (got * 100).checked_div(total).unwrap_or(0);
        if pct != last {
            last = pct;
            eprint!("\rffmpeg {pct:>3}%");
        }
    });
    eprintln!();
    if let Err(e) = r {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
