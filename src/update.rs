//! Tự cập nhật qua GitHub Releases (gọi curl.exe có sẵn trong Windows, không thêm dependency).
use crate::tr;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const REPO: &str = "hiimgyn/SubAdd";

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    /// Không có tiền tố "v", vd "1.0.1".
    pub version: String,
    /// Trang release trên GitHub (để mở trình duyệt).
    pub page_url: String,
    /// (tên file, URL tải) của từng asset, vd ("subadd-gui.exe", "https://…").
    pub assets: Vec<(String, String)>,
}

/// Some(release) nếu bản mới nhất trên GitHub mới hơn CARGO_PKG_VERSION. Err = thông báo song ngữ.
pub fn check_latest() -> Result<Option<Release>, String> {
    let rel = fetch_latest(REPO)?;
    Ok(is_newer(&rel.version, env!("CARGO_PKG_VERSION")).then_some(rel))
}

/// Tải asset trùng tên với exe đang chạy rồi thay thế exe (exe cũ đổi thành .old). Trả về đường dẫn exe mới.
pub fn apply(rel: &Release) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let name = exe.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let Some((_, url)) = rel.assets.iter().find(|(n, _)| n.eq_ignore_ascii_case(&name)) else {
        return Err(format!("{} {name}", tr("Bản phát hành không có file", "Release has no file named")));
    };
    let new = with_suffix(&exe, ".new");
    let res = download(url, &new).and_then(|()| verify_exe(&new)).and_then(|()| swap(&exe, &new));
    if res.is_err() {
        let _ = fs::remove_file(&new);
    }
    res.map(|()| exe)
}

/// Chạy lại exe hiện tại với cùng tham số rồi thoát.
pub fn restart() -> ! {
    let spawned = std::env::current_exe().and_then(|exe| Command::new(exe).args(std::env::args_os().skip(1)).spawn());
    std::process::exit(if spawned.is_ok() { 0 } else { 1 })
}

/// Xoá file .old còn sót từ lần cập nhật trước (gọi khi khởi động).
pub fn cleanup_old() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = fs::remove_file(with_suffix(&exe, ".old"));
    }
}

fn fetch_latest(repo: &str) -> Result<Release, String> {
    let fail = tr("Không kiểm tra được bản cập nhật", "Could not check for updates");
    let mut cmd = curl();
    cmd.args(["-fsSL", "--max-time", "10", "-H", "Accept: application/vnd.github+json", "-H", "User-Agent: SubAdd-updater"])
        .arg(format!("https://api.github.com/repos/{repo}/releases/latest"));
    let body = run(cmd).map_err(|e| format!("{fail}: {e}"))?;
    parse_release(&String::from_utf8_lossy(&body)).ok_or_else(|| format!("{fail}: {}", tr("phản hồi không hợp lệ", "invalid response")))
}

fn download(url: &str, dest: &Path) -> Result<(), String> {
    let mut cmd = curl();
    cmd.args(["-fsSL", "--max-time", "300", "-H", "User-Agent: SubAdd-updater", "-o"]).arg(dest).arg(url);
    run(cmd).map(drop).map_err(|e| format!("{}: {e}", tr("Tải bản cập nhật thất bại", "Download failed")))
}

fn curl() -> Command {
    let mut cmd = Command::new("curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// stdout nếu thành công, ngược lại stderr của curl (hoặc lỗi spawn).
fn run(mut cmd: Command) -> Result<Vec<u8>, String> {
    let out = cmd.output().map_err(|e| format!("curl: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = OsString::from(p);
    s.push(suffix);
    s.into()
}

fn verify_exe(p: &Path) -> Result<(), String> {
    let ok = fs::read(p).is_ok_and(|b| b.len() > 100 * 1024 && b.starts_with(b"MZ"));
    if ok { Ok(()) } else { Err(tr("File tải về không hợp lệ", "Downloaded file is invalid").into()) }
}

/// exe → exe.old, new → exe; hoàn tác bước đầu nếu bước hai lỗi. Đổi tên exe đang chạy được phép trên Windows.
fn swap(exe: &Path, new: &Path) -> Result<(), String> {
    let fail = tr("Không thay được file chương trình", "Could not replace the program file");
    let old = with_suffix(exe, ".old");
    let _ = fs::remove_file(&old);
    fs::rename(exe, &old).map_err(|e| format!("{fail}: {e}"))?;
    fs::rename(new, exe).map_err(|e| {
        let _ = fs::rename(&old, exe);
        format!("{fail}: {e}")
    })
}

/// So sánh semver major.minor.patch; "1.0.0-beta" < "1.0.0".
fn is_newer(latest: &str, current: &str) -> bool {
    fn key(v: &str) -> (u64, u64, u64, bool) {
        let (core, pre) = v.split_once('-').map_or((v, None), |(c, p)| (c, Some(p)));
        let mut n = core.split('.').map(|x| x.trim().parse().unwrap_or(0));
        (n.next().unwrap_or(0), n.next().unwrap_or(0), n.next().unwrap_or(0), pre.is_none())
    }
    key(latest) > key(current)
}

// ponytail: hand-rolled extractor that only reads string-valued fields by nesting depth.
// Enough for /releases/latest; switch to serde_json if the API usage grows.
fn parse_release(json: &str) -> Option<Release> {
    let (mut tag, mut page, mut assets, mut name) = (None, None, Vec::new(), None);
    for (depth, key, val) in string_fields(json) {
        match (depth, key.as_str()) {
            // depth 1 = release object; depth 3 = object inside "assets": [ … ]
            (1, "tag_name") => tag = Some(val),
            (1, "html_url") => page = Some(val),
            (3, "name") => name = Some(val),
            (3, "browser_download_url") => assets.push((name.take()?, val)),
            _ => {}
        }
    }
    let tag = tag?;
    Some(Release { version: tag.strip_prefix('v').unwrap_or(&tag).to_string(), page_url: page?, assets })
}

/// Mọi cặp `"key": "string"` kèm độ sâu lồng `{`/`[` của chúng.
fn string_fields(json: &str) -> Vec<(usize, String, String)> {
    let (mut out, mut depth, mut key) = (Vec::new(), 0usize, None);
    let mut it = json.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '{' | '[' => (depth, key) = (depth + 1, None),
            '}' | ']' => (depth, key) = (depth.saturating_sub(1), None),
            ',' => key = None,
            '"' => {
                let s = read_string(&mut it);
                while it.next_if(|c| c.is_whitespace()).is_some() {}
                if it.next_if_eq(&':').is_some() {
                    key = Some(s);
                } else if let Some(k) = key.take() {
                    out.push((depth, k, s));
                }
            }
            _ => {}
        }
    }
    out
}

/// Đọc phần còn lại của chuỗi JSON (sau dấu `"` mở), giải mã escape.
fn read_string(it: &mut impl Iterator<Item = char>) -> String {
    let mut s = String::new();
    let mut pending: Option<u16> = None; // nửa đầu của cặp surrogate \uD83D\uDE00
    while let Some(c) = it.next() {
        let unit = match c {
            '"' => break,
            '\\' => match it.next() {
                Some('u') => Some(u16::from_str_radix(&it.by_ref().take(4).collect::<String>(), 16).unwrap_or(0xFFFD)),
                Some('n') => Some(b'\n' as u16),
                Some('t') => Some(b'\t' as u16),
                Some('r') => Some(b'\r' as u16),
                Some('b') => Some(8),
                Some('f') => Some(12),
                Some(other) => {
                    s.push(other); // \" \\ \/
                    None
                }
                None => break,
            },
            _ => {
                if pending.take().is_some() {
                    s.push('\u{FFFD}');
                }
                s.push(c);
                None
            }
        };
        let Some(u) = unit else { continue };
        let units: Vec<u16> = pending.take().into_iter().chain([u]).collect();
        if (0xD800..0xDC00).contains(&u) {
            pending = Some(u);
            continue;
        }
        s.extend(char::decode_utf16(units).map(|r| r.unwrap_or('\u{FFFD}')));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    // Hình dạng thật của https://api.github.com/repos/{repo}/releases/latest (rút gọn).
    const FIXTURE: &str = r#"{
  "url": "https://api.github.com/repos/hiimgyn/SubAdd/releases/1",
  "assets_url": "https://api.github.com/repos/hiimgyn/SubAdd/releases/1/assets",
  "html_url": "https://github.com/hiimgyn/SubAdd/releases/tag/v1.2.3",
  "id": 1,
  "author": {
    "login": "hiimgyn",
    "html_url": "https://github.com/hiimgyn",
    "type": "User",
    "site_admin": false
  },
  "tag_name": "v1.2.3",
  "target_commitish": "main",
  "name": "SubAdd \"Hot\" fix \\ 1.2.3",
  "draft": false,
  "prerelease": false,
  "assets": [
    {
      "url": "https://api.github.com/repos/hiimgyn/SubAdd/releases/assets/10",
      "id": 10,
      "name": "subadd-gui.exe",
      "label": null,
      "uploader": { "login": "hiimgyn", "html_url": "https://github.com/hiimgyn" },
      "content_type": "application/x-msdownload",
      "size": 4000000,
      "browser_download_url": "https://github.com/hiimgyn/SubAdd/releases/download/v1.2.3/subadd-gui.exe"
    },
    {
      "url": "https://api.github.com/repos/hiimgyn/SubAdd/releases/assets/11",
      "name": "subadd.exe",
      "label": "",
      "uploader": { "login": "hiimgyn" },
      "browser_download_url": "https:\/\/github.com\/hiimgyn\/SubAdd\/releases\/download\/v1.2.3\/subadd.exe"
    }
  ],
  "tarball_url": "https://api.github.com/repos/hiimgyn/SubAdd/tarball/v1.2.3",
  "body": "Sửa lỗi \u0111\u1ea1i \ud83d\ude00 \"quoted\"\r\n- html_url: \"x\"",
  "reactions": { "url": "https://api.github.com/x", "total_count": 1 }
}"#;

    #[test]
    fn parses_release_fixture() {
        let r = parse_release(FIXTURE).unwrap();
        assert_eq!(r.version, "1.2.3");
        assert_eq!(r.page_url, "https://github.com/hiimgyn/SubAdd/releases/tag/v1.2.3");
        assert_eq!(
            r.assets,
            vec![
                ("subadd-gui.exe".into(), "https://github.com/hiimgyn/SubAdd/releases/download/v1.2.3/subadd-gui.exe".into()),
                ("subadd.exe".into(), "https://github.com/hiimgyn/SubAdd/releases/download/v1.2.3/subadd.exe".into()),
            ]
        );
        // tag không có "v"
        let r = parse_release(&FIXTURE.replace(r#""tag_name": "v1.2.3""#, r#""tag_name": "1.2.3""#)).unwrap();
        assert_eq!(r.version, "1.2.3");
        assert!(parse_release("{}").is_none());
        assert!(parse_release("<html>404</html>").is_none());
    }

    #[test]
    fn decodes_escapes() {
        let f = string_fields(FIXTURE);
        let get = |k: &str| f.iter().find(|(d, key, _)| *d == 1 && key == k).unwrap().2.clone();
        assert_eq!(get("name"), r#"SubAdd "Hot" fix \ 1.2.3"#);
        assert_eq!(get("body"), "Sửa lỗi đại 😀 \"quoted\"\r\n- html_url: \"x\"");
    }

    #[test]
    fn version_compare() {
        for (a, b, newer) in [
            ("1.0.1", "1.0.0", true),
            ("1.0.0", "1.0.1", false),
            ("1.10.0", "1.9.0", true),
            ("2.0.0", "1.99.99", true),
            ("1.0.0", "1.0.0", false),
            ("1.0.0", "1.0.0-beta", true),
            ("1.0.0-beta", "1.0.0", false),
            ("1.0.1-beta", "1.0.0", true),
        ] {
            assert_eq!(is_newer(a, b), newer, "{a} vs {b}");
        }
    }

    #[test]
    fn swap_and_rollback() {
        let dir = std::env::temp_dir().join(format!("subadd-update-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (exe, new) = (dir.join("app.exe"), dir.join("app.exe.new"));
        let old = with_suffix(&exe, ".old");
        fs::write(&old, "stale").unwrap();
        fs::write(&exe, "v1").unwrap();
        fs::write(&new, "v2").unwrap();

        swap(&exe, &new).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "v2");
        assert_eq!(fs::read_to_string(&old).unwrap(), "v1");
        assert!(!new.exists());

        // .new thiếu → bước hai lỗi → exe được khôi phục
        assert!(swap(&exe, &new).is_err());
        assert_eq!(fs::read_to_string(&exe).unwrap(), "v2");

        // verify_exe: quá nhỏ / sai magic / hợp lệ
        assert!(verify_exe(&exe).is_err());
        let mut big = b"MZ".to_vec();
        big.resize(200 * 1024, 0);
        fs::write(&new, &big).unwrap();
        assert!(verify_exe(&new).is_ok());
        big[0] = b'X';
        fs::write(&new, &big).unwrap();
        assert!(verify_exe(&new).is_err());

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore = "network"]
    fn smoke_fetch_latest() {
        let r = fetch_latest("BurntSushi/ripgrep").unwrap();
        println!("ripgrep latest: {} ({} assets) {}", r.version, r.assets.len(), r.page_url);
        assert!(r.page_url.contains("/releases/tag/"));
        assert!(!r.assets.is_empty());
        assert!(fetch_latest("hiimgyn/definitely-not-a-repo-404").is_err());
    }
}
