//! argv builders for every rclone invocation (design D5, D8). `--config` is added by the runner.

use std::path::Path;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BisyncOpts {
    /// Initial or guided resync (`--resync --resync-mode newer`).
    pub resync: bool,
    pub dry_run: bool,
    /// Only after the explicit "Confirm deletions" action.
    pub force: bool,
}

pub struct BisyncPaths<'a> {
    pub workdir: &'a Path,
    pub cache_dir: &'a Path,
    pub filters_file: &'a Path,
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

pub fn lsjson_file(target: &str) -> Vec<String> {
    with_log(vec!["lsjson".into(), target.into()])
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

pub fn authorize(backend: &str, client: Option<(&str, &str)>) -> Vec<String> {
    let mut v = vec![
        "authorize".into(),
        backend.into(),
        "--auth-no-open-browser".into(),
    ];
    if let Some((id, secret)) = client {
        v.push(id.into());
        v.push(secret.into());
    }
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
--suffix-keep-extension --max-delete 50 --use-json-log --log-level INFO --stats 1s";

    fn argv(opts: BisyncOpts) -> String {
        let (w, c, f) = paths();
        let p = BisyncPaths {
            workdir: &w,
            cache_dir: &c,
            filters_file: &f,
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
                force: false
            }),
            format!("{BASE} --resync --resync-mode newer --dry-run")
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
            authorize("dropbox", None).join(" "),
            "authorize dropbox --auth-no-open-browser"
        );
    }
}
