//! argv builders for every rclone invocation (design D5, D8). `--config` is added by the runner.

use std::path::Path;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BisyncOpts {
    /// Initial or guided resync (`--resync --resync-mode newer`).
    pub resync: bool,
    pub dry_run: bool,
    /// Only after the explicit "Confirm deletions" action.
    pub force: bool,
    /// Skip files larger than the provider accepts (bytes).
    pub max_size: Option<u64>,
}

pub struct BisyncPaths<'a> {
    pub workdir: &'a Path,
    pub cache_dir: &'a Path,
    pub filters_file: &'a Path,
    /// Vault-relative files to leave out of this run (`sync::skips`).
    pub skip: &'a [String],
}

/// An rclone filter pattern that matches exactly one vault-relative path.
fn exact_pattern(path: &str) -> String {
    let mut p = String::from("/");
    for c in path.chars() {
        if matches!(c, '*' | '?' | '[' | ']' | '{' | '}' | '\\') {
            p.push('\\');
        }
        p.push(c);
    }
    p
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

pub fn bisync(vault: &str, remote: &str, paths: &BisyncPaths<'_>, opts: BisyncOpts) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "bisync".into(),
        vault.into(),
        remote.into(),
        "--workdir".into(),
        s(paths.workdir),
        "--cache-dir".into(),
        s(paths.cache_dir),
        "--filters-file".into(),
        s(paths.filters_file),
        "--create-empty-src-dirs".into(),
        "--compare".into(),
        "size,modtime".into(),
        "--resilient".into(),
        "--recover".into(),
        "--max-lock".into(),
        "2m".into(),
        "--conflict-resolve".into(),
        "none".into(),
        "--conflict-loser".into(),
        "num".into(),
        "--conflict-suffix".into(),
        "conflict".into(),
        "--suffix-keep-extension".into(),
        "--max-delete".into(),
        "50".into(),
    ];
    for p in crate::config::filters::ALWAYS_EXCLUDED {
        a.extend(["--exclude".into(), p.to_string()]);
    }
    for p in paths.skip {
        a.extend(["--exclude".into(), exact_pattern(p)]);
    }
    a.extend(json_log_flags());
    if opts.resync {
        a.extend(["--resync".into(), "--resync-mode".into(), "newer".into()]);
    }
    if opts.dry_run {
        a.push("--dry-run".into());
    }
    if opts.force {
        a.push("--force".into());
    }
    if let Some(n) = opts.max_size {
        // A bare number would mean KiB to rclone.
        a.extend(["--max-size".into(), format!("{n}B")]);
    }
    a
}

pub fn json_log_flags() -> Vec<String> {
    vec![
        "--use-json-log".into(),
        "--log-level".into(),
        "INFO".into(),
        "--stats".into(),
        "1s".into(),
    ]
}

fn with_log(mut v: Vec<String>) -> Vec<String> {
    v.extend(["--use-json-log".into(), "--log-level".into(), "INFO".into()]);
    v
}

pub fn version() -> Vec<String> {
    vec!["version".into()]
}

pub fn about(remote_root: &str) -> Vec<String> {
    with_log(vec!["about".into(), remote_root.into(), "--json".into()])
}

pub fn lsjson(target: &str, files_only: bool) -> Vec<String> {
    let mut v = vec![
        "lsjson".into(),
        target.into(),
        "--max-depth".into(),
        "1".into(),
    ];
    if files_only {
        v.push("--files-only".into());
    }
    with_log(v)
}

/// Recursive listing limited to `depth` levels (vault browser).
pub fn lsjson_tree(target: &str, depth: u32) -> Vec<String> {
    with_log(vec![
        "lsjson".into(),
        target.into(),
        "-R".into(),
        "--max-depth".into(),
        depth.to_string(),
        "--no-mimetype".into(),
    ])
}

pub fn lsjson_file(target: &str) -> Vec<String> {
    with_log(vec!["lsjson".into(), target.into()])
}

/// Delete a folder and everything in it. Drive moves it to the trash explicitly; the other
/// backends' defaults already keep deletions recoverable (design D2).
pub fn purge(target: &str, drive: bool) -> Vec<String> {
    let mut v = vec!["purge".into(), target.into()];
    if drive {
        v.push("--drive-use-trash=true".into());
    }
    with_log(v)
}

pub fn mkdir(target: &str) -> Vec<String> {
    with_log(vec!["mkdir".into(), target.into()])
}

pub fn copyto(src: &Path, dst: &str) -> Vec<String> {
    with_log(vec!["copyto".into(), s(src), dst.into()])
}

pub fn deletefile(target: &str) -> Vec<String> {
    with_log(vec![
        "deletefile".into(),
        target.into(),
        "--drive-use-trash=false".into(),
    ])
}

/// `rclone authorize <backend> <base64 JSON blob>`: the blob carries the OAuth client and, for
/// Drive, the scope (rclone v1.76 honours both; verified against the generated consent URL).
pub fn authorize(backend: &str, scope: Option<&str>, client: Option<(&str, &str)>) -> Vec<String> {
    use base64::Engine as _;
    let mut v = vec!["authorize".into(), backend.into()];
    let mut blob = serde_json::Map::new();
    if let Some(s) = scope {
        blob.insert("scope".into(), s.into());
    }
    if let Some((id, secret)) = client {
        blob.insert("client_id".into(), id.into());
        blob.insert("client_secret".into(), secret.into());
    }
    if !blob.is_empty() {
        let json = serde_json::Value::Object(blob).to_string();
        v.push(base64::engine::general_purpose::STANDARD.encode(json));
    }
    v.push("--auth-no-open-browser".into());
    v
}

/// Join a remote section with a path: `p_x:` + `Obsidian/Vault`.
pub fn remote_target(section: &str, path: &str) -> String {
    let p = path.trim_matches('/');
    format!("{section}:{p}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn paths() -> (PathBuf, PathBuf, PathBuf) {
        (
            PathBuf::from("/data/bisync"),
            PathBuf::from("/data/rclone-cache"),
            PathBuf::from("/cfg/filters.txt"),
        )
    }

    const BASE: &str = "bisync /v p_a:Obsidian --workdir /data/bisync --cache-dir /data/rclone-cache \
--filters-file /cfg/filters.txt --create-empty-src-dirs --compare size,modtime --resilient --recover \
--max-lock 2m --conflict-resolve none --conflict-loser num --conflict-suffix conflict \
--suffix-keep-extension --max-delete 50 --exclude ~$* --use-json-log --log-level INFO --stats 1s";

    fn argv(opts: BisyncOpts) -> String {
        let (w, c, f) = paths();
        let p = BisyncPaths {
            workdir: &w,
            cache_dir: &c,
            filters_file: &f,
            skip: &[],
        };
        bisync("/v", "p_a:Obsidian", &p, opts).join(" ")
    }

    #[test]
    fn snapshot_normal() {
        assert_eq!(argv(BisyncOpts::default()), BASE);
    }

    #[test]
    fn snapshot_variants() {
        assert_eq!(
            argv(BisyncOpts {
                dry_run: true,
                ..Default::default()
            }),
            format!("{BASE} --dry-run")
        );
        assert_eq!(
            argv(BisyncOpts {
                resync: true,
                ..Default::default()
            }),
            format!("{BASE} --resync --resync-mode newer")
        );
        assert_eq!(
            argv(BisyncOpts {
                resync: true,
                dry_run: true,
                ..Default::default()
            }),
            format!("{BASE} --resync --resync-mode newer --dry-run")
        );
        assert_eq!(
            argv(BisyncOpts {
                max_size: Some(250_000_000_000),
                ..Default::default()
            }),
            format!("{BASE} --max-size 250000000000B")
        );
        assert_eq!(
            argv(BisyncOpts {
                force: true,
                ..Default::default()
            }),
            format!("{BASE} --force")
        );
    }

    #[test]
    fn skipped_files_are_excluded_exactly() {
        let (w, c, f) = paths();
        let p = BisyncPaths {
            workdir: &w,
            cache_dir: &c,
            filters_file: &f,
            skip: &["Daily/a[1] {x}, b*?.md".into()],
        };
        let a = bisync("/v", "p_a:V", &p, BisyncOpts::default());
        let ex: Vec<_> = a
            .iter()
            .zip(a.iter().skip(1))
            .filter(|(k, _)| *k == "--exclude")
            .map(|(_, v)| v.as_str())
            .collect();
        assert_eq!(ex, ["~$*", r"/Daily/a\[1\] \{x\}, b\*\?.md"]);
    }

    #[test]
    fn remote_targets() {
        assert_eq!(remote_target("p_a", ""), "p_a:");
        assert_eq!(
            remote_target("p_a", "/Obsidian/MyVault/"),
            "p_a:Obsidian/MyVault"
        );
    }

    #[test]
    fn other_commands() {
        assert_eq!(
            deletefile("p_a:x/.ogl-probe-1.tmp")[..3].join(" "),
            "deletefile p_a:x/.ogl-probe-1.tmp --drive-use-trash=false"
        );
        assert_eq!(
            authorize("dropbox", None, None).join(" "),
            "authorize dropbox --auth-no-open-browser"
        );
        use base64::Engine as _;
        let a = authorize("drive", Some("drive.file"), Some(("cid", "csec")));
        assert_eq!(a.len(), 4);
        let blob = base64::engine::general_purpose::STANDARD
            .decode(&a[2])
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&blob).unwrap();
        assert_eq!(v["scope"], "drive.file");
        assert_eq!(v["client_id"], "cid");
        assert_eq!(v["client_secret"], "csec");
    }
}
