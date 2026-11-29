//! "Is Obsidian installed?" check (design D11).

/// Whether the `obsidian://` handler (and so Obsidian) is available.
pub fn obsidian_installed() -> bool {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .args(["-Ra", "Obsidian"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};
        use winreg::RegKey;
        let has = |root, path: &str| RegKey::predef(root).open_subkey(path).is_ok();
        has(
            HKEY_CURRENT_USER,
            r"Software\Classes\obsidian\shell\open\command",
        ) || has(HKEY_CLASSES_ROOT, r"obsidian\shell\open\command")
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        // Dev/test only: Linux is not a supported platform.
        std::process::Command::new("xdg-mime")
            .args(["query", "default", "x-scheme-handler/obsidian"])
            .output()
            .map(|o| o.status.success() && !o.stdout.trim_ascii().is_empty())
            .unwrap_or(false)
    }
}

pub const OBSIDIAN_DOWNLOAD_URL: &str = "https://obsidian.md/download";
