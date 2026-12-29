//! Cross-OS filename hazard scan (design D10). Reports only: never renames, never blocks.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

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
    /// Windows only: a name containing full-width characters that rclone may have substituted
    /// for forbidden ones. Informational: the name may also be genuinely full-width (CJK).
    EncodedName {
        original: String,
    },
    /// In the cloud, names in one folder that differ only by letter case (Google Drive and
    /// Linux peers allow them): a case-insensitive local folder keeps only one.
    RemoteCaseCollision {
        with: String,
    },
    /// In the cloud, the same name twice with different Unicode normalization (NFC / NFD).
    RemoteNormalizationCollision {
        with: String,
    },
    /// Path long enough to exceed Windows' 260-character limit inside a typical vault folder.
    LongPath {
        length: usize,
    },
    /// Bigger than the provider accepts: skipped by the sync, reported to the user.
    TooLarge {
        size: u64,
        limit: u64,
    },
    /// It could not be synced, so it is left out until it can (`sync::skips`).
    NotSynced,
}

impl Hazard {
    /// Whether the hazard puts the vault in the warning state; informational hints do not.
    pub fn is_warning(&self) -> bool {
        !matches!(self.kind, HazardKind::EncodedName { .. })
    }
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
/// A name character on macOS and Linux, a path separator on Windows.
const BACKSLASH: char = '\\';
/// Longest vault-relative path (UTF-16 units) that fits Windows' MAX_PATH of 260 inside a
/// typical `C:\Users\<name>\Documents\Obsidian\<vault>\` folder (about 60 units).
pub const LONG_PATH: usize = 200;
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
    ('＼', '\\'),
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
    /// `(vault-relative path with "/", is_dir)` → excluded by the filters.
    pub excluded: &'a dyn Fn(&str, bool) -> bool,
    pub windows: bool,
    /// Provider file size limit and the provider's name (design D6).
    pub max_file: Option<(u64, &'a str)>,
}

/// Matcher for the default and user exclusion patterns, following rclone's glob rules
/// (sync-engine spec: filter matching agrees with the sync engine; design D9). Called with a
/// vault-relative path (`/` separators) and whether it is a directory: `true` means excluded,
/// and for a directory that nothing below it is synced either.
///
/// - `*` and `?` do not cross `/`; `**` does; `[...]` is a character class; `{a,b}` is an
///   alternative and `,` is literal outside braces.
/// - A leading `/` anchors at the vault root; otherwise the pattern matches the path's end.
/// - A trailing `/` makes a directory rule. Other patterns match files only, so `- Archive`
///   still syncs the folder `Archive/`; a directory is skipped by a file rule only when the rule
///   matches everything below it (`Archive/**`).
pub fn filter_matcher(patterns: &[String]) -> impl Fn(&str, bool) -> bool {
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    for p in patterns {
        let (body, dir_rule) = match p.strip_suffix('/') {
            Some(b) => (b, true),
            None => (p.as_str(), false),
        };
        if let Ok(re) = glob_to_regex(body) {
            if dir_rule {
                dirs.push(re);
            } else {
                files.push(re);
            }
        }
    }
    move |rel: &str, is_dir: bool| {
        if is_dir {
            // Everything below the directory is excluded by a file rule only when the rule
            // matches any depth: probe with a path no `*`/`?`/class can span.
            let probe = format!("{rel}/\u{1}/\u{1}");
            dirs.iter().any(|r| r.is_match(rel)) || files.iter().any(|r| r.is_match(&probe))
        } else {
            files.iter().any(|r| r.is_match(rel))
        }
    }
}

fn glob_to_regex(p: &str) -> Result<regex::Regex, regex::Error> {
    let anchored = p.starts_with('/');
    let body = p.trim_start_matches('/');
    let mut re = String::new();
    let mut chars = body.chars().peekable();
    let mut braces = 0;
    while let Some(c) = chars.next() {
        match c {
            '*' if chars.peek() == Some(&'*') => {
                chars.next();
                re.push_str(".*");
            }
            '*' => re.push_str("[^/]*"),
            '?' => re.push_str("[^/]"),
            '[' => {
                // Character class, copied as is up to its closing bracket.
                re.push('[');
                for c in chars.by_ref() {
                    if c == ']' {
                        break;
                    }
                    if c == '\\' {
                        re.push('\\');
                    }
                    re.push(c);
                }
                re.push(']');
            }
            '{' => {
                braces += 1;
                re.push_str("(?:");
            }
            '}' if braces > 0 => {
                braces -= 1;
                re.push(')');
            }
            ',' if braces > 0 => re.push('|'),
            c => re.push_str(&regex::escape(&c.to_string())),
        }
    }
    let prefix = if anchored { "^" } else { "(^|/)" };
    regex::Regex::new(&format!("{prefix}{re}$"))
}

pub fn scan(vault: &Path, opts: &ScanOptions<'_>) -> Vec<Hazard> {
    let mut hazards = Vec::new();
    // dir (NFC lowercase) → first seen entry name, for case-collision detection.
    let mut seen: HashMap<(String, String), String> = HashMap::new();
    let walker = WalkDir::new(vault)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !(opts.excluded)(&rel_path(vault, e.path()), e.file_type().is_dir()));
    for entry in walker.flatten() {
        let rel = rel_path(vault, entry.path());
        let name = entry.file_name().to_string_lossy().to_string();
        let mut found: Vec<char> = FORBIDDEN
            .iter()
            .copied()
            .filter(|c| name.contains(*c))
            .collect();
        if !opts.windows && name.contains(BACKSLASH) {
            found.push(BACKSLASH);
        }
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
        let length = rel.encode_utf16().count();
        if length > LONG_PATH {
            hazards.push(Hazard {
                path: rel.clone(),
                kind: HazardKind::LongPath { length },
                hint: format!(
                    "This path is {length} characters long and may fail on Windows, which allows about {LONG_PATH} inside a vault folder"
                ),
            });
        }
        if opts.windows {
            if let Some(original) = decode_fullwidth(&name) {
                hazards.push(Hazard {
                    path: rel.clone(),
                    kind: HazardKind::EncodedName { original: original.clone() },
                    hint: format!("This name may have been renamed by the sync engine from \"{original}\", which Windows does not allow"),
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

/// Vault-relative paths of every file named like a bisync conflict copy (`name.conflictN.ext`).
/// Taken before and after a run: the difference is the run's new copies (design D3). Copies
/// keep their original modification time, so times cannot tell new copies apart.
pub fn conflict_files(vault: &Path, excluded: &dyn Fn(&str, bool) -> bool) -> BTreeSet<String> {
    let re = regex::Regex::new(r"\.conflict\d+(\.[^./]+)?$").unwrap();
    WalkDir::new(vault)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !excluded(&rel_path(vault, e.path()), e.file_type().is_dir()))
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter(|e| re.is_match(&e.file_name().to_string_lossy()))
        .map(|e| rel_path(vault, e.path()))
        .collect()
}

/// Number of non-excluded files (used for previews).
pub fn count_files(vault: &Path, excluded: &dyn Fn(&str, bool) -> bool) -> (u64, u64) {
    let mut n = 0;
    let mut bytes = 0;
    for e in WalkDir::new(vault)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !excluded(&rel_path(vault, e.path()), e.file_type().is_dir()))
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

    /// A backslash is a name character on macOS and Linux that Windows will substitute.
    #[test]
    #[cfg(unix)]
    fn backslash_in_a_name() {
        let d = tempfile::tempdir().unwrap();
        touch(d.path(), "a\\b.md");
        let h = scan_dir(d.path(), false);
        assert_eq!(h.len(), 1, "{h:?}");
        assert_eq!(h[0].path, "a\\b.md");
        assert_eq!(h[0].kind, HazardKind::ForbiddenChars { chars: "\\".into() });
    }

    #[test]
    fn long_paths_are_reported() {
        let d = tempfile::tempdir().unwrap();
        let seg = "x".repeat(60);
        let long = format!("{seg}/{seg}/{seg}/{}.md", "y".repeat(30));
        let short = format!("{seg}/ok.md");
        touch(d.path(), &long);
        touch(d.path(), &short);
        let h = scan_dir(d.path(), false);
        assert_eq!(h.len(), 1, "{h:?}");
        assert_eq!(h[0].path, long);
        assert_eq!(h[0].kind, HazardKind::LongPath { length: long.len() });
        assert!(h[0].is_warning());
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
        assert_eq!(decode_fullwidth("a＼b.md"), Some("a\\b.md".into()));
        // An informational hint, not a warning.
        assert!(!h[0].is_warning());
        assert!(h[0].hint.contains("may have been renamed"), "{}", h[0].hint);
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
        let f = |p: &str| m(p, false);
        assert!(f(".obsidian/workspace.json"));
        assert!(!f("sub/.obsidian/workspace.json"));
        assert!(f(".trash/x/y.md"));
        assert!(m(".trash", true));
        assert!(!f("notes/.trash/y.md"));
        assert!(f("attachments/img/.DS_Store"));
        assert!(f("docs/a.pdf"));
        assert!(f(".ogl-probe-123.tmp"));
        assert!(!f("notes/a.md"));
        assert!(!m(".obsidian", true));
    }

    #[test]
    fn matcher_follows_rclone_globs() {
        let m = filter_matcher(&[
            "Notes, old/**".into(),
            "Archive".into(),
            "Private/".into(),
            "*.{png,jpg}".into(),
            "draft[0-9].md".into(),
            "a/*".into(),
            "Café/**".into(),
        ]);
        // Comma outside braces is literal.
        assert!(!m("Notes 2024/a.md", false));
        assert!(!m("Notes 2024", true));
        assert!(m("Notes, old/a.md", false));
        assert!(m("Notes, old", true));
        // A pattern without `/` matches files: the folder `Archive` still syncs.
        assert!(!m("Archive", true));
        assert!(!m("Archive/x.md", false));
        assert!(m("sub/Archive", false));
        // Directory rule.
        assert!(m("Private", true));
        assert!(m("sub/Private", true));
        assert!(!m("Private", false));
        // Braces and classes.
        assert!(m("img/x.png", false) && m("x.jpg", false) && !m("x.gif", false));
        assert!(m("draft1.md", false) && !m("drafta.md", false));
        // `a/*` excludes direct files only: the folder `a/b` is still walked.
        assert!(m("a/x.md", false));
        assert!(!m("a/b", true));
        assert!(!m("a/b/x.md", false));
        // Non-ASCII.
        assert!(m("Café/n.md", false));
    }

    /// Parity with the bundled rclone (design D9): for each pattern, the files the matcher keeps
    /// are exactly those `rclone lsf` lists with the same filter rule.
    #[test]
    fn matcher_agrees_with_rclone() {
        let Some(bin) = crate::rclone::runner::test_binary() else {
            eprintln!("bundled rclone not provisioned; skipping");
            return;
        };
        let d = tempfile::tempdir().unwrap();
        let vault = d.path().join("vault");
        let files = [
            "Notes, old/a.md",
            "Notes 2024/a.md",
            "Notes/b.md",
            "Archive/x.md",
            "sub/Archive",
            "Private/p.md",
            "sub/Private/q.md",
            "img/x.png",
            "x.jpg",
            "x.gif",
            "draft1.md",
            "drafta.md",
            "a/x.md",
            "a/b/y.md",
            "Café/n.md",
            "top.md",
            "deep/er/top.md",
        ];
        for f in files {
            let p = vault.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "x").unwrap();
        }
        let cfg = d.path().join("rclone.conf");
        fs::write(&cfg, "").unwrap();
        let patterns = [
            "Notes, old/**",
            "Notes*",
            "Archive",
            "Archive/",
            "Private/",
            "*.{png,jpg}",
            "draft[0-9].md",
            "a/*",
            "a/**",
            "/top.md",
            "top.md",
            "Café/**",
            "**/er/**",
            "?.jpg",
        ];
        for pat in patterns {
            let filters = d.path().join("f.txt");
            fs::write(&filters, format!("- {pat}\n")).unwrap();
            let out = std::process::Command::new(&bin)
                .arg("--config")
                .arg(&cfg)
                .args(["lsf", "-R", "--files-only", "--filter-from"])
                .arg(&filters)
                .arg(&vault)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let nfc = |s: &str| s.nfc().collect::<String>();
            let mut rclone: Vec<String> = String::from_utf8(out.stdout)
                .unwrap()
                .lines()
                .map(nfc)
                .collect();
            rclone.sort();
            let m = filter_matcher(&[pat.to_string()]);
            let mut ours: Vec<String> = WalkDir::new(&vault)
                .min_depth(1)
                .into_iter()
                .filter_entry(|e| !m(&rel_path(&vault, e.path()), e.file_type().is_dir()))
                .flatten()
                .filter(|e| e.file_type().is_file())
                .map(|e| nfc(&rel_path(&vault, e.path())))
                .collect();
            ours.sort();
            assert_eq!(ours, rclone, "pattern {pat:?}");
        }
    }

    #[test]
    fn conflict_file_scan() {
        let d = tempfile::tempdir().unwrap();
        touch(d.path(), "n.conflict1.md");
        touch(d.path(), "sub/n.conflict12.md");
        touch(d.path(), "n.md");
        touch(d.path(), ".trash/t.conflict1.md");
        let m = |p: &str, _: bool| p == ".trash";
        let v: Vec<_> = conflict_files(d.path(), &m).into_iter().collect();
        assert_eq!(v, vec!["n.conflict1.md", "sub/n.conflict12.md"]);
    }
}
