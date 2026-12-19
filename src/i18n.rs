//! Đa ngôn ngữ (vi/en). Chuỗi viết tại chỗ: `tr("Bắt đầu ghép", "Start")` — không bảng key.
//! Câu có tham số: `format!("{} {n}", tr("Xong:", "Done:"))` hoặc `match lang() { … }`.
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Vi,
    En,
}

static CURRENT: AtomicU8 = AtomicU8::new(0); // 0 = Vi, 1 = En

pub fn set_lang(l: Lang) {
    CURRENT.store(l as u8, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if CURRENT.load(Ordering::Relaxed) == 1 { Lang::En } else { Lang::Vi }
}

pub fn tr(vi: &'static str, en: &'static str) -> &'static str {
    match lang() {
        Lang::Vi => vi,
        Lang::En => en,
    }
}

impl Lang {
    /// "vi" / "en" (dùng cho cờ CLI và lưu cài đặt).
    pub fn code(self) -> &'static str {
        match self {
            Lang::Vi => "vi",
            Lang::En => "en",
        }
    }
    pub fn from_code(s: &str) -> Option<Lang> {
        match s.to_ascii_lowercase().as_str() {
            "vi" | "vie" => Some(Lang::Vi),
            "en" | "eng" => Some(Lang::En),
            _ => None,
        }
    }
}

/// Ngôn ngữ giao diện Windows: tiếng Việt → Vi, còn lại → En.
pub fn system_lang() -> Lang {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        // LANGID: 10 bit thấp là ngôn ngữ chính; 0x2A = tiếng Việt.
        if unsafe { GetUserDefaultUILanguage() } & 0x3FF == 0x2A { Lang::Vi } else { Lang::En }
    }
    #[cfg(not(windows))]
    {
        if std::env::var("LANG").is_ok_and(|l| l.starts_with("vi")) { Lang::Vi } else { Lang::En }
    }
}
