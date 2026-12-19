//! API key trong Windows Credential Manager (keyring: service "SubAdd", user = mã dịch vụ). Không bao giờ ghi key ra log/file.
use crate::translate::{Provider, ProviderConfig};

const SERVICE: &str = "SubAdd";

fn entry(user: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, user).map_err(|e| format!("{} {e}", crate::tr("Không mở được Credential Manager:", "Cannot open Credential Manager:")))
}

fn load(user: &str) -> Option<String> {
    entry(user).ok()?.get_password().ok().filter(|k| !k.is_empty())
}

/// key "" (sau trim) = xoá.
fn save(user: &str, key: &str) -> Result<(), String> {
    let e = entry(user)?;
    let res = match key.trim() {
        "" => e.delete_credential().or_else(|e| if matches!(e, keyring::Error::NoEntry) { Ok(()) } else { Err(e) }),
        k => e.set_password(k),
    };
    res.map_err(|e| format!("{} {e}", crate::tr("Không lưu được API key:", "Cannot save API key:")))
}

pub fn load_key(provider: Provider) -> Option<String> {
    load(provider.code())
}

/// Lưu key (đã trim); "" = xoá.
pub fn save_key(provider: Provider, key: &str) -> Result<(), String> {
    save(provider.code(), key)
}

/// "••••" + 4 ký tự cuối (để GUI hiển thị, không lộ key). "" nếu không có key.
pub fn key_hint(key: &str) -> String {
    let n = key.chars().count();
    if n == 0 { String::new() } else { format!("••••{}", key.chars().skip(n.saturating_sub(4)).collect::<String>()) }
}

/// Cấu hình cho CLI: key trong Credential Manager, biến môi trường ghi đè (key, region, endpoint, model).
pub fn env_config(provider: Provider) -> ProviderConfig {
    let env = |names: &[&str]| names.iter().find_map(|n| std::env::var(n).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()));
    let (key, region, endpoint, model): (&[&str], &[&str], &[&str], &[&str]) = match provider {
        Provider::DeepL => (&["DEEPL_API_KEY"], &[], &[], &[]),
        Provider::GoogleCloud => (&["GOOGLE_API_KEY"], &[], &[], &[]),
        Provider::Azure => (&["AZURE_TRANSLATOR_KEY"], &["AZURE_TRANSLATOR_REGION"], &[], &[]),
        Provider::OpenAi => (&["OPENAI_API_KEY"], &[], &["OPENAI_BASE_URL"], &["OPENAI_MODEL"]),
        Provider::Gemini => (&["GEMINI_API_KEY", "GOOGLE_GEMINI_API_KEY"], &[], &[], &["GEMINI_MODEL"]),
        Provider::Claude => (&["ANTHROPIC_API_KEY"], &[], &[], &["ANTHROPIC_MODEL"]),
        Provider::Local => (&[], &[], &["SUBADD_LOCAL_ENDPOINT"], &["SUBADD_LOCAL_MODEL"]),
        Provider::Google | Provider::Edge => (&[], &[], &[], &[]),
    };
    ProviderConfig {
        api_key: env(key).or_else(|| load_key(provider)).unwrap_or_default(),
        region: env(region).unwrap_or_default(),
        endpoint: env(endpoint).unwrap_or_default(),
        model: env(model).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint() {
        assert_eq!(key_hint("abcdef-123:fx"), "••••3:fx");
        assert_eq!(key_hint("ab"), "••••ab");
        assert_eq!(key_hint(""), "");
        assert_eq!(key_hint("xxđặcbiệt"), "••••biệt");
    }

    /// Credential Manager thật: `cargo test --lib -- --ignored keyring_roundtrip`
    #[test]
    #[ignore]
    fn keyring_roundtrip() {
        let user = "subadd-selftest";
        save(user, "  dummy-key-1234 ").unwrap();
        assert_eq!(load(user).as_deref(), Some("dummy-key-1234"));
        save(user, "").unwrap();
        assert_eq!(load(user), None);
        save(user, "").unwrap(); // xoá khi không có = OK
    }
}
