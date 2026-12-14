//! bisync's own listing of the remote (`<workdir>/*.path2.lst`), read after a successful run to
//! find names the local folder cannot hold apart (sync-engine spec: cross-OS filename hazards;
//! design D10). The format is internal to rclone: only the quoted path column is read, and lines
//! that cannot be read are skipped. Pinned by `tests/fixtures/rclone/bisync-listing/`.

use std::collections::HashMap;
use std::path::Path;

use unicode_normalization::UnicodeNormalization;

use super::preflight::{Hazard, HazardKind};

/// Paths (vault-relative, `/`) of the entries of one listing file, files and folders.
pub fn parse(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| unquote(&l[l.find('"')?..]))
        .collect()
}

/// Decode a Go-quoted string (`strconv.Quote`), which bisync writes for each path. `None` when
/// it is not one.
fn unquote(q: &str) -> Option<String> {
    let inner = q.strip_prefix('"')?.strip_suffix('"')?;
    let mut out: Vec<u8> = Vec::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut b = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
            continue;
        }
        let hex = |chars: &mut std::str::Chars<'_>, n: usize| -> Option<u32> {
            let s: String = chars.by_ref().take(n).collect();
            (s.len() == n).then(|| u32::from_str_radix(&s, 16).ok())?
        };
        let ch = match chars.next()? {
            '"' => '"',
            '\\' => '\\',
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'a' => '\u{7}',
            'b' => '\u{8}',
            'f' => '\u{c}',
            'v' => '\u{b}',
            'x' => {
                out.push(hex(&mut chars, 2)? as u8);
                continue;
            }
            'u' => char::from_u32(hex(&mut chars, 4)?)?,
            'U' => char::from_u32(hex(&mut chars, 8)?)?,
            _ => return None,
        };
        let mut b = [0u8; 4];
        out.extend_from_slice(ch.encode_utf8(&mut b).as_bytes());
    }
    String::from_utf8(out).ok()
}

/// Names in the same folder that differ only by letter case or by Unicode normalization. Both
/// sides of each pair are reported.
pub fn collisions(paths: &[String]) -> Vec<Hazard> {
    let mut seen: HashMap<(String, String), &str> = HashMap::new();
    let mut out = Vec::new();
    for p in paths {
        let (parent, name) = p.rsplit_once('/').unwrap_or(("", p.as_str()));
        let key = (
            parent.nfc().collect::<String>().to_lowercase(),
            name.nfc().collect::<String>().to_lowercase(),
        );
        let Some(other) = seen.get(&key).copied() else {
            seen.insert(key, p);
            continue;
        };
        if other == p {
            continue;
        }
        let same_case = other.nfc().collect::<String>() == p.nfc().collect::<String>();
        for (a, b) in [(p.as_str(), other), (other, p.as_str())] {
            out.push(if same_case {
                Hazard {
                    path: a.to_string(),
                    kind: HazardKind::RemoteNormalizationCollision {
                        with: b.to_string(),
                    },
                    hint: "In the cloud this name exists twice, with accents encoded differently; \
                           this computer keeps only one of them"
                        .into(),
                }
            } else {
                Hazard {
                    path: a.to_string(),
                    kind: HazardKind::RemoteCaseCollision {
                        with: b.to_string(),
                    },
                    hint: "In the cloud these names differ only by letter case; Windows and \
                           default macOS volumes keep only one of them"
                        .into(),
                }
            });
        }
    }
    out
}

/// Remote collisions from the Path2 listing in a vault's bisync workdir (the newest
/// `*.path2.lst`). Empty when there is none or it cannot be read.
pub fn remote_collisions(workdir: &Path) -> Vec<Hazard> {
    let newest = std::fs::read_dir(workdir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".path2.lst"))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
    let Some(text) = newest.and_then(|e| std::fs::read_to_string(e.path()).ok()) else {
        return vec![];
    };
    collisions(&parse(&text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> String {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/rclone/bisync-listing/v1.path2.lst");
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn reads_captured_listing() {
        let mut v = parse(&fixture());
        v.sort();
        assert_eq!(
            v,
            vec![
                "Café.md",
                "Notes",
                "Notes/Idea.md",
                "Notes/other.md",
                "a\"b.md",
                "back\\slash.md",
                "tab␉name.md",
            ]
        );
        assert!(collisions(&parse(&fixture())).is_empty());
    }

    /// The local test volume cannot hold these pairs; lines are written in the captured format.
    #[test]
    fn remote_case_and_normalization_collisions() {
        let line = |p: &str| format!("-        2 - - 2026-12-14T21:20:38.833298834+0000 \"{p}\"\n");
        let mut text = fixture();
        text.push_str(&line("Notes/idea.md"));
        text.push_str(&line("Cafe\u{301}.md"));
        text.push_str("garbled line without a path\n");
        text.push_str("-  2 - - t \"bad \\q escape\"\n");
        let h = collisions(&parse(&text));
        let case: Vec<_> = h
            .iter()
            .filter(|h| matches!(h.kind, HazardKind::RemoteCaseCollision { .. }))
            .map(|h| h.path.as_str())
            .collect();
        assert_eq!(case, vec!["Notes/idea.md", "Notes/Idea.md"]);
        let nfc: Vec<_> = h
            .iter()
            .filter(|h| matches!(h.kind, HazardKind::RemoteNormalizationCollision { .. }))
            .map(|h| h.path.as_str())
            .collect();
        assert_eq!(nfc, vec!["Cafe\u{301}.md", "Café.md"]);
    }

    #[test]
    fn unquote_go_escapes() {
        assert_eq!(unquote(r#""a\"b\\c""#).as_deref(), Some("a\"b\\c"));
        assert_eq!(unquote(r#""é\xc3\xa9""#).as_deref(), Some("éé"));
        assert_eq!(unquote(r#""\q""#), None);
        assert_eq!(unquote("no quotes"), None);
    }

    #[test]
    fn newest_listing_in_workdir() {
        let d = tempfile::tempdir().unwrap();
        assert!(remote_collisions(d.path()).is_empty());
        let mut text = fixture();
        text.push_str("-        2 - - t \"Notes/idea.md\"\n");
        std::fs::write(d.path().join("a..b.path2.lst"), text).unwrap();
        std::fs::write(d.path().join("a..b.path2.lst-old"), "").unwrap();
        assert_eq!(remote_collisions(d.path()).len(), 2);
    }
}
