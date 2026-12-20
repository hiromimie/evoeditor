//! ファイルのパスと `file:` の URI の変換 (04 §11.2)。

use std::path::{Path, PathBuf};

fn encode(out: &mut String, s: &str) {
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
}

fn decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// 絶対パスを `file:` の URI にする。
pub fn path_to_uri(path: &Path) -> String {
    let s = path.to_string_lossy();
    let mut out = String::from("file://");
    if cfg!(windows) {
        let s = s.replace('\\', "/");
        // `\\?\C:\...` と `\\?\UNC\server\...` の形を普通の形にする
        let s = s
            .strip_prefix("//?/UNC/")
            .map(|r| format!("//{r}"))
            .or_else(|| s.strip_prefix("//?/").map(str::to_string))
            .unwrap_or(s);
        if let Some(unc) = s.strip_prefix("//") {
            // \\server\share\... は file://server/share/...
            let (host, rest) = unc.split_once('/').unwrap_or((unc, ""));
            encode(&mut out, host);
            out.push('/');
            encode(&mut out, rest);
        } else {
            // C:/x は file:///C:/x (ドライブの `:` はそのまま)
            out.push('/');
            if let Some((drive, rest)) = s.split_once(':')
                && drive.len() == 1
            {
                out.push_str(drive);
                out.push(':');
                encode(&mut out, rest);
            } else {
                encode(&mut out, &s);
            }
        }
    } else {
        encode(&mut out, &s);
    }
    out
}

/// `file:` の URI をパスにする。`file:` でなければ `None`。
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri
        .strip_prefix("file://")
        .or_else(|| uri.strip_prefix("FILE://"))?;
    let i = rest.find('/')?;
    let (host, path) = (&rest[..i], &rest[i..]);
    let path = decode(path)?;
    if cfg!(windows) {
        if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
            let host = decode(host)?;
            return Some(PathBuf::from(format!(
                "\\\\{host}{}",
                path.replace('/', "\\")
            )));
        }
        // /C:/x や /c%3A/x
        let p = path.strip_prefix('/').unwrap_or(&path);
        Some(PathBuf::from(p.replace('/', "\\")))
    } else {
        if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
            return None;
        }
        Some(PathBuf::from(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn unix_paths() {
        let p = Path::new("/home/a b/日本.rs");
        let u = path_to_uri(p);
        assert_eq!(u, "file:///home/a%20b/%E6%97%A5%E6%9C%AC.rs");
        assert_eq!(uri_to_path(&u).unwrap(), p);
        assert_eq!(
            uri_to_path("file://localhost/x%23y").unwrap(),
            Path::new("/x#y")
        );
        assert!(uri_to_path("https://example.com/x").is_none());
        assert!(uri_to_path("file:///%zz").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn windows_paths() {
        let p = Path::new(r"C:\work\a b.rs");
        let u = path_to_uri(p);
        assert_eq!(u, "file:///C:/work/a%20b.rs");
        assert_eq!(uri_to_path(&u).unwrap(), p);
        assert_eq!(
            uri_to_path("file:///c%3A/work/x.rs").unwrap(),
            Path::new(r"c:\work\x.rs")
        );
        let unc = Path::new(r"\\server\share\x.rs");
        assert_eq!(path_to_uri(unc), "file://server/share/x.rs");
        assert_eq!(uri_to_path("file://server/share/x.rs").unwrap(), unc);
        assert_eq!(
            path_to_uri(Path::new(r"\\?\C:\long\x.rs")),
            "file:///C:/long/x.rs"
        );
    }
}
