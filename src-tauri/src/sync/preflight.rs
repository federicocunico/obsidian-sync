//! Cross-OS filename hazard scan (design D10). Reports only: never renames, never blocks.

use std::collections::HashMap;
use std::path::Path;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use walkdir::WalkDir;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum HazardKind {
    ForbiddenChars {
        chars: String,
    },
    TrailingDotOrSpace,
    ReservedName {
        name: String,
    },
    CaseCollision {
        with: String,
    },
    /// Windows only: a name containing rclone's full-width substitutes.
    EncodedName {
        original: String,
    },
    /// Bigger than the provider accepts: skipped by the sync, reported to the user.
    TooLarge {
        size: u64,
        limit: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hazard {
    /// Vault-relative path with `/` separators.
    pub path: String,
    #[serde(flatten)]
    pub kind: HazardKind,
    pub hint: String,
}

const FORBIDDEN: &[char] = &[':', '*', '?', '"', '<', '>', '|'];
const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// rclone's Windows local-backend encoding: forbidden ASCII → full-width look-alike.
const FULLWIDTH: &[(char, char)] = &[
    ('：', ':'),
    ('＊', '*'),
    ('？', '?'),
    ('＂', '"'),
    ('＜', '<'),
    ('＞', '>'),
    ('｜', '|'),
];

/// Decode rclone's full-width substitutes (and trailing-dot/space substitutes) to the original.
pub fn decode_fullwidth(name: &str) -> Option<String> {
    let mut changed = false;
    let mut out: String = name
        .chars()
        .map(|c| match FULLWIDTH.iter().find(|(f, _)| *f == c) {
            Some((_, o)) => {
                changed = true;
                *o
            }
            None => c,
        })
        .collect();
    // Trailing '．' (U+FF0E) and '␠' (U+2420) encode a trailing dot / space.
    while let Some(last) = out.chars().last() {
        let rep = match last {
            '．' => '.',
            '␠' => ' ',
            _ => break,
        };
        out.pop();
        out.push(rep);
        changed = true;
        if !out.ends_with(['．', '␠']) {
            break;
        }
    }
    changed.then_some(out)
}

pub struct ScanOptions<'a> {
    /// Returns true for vault-relative paths (with `/`) that are excluded by the filters.
    pub excluded: &'a dyn Fn(&str) -> bool,
    pub windows: bool,
    /// Provider file size limit and the provider's name (design D6).
    pub max_file: Option<(u64, &'a str)>,
}

/// Simple matcher for the default and user filter patterns, enough to skip excluded paths.
pub fn filter_matcher(patterns: &[String]) -> impl Fn(&str) -> bool {
    let regexes: Vec<regex::Regex> = patterns
        .iter()
        .filter_map(|p| glob_to_regex(p).ok())
        .collect();
    move |rel: &str| regexes.iter().any(|r| r.is_match(rel))
}

fn glob_to_regex(p: &str) -> Result<regex::Regex, regex::Error> {
    let anchored = p.starts_with('/');
    let body = p.trim_start_matches('/');
    let mut re = String::new();
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' if chars.peek() == Some(&'*') => {
                chars.next();
                re.push_str(".*");
            }
            '*' => re.push_str("[^/]*"),
            '?' => re.push_str("[^/]"),
            '{' => re.push('('),
            '}' => re.push(')'),
            ',' => re.push('|'),
            '[' | ']' => re.push(c),
            c => re.push_str(&regex::escape(&c.to_string())),
        }
    }
    let prefix = if anchored { "^" } else { "(^|/)" };
    // A directory pattern also matches everything below it.
    regex::Regex::new(&format!("{prefix}{re}(/.*)?$"))
}

pub fn scan(vault: &Path, opts: &ScanOptions<'_>) -> Vec<Hazard> {
    let mut hazards = Vec::new();
    // dir (NFC lowercase) → first seen entry name, for case-collision detection.
    let mut seen: HashMap<(String, String), String> = HashMap::new();
    let walker = WalkDir::new(vault)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| {
            let rel = rel_path(vault, e.path());
            !(opts.excluded)(&rel)
        });
    for entry in walker.flatten() {
        let rel = rel_path(vault, entry.path());
        let name = entry.file_name().to_string_lossy().to_string();
        let found: Vec<char> = FORBIDDEN
            .iter()
            .copied()
            .filter(|c| name.contains(*c))
            .collect();
        if !found.is_empty() {
            hazards.push(Hazard {
                path: rel.clone(),
                kind: HazardKind::ForbiddenChars {
                    chars: found.iter().collect(),
                },
                hint: "Windows machines will see this file under a substituted name".into(),
            });
        }
        if name.ends_with('.') || name.ends_with(' ') {
            hazards.push(Hazard {
                path: rel.clone(),
                kind: HazardKind::TrailingDotOrSpace,
                hint: "Windows does not allow names ending in a dot or space".into(),
            });
        }
        if let Some((limit, provider)) = opts.max_file {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if entry.file_type().is_file() && size > limit {
                hazards.push(Hazard {
                    path: rel.clone(),
                    kind: HazardKind::TooLarge { size, limit },
                    hint: format!(
                        "Not uploaded: {provider} accepts files up to {}",
                        crate::library::format_limit(limit)
                    ),
                });
            }
        }
        let stem = name
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        if RESERVED.contains(&stem.as_str()) {
            hazards.push(Hazard {
                path: rel.clone(),
                kind: HazardKind::ReservedName { name: stem },
                hint: "This is a reserved device name on Windows".into(),
            });
        }
        if opts.windows {
            if let Some(original) = decode_fullwidth(&name) {
                hazards.push(Hazard {
                    path: rel.clone(),
                    kind: HazardKind::EncodedName { original: original.clone() },
                    hint: format!("The original name is \"{original}\"; rename it on the machine that created it"),
                });
            }
        }
        let parent = rel
            .rsplit_once('/')
            .map(|(p, _)| p.to_string())
            .unwrap_or_default();
        let key = (
            parent.nfc().collect::<String>().to_lowercase(),
            name.nfc().collect::<String>().to_lowercase(),
        );
        match seen.get(&key) {
            Some(other) if other != &rel => hazards.push(Hazard {
                path: rel.clone(),
                kind: HazardKind::CaseCollision {
                    with: other.clone(),
                },
                hint:
                    "Paths differing only by letter case break on Windows and default macOS volumes"
                        .into(),
            }),
            Some(_) => {}
            None => {
                seen.insert(key, rel.clone());
            }
        }
    }
    // Report both sides of each collision.
    let extra: Vec<Hazard> = hazards
        .iter()
        .filter_map(|h| match &h.kind {
            HazardKind::CaseCollision { with } => Some(Hazard {
                path: with.clone(),
                kind: HazardKind::CaseCollision {
                    with: h.path.clone(),
                },
                hint: h.hint.clone(),
            }),
            _ => None,
        })
        .collect();
    hazards.extend(extra);
    hazards
}

/// Files matching bisync's conflict naming (`name.conflictN.ext`) modified at or after `since`.
pub fn new_conflict_files(
    vault: &Path,
    since: SystemTime,
    excluded: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let re = regex::Regex::new(r"\.conflict\d+(\.[^./]+)?$").unwrap();
    WalkDir::new(vault)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !excluded(&rel_path(vault, e.path())))
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter(|e| re.is_match(&e.file_name().to_string_lossy()))
        .filter(|e| {
            e.metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .is_some_and(|m| m >= since)
        })
        .map(|e| rel_path(vault, e.path()))
        .collect()
}

/// Number of non-excluded files (used for previews).
pub fn count_files(vault: &Path, excluded: &dyn Fn(&str) -> bool) -> (u64, u64) {
    let mut n = 0;
    let mut bytes = 0;
    for e in WalkDir::new(vault)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !excluded(&rel_path(vault, e.path())))
        .flatten()
    {
        if e.file_type().is_file() {
            n += 1;
            bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    (n, bytes)
}

pub fn rel_path(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn defaults() -> Vec<String> {
        crate::config::filters::DEFAULT_EXCLUDES
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    fn scan_dir(dir: &Path, windows: bool) -> Vec<Hazard> {
        let m = filter_matcher(&defaults());
        scan(
            dir,
            &ScanOptions {
                excluded: &m,
                windows,
                max_file: None,
            },
        )
    }

    #[test]
    fn files_over_the_limit_are_reported() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("small.md"), "x").unwrap();
        std::fs::create_dir(d.path().join("v")).unwrap();
        std::fs::write(d.path().join("v/big.mp4"), vec![0u8; 2048]).unwrap();
        let m = filter_matcher(&defaults());
        let h = scan(
            d.path(),
            &ScanOptions {
                excluded: &m,
                windows: false,
                max_file: Some((1000, "OneDrive")),
            },
        );
        assert_eq!(h.len(), 1, "{h:?}");
        assert_eq!(h[0].path, "v/big.mp4");
        assert_eq!(
            h[0].kind,
            HazardKind::TooLarge {
                size: 2048,
                limit: 1000
            }
        );
        assert!(h[0]
            .hint
            .starts_with("Not uploaded: OneDrive accepts files up to"));
    }

    fn touch(dir: &Path, rel: &str) {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "x").unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn forbidden_trailing_reserved() {
        let d = tempfile::tempdir().unwrap();
        touch(d.path(), "Meeting 10:30.md");
        touch(d.path(), "What?.md");
        touch(d.path(), "dir/ends with dot.");
        touch(d.path(), "dir/ends with space ");
        touch(d.path(), "CON.md");
        touch(d.path(), "sub/lpt1");
        touch(d.path(), "fine.md");
        let before: Vec<_> = WalkDir::new(d.path())
            .into_iter()
            .flatten()
            .map(|e| e.path().to_path_buf())
            .collect();
        let h = scan_dir(d.path(), false);
        let find = |p: &str| {
            h.iter()
                .filter(|x| x.path == p)
                .map(|x| x.kind.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            find("Meeting 10:30.md"),
            vec![HazardKind::ForbiddenChars { chars: ":".into() }]
        );
        assert!(h
            .iter()
            .any(|x| x.path == "Meeting 10:30.md" && x.hint.contains("substituted name")));
        assert_eq!(
            find("What?.md"),
            vec![HazardKind::ForbiddenChars { chars: "?".into() }]
        );
        assert_eq!(
            find("dir/ends with dot."),
            vec![HazardKind::TrailingDotOrSpace]
        );
        assert_eq!(
            find("dir/ends with space "),
            vec![HazardKind::TrailingDotOrSpace]
        );
        assert_eq!(
            find("CON.md"),
            vec![HazardKind::ReservedName { name: "CON".into() }]
        );
        assert_eq!(
            find("sub/lpt1"),
            vec![HazardKind::ReservedName {
                name: "LPT1".into()
            }]
        );
        assert!(find("fine.md").is_empty());
        // Nothing renamed.
        let after: Vec<_> = WalkDir::new(d.path())
            .into_iter()
            .flatten()
            .map(|e| e.path().to_path_buf())
            .collect();
        assert_eq!(before, after);
    }

    #[test]
    fn case_collision_with_nfc() {
        let d = tempfile::tempdir().unwrap();
        touch(d.path(), "Notes/Idea.md");
        if fs::write(d.path().join("Notes/idea.md"), "y").is_err()
            || fs::read_dir(d.path().join("Notes")).unwrap().count() < 2
        {
            eprintln!("case-insensitive filesystem; skipping");
            return;
        }
        // NFD "é" vs NFC "é" also collide after normalization.
        touch(d.path(), "Notes/Caf\u{e9}.md");
        touch(d.path(), "Notes/CAFE\u{301}.md");
        let h = scan_dir(d.path(), false);
        let coll: Vec<_> = h
            .iter()
            .filter(|x| matches!(x.kind, HazardKind::CaseCollision { .. }))
            .map(|x| x.path.as_str())
            .collect();
        assert!(
            coll.contains(&"Notes/Idea.md") && coll.contains(&"Notes/idea.md"),
            "{coll:?}"
        );
        assert_eq!(coll.len(), 4, "{coll:?}");
    }

    #[test]
    fn windows_fullwidth_decode() {
        let d = tempfile::tempdir().unwrap();
        touch(d.path(), "Meeting 10：30.md");
        let h = scan_dir(d.path(), true);
        assert_eq!(
            h[0].kind,
            HazardKind::EncodedName {
                original: "Meeting 10:30.md".into()
            }
        );
        assert_eq!(decode_fullwidth("a＊b？"), Some("a*b?".into()));
        assert_eq!(decode_fullwidth("trailing．"), Some("trailing.".into()));
        assert_eq!(decode_fullwidth("plain.md"), None);
        // Not reported on non-Windows scans.
        assert!(scan_dir(d.path(), false).is_empty());
    }

    #[test]
    #[cfg(unix)]
    fn excluded_paths_are_skipped() {
        let d = tempfile::tempdir().unwrap();
        touch(d.path(), ".trash/bad:name.md");
        touch(d.path(), ".obsidian/workspace.json");
        touch(d.path(), "a/b/.DS_Store");
        assert!(scan_dir(d.path(), false).is_empty());
        let m = filter_matcher(&defaults());
        assert_eq!(count_files(d.path(), &m).0, 0);
    }

    #[test]
    fn matcher_semantics() {
        let m = filter_matcher(&[
            "/.obsidian/workspace.json".into(),
            "/.trash/**".into(),
            ".DS_Store".into(),
            "*.pdf".into(),
            ".ogl-probe-*".into(),
        ]);
        assert!(m(".obsidian/workspace.json"));
        assert!(!m("sub/.obsidian/workspace.json"));
        assert!(m(".trash/x/y.md"));
        assert!(!m("notes/.trash/y.md"));
        assert!(m("attachments/img/.DS_Store"));
        assert!(m("docs/a.pdf"));
        assert!(m(".ogl-probe-123.tmp"));
        assert!(!m("notes/a.md"));
    }

    #[test]
    fn conflict_file_scan() {
        let d = tempfile::tempdir().unwrap();
        let t0 = SystemTime::now() - std::time::Duration::from_secs(2);
        touch(d.path(), "n.conflict1.md");
        touch(d.path(), "sub/n.conflict12.md");
        touch(d.path(), "n.md");
        let m = |_: &str| false;
        let mut v = new_conflict_files(d.path(), t0, &m);
        v.sort();
        assert_eq!(v, vec!["n.conflict1.md", "sub/n.conflict12.md"]);
        let later = SystemTime::now() + std::time::Duration::from_secs(60);
        assert!(new_conflict_files(d.path(), later, &m).is_empty());
    }
}
