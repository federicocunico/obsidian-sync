//! Path normalization (sync-engine spec: path normalization; design D10).
//!
//! Stored paths are absolute, have no trailing separator, no `.`/`..` segments and no Windows
//! extended-length (`\\?\`) prefix.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Windows,
    Posix,
}

impl Style {
    pub const fn native() -> Self {
        if cfg!(windows) {
            Style::Windows
        } else {
            Style::Posix
        }
    }
}

/// Normalize a user-supplied path for storage. Existing paths are canonicalized (resolving
/// symlinks, without `\\?\`); non-existing ones are normalized lexically.
pub fn normalize(input: &str) -> Result<String, String> {
    let lexical = normalize_lexical(input, Style::native())?;
    match dunce::canonicalize(Path::new(&lexical)) {
        Ok(p) => normalize_lexical(&p.to_string_lossy(), Style::native()),
        Err(_) => Ok(lexical),
    }
}

/// Pure, OS-independent normalization so both styles are testable everywhere.
pub fn normalize_lexical(input: &str, style: Style) -> Result<String, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Path is empty".into());
    }
    match style {
        Style::Posix => {
            if !input.starts_with('/') {
                return Err(format!("Path must be absolute: {input}"));
            }
            let parts = resolve_segments(input.split('/'))?;
            Ok(format!("/{}", parts.join("/")))
        }
        Style::Windows => {
            let mut s = input.replace('/', "\\");
            for prefix in [r"\\?\UNC\", r"\\?\"] {
                if let Some(rest) = s.strip_prefix(prefix) {
                    s = if prefix.ends_with("UNC\\") {
                        format!(r"\\{rest}")
                    } else {
                        rest.to_string()
                    };
                    break;
                }
            }
            if let Some(rest) = s.strip_prefix(r"\\") {
                // UNC: \\server\share\...
                let mut it = rest.splitn(3, '\\');
                let server = it.next().unwrap_or("");
                let share = it.next().unwrap_or("");
                if server.is_empty() || share.is_empty() {
                    return Err(format!("Invalid network path: {input}"));
                }
                let parts = resolve_segments(it.next().unwrap_or("").split('\\'))?;
                let mut out = format!(r"\\{server}\{share}");
                for p in parts {
                    out.push('\\');
                    out.push_str(&p);
                }
                return Ok(out);
            }
            let bytes = s.as_bytes();
            let has_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
            if !has_drive || (bytes.len() > 2 && bytes[2] != b'\\') || bytes.len() == 2 {
                return Err(format!("Path must be absolute: {input}"));
            }
            let drive = s[..2].to_ascii_uppercase();
            let parts = resolve_segments(s[3..].split('\\'))?;
            if parts.is_empty() {
                Ok(format!("{drive}\\"))
            } else {
                Ok(format!("{drive}\\{}", parts.join("\\")))
            }
        }
    }
}

fn resolve_segments<'a>(segs: impl Iterator<Item = &'a str>) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for seg in segs {
        match seg {
            "" | "." => {}
            ".." => {
                if out.pop().is_none() {
                    return Err("Path escapes the filesystem root".into());
                }
            }
            s => out.push(s.to_string()),
        }
    }
    Ok(out)
}

/// Compare two stored paths: case-insensitive on Windows and macOS (default volumes).
pub fn same_path(a: &str, b: &str) -> bool {
    let na = normalize(a).unwrap_or_else(|_| a.to_string());
    let nb = normalize(b).unwrap_or_else(|_| b.to_string());
    if cfg!(any(windows, target_os = "macos")) {
        na.to_lowercase() == nb.to_lowercase()
    } else {
        na == nb
    }
}

pub fn to_path(s: &str) -> PathBuf {
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_trailing_backslash() {
        assert_eq!(
            normalize_lexical(r"C:\Users\me\Vault\", Style::Windows).unwrap(),
            r"C:\Users\me\Vault"
        );
    }

    #[test]
    fn windows_dot_segments_and_prefix() {
        assert_eq!(
            normalize_lexical(r"\\?\c:\Users\me\..\me\.\Vault", Style::Windows).unwrap(),
            r"C:\Users\me\Vault"
        );
        assert_eq!(
            normalize_lexical(r"\\?\UNC\srv\share\a\..\Vault\", Style::Windows).unwrap(),
            r"\\srv\share\Vault"
        );
        assert_eq!(
            normalize_lexical(r"D:/Notes/", Style::Windows).unwrap(),
            r"D:\Notes"
        );
        assert_eq!(normalize_lexical(r"C:\", Style::Windows).unwrap(), r"C:\");
    }

    #[test]
    fn windows_rejects_relative() {
        assert!(normalize_lexical(r"Users\me", Style::Windows).is_err());
        assert!(normalize_lexical(r"C:Users", Style::Windows).is_err());
        assert!(normalize_lexical(r"C:", Style::Windows).is_err());
    }

    #[test]
    fn posix_paths_with_spaces_and_dots() {
        assert_eq!(
            normalize_lexical("/Users/me/My Notes #1/", Style::Posix).unwrap(),
            "/Users/me/My Notes #1"
        );
        assert_eq!(
            normalize_lexical("/Users/me/x/../My Vault/./", Style::Posix).unwrap(),
            "/Users/me/My Vault"
        );
        assert_eq!(normalize_lexical("/", Style::Posix).unwrap(), "/");
        assert!(normalize_lexical("relative/dir", Style::Posix).is_err());
        assert!(normalize_lexical("/..", Style::Posix).is_err());
    }

    #[test]
    fn canonicalizes_existing_dirs() {
        let d = tempfile::tempdir().unwrap();
        let sub = d.path().join("My Vault");
        std::fs::create_dir(&sub).unwrap();
        let with_dots = format!(
            "{}{}..{}My Vault{}",
            sub.display(),
            std::path::MAIN_SEPARATOR,
            std::path::MAIN_SEPARATOR,
            std::path::MAIN_SEPARATOR
        );
        let n = normalize(&with_dots).unwrap();
        assert_eq!(n, dunce::canonicalize(&sub).unwrap().to_string_lossy());
        assert!(!n.starts_with(r"\\?\"));
    }
}
