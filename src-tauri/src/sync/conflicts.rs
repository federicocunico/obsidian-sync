//! Unresolved conflicts of a vault (conflict-tracking spec, design D2/D3): merged from each run,
//! kept until the user removes the conflict copies. Pure, so it is unit-tested; the coordinator
//! supplies the "does this copy still exist" check.

use std::collections::BTreeSet;

use unicode_normalization::UnicodeNormalization;

use super::accumulator::Conflict;

/// Comparison key of a vault-relative path: NFC, so macOS (NFD) and remote (NFC) spellings of
/// the same name are one entry.
fn key(p: &str) -> String {
    p.nfc().collect()
}

/// Add `new` conflicts to `list`. A conflict on a path already listed gains the new copies.
pub fn merge(list: &mut Vec<Conflict>, new: &[Conflict]) {
    for n in new.iter().filter(|c| !c.copies.is_empty()) {
        match list.iter_mut().find(|c| key(&c.path) == key(&n.path)) {
            Some(c) => {
                for copy in &n.copies {
                    if !c.copies.iter().any(|x| key(x) == key(copy)) {
                        c.copies.push(copy.clone());
                    }
                }
            }
            None => list.push(n.clone()),
        }
    }
}

/// Keep only the copies that still exist, and the conflicts that still have one. Returns
/// whether anything changed.
pub fn prune(list: &mut Vec<Conflict>, exists: impl Fn(&str) -> bool) -> bool {
    let before = list.clone();
    for c in list.iter_mut() {
        c.copies.retain(|x| exists(x));
    }
    list.retain(|c| !c.copies.is_empty());
    *list != before
}

/// The note a conflict copy belongs to: `a/Note.conflict2.md` → `a/Note.md`, `a/x.conflict1`
/// → `a/x`. `None` when the name is not a conflict copy.
pub fn original_of(copy: &str) -> Option<String> {
    let (dir, name) = match copy.rsplit_once('/') {
        Some((d, n)) => (Some(d), n),
        None => (None, copy),
    };
    let re = regex::Regex::new(r"^(.*)\.conflict\d+(\.[^./]+)?$").unwrap();
    let c = re.captures(name)?;
    let base = format!("{}{}", &c[1], c.get(2).map_or("", |m| m.as_str()));
    if base.is_empty() {
        return None;
    }
    Some(match dir {
        Some(d) => format!("{d}/{base}"),
        None => base,
    })
}

/// Conflicts for copies that appeared during a run (`after − before`) and that `known` (the
/// run's parsed conflicts) does not already list, grouped by the note they belong to.
pub fn from_new_copies(
    before: &BTreeSet<String>,
    after: &BTreeSet<String>,
    known: &[Conflict],
) -> Vec<Conflict> {
    let mut out: Vec<Conflict> = Vec::new();
    for copy in after.difference(before) {
        if known
            .iter()
            .any(|c| c.copies.iter().any(|x| key(x) == key(copy)))
        {
            continue;
        }
        let Some(orig) = original_of(copy) else {
            continue;
        };
        merge(
            &mut out,
            &[Conflict {
                path: orig,
                copies: vec![copy.clone()],
            }],
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(p: &str, copies: &[&str]) -> Conflict {
        Conflict {
            path: p.into(),
            copies: copies.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn merge_adds_and_extends() {
        let mut l = vec![c("a.md", &["a.conflict1.md"])];
        merge(
            &mut l,
            &[
                c("a.md", &["a.conflict1.md", "a.conflict2.md"]),
                c("b.md", &["b.conflict1.md"]),
                // A directory created on both sides has no copies: not a conflict.
                c("dir", &[]),
            ],
        );
        assert_eq!(
            l,
            vec![
                c("a.md", &["a.conflict1.md", "a.conflict2.md"]),
                c("b.md", &["b.conflict1.md"])
            ]
        );
    }

    #[test]
    fn merge_is_normalization_insensitive() {
        let nfd = "Cafe\u{301}.md";
        let mut l = vec![c("Café.md", &["Café.conflict1.md"])];
        merge(&mut l, &[c(nfd, &["Cafe\u{301}.conflict1.md"])]);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].copies.len(), 1);
    }

    #[test]
    fn prune_keeps_existing_copies_only() {
        let mut l = vec![
            c("a.md", &["a.conflict1.md", "a.conflict2.md"]),
            c("b.md", &["b.conflict1.md"]),
        ];
        assert!(prune(&mut l, |p| p == "a.conflict1.md"));
        assert_eq!(l, vec![c("a.md", &["a.conflict1.md"])]);
        assert!(!prune(&mut l, |_| true));
        assert!(prune(&mut l, |_| false));
        assert!(l.is_empty());
    }

    #[test]
    fn original_of_copies() {
        assert_eq!(
            original_of("a/Note.conflict1.md").as_deref(),
            Some("a/Note.md")
        );
        assert_eq!(
            original_of("Work - P/M - 1.conflict12.md").as_deref(),
            Some("Work - P/M - 1.md")
        );
        assert_eq!(original_of("x.conflict2").as_deref(), Some("x"));
        assert_eq!(original_of("a.b.conflict1.txt").as_deref(), Some("a.b.txt"));
        assert_eq!(original_of("Note.md"), None);
        assert_eq!(original_of(".conflict1"), None);
    }

    #[test]
    fn new_copies_are_attributed() {
        let set = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
        let before = set(&["Old.conflict1.md"]);
        let after = set(&[
            "Old.conflict1.md",
            "a/Note.conflict1.md",
            "a/Note.conflict2.md",
            "known.conflict1.md",
        ]);
        let known = [c("known.md", &["known.conflict1.md"])];
        assert_eq!(
            from_new_copies(&before, &after, &known),
            vec![c(
                "a/Note.md",
                &["a/Note.conflict1.md", "a/Note.conflict2.md"]
            )]
        );
    }
}
