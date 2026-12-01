//! MEGA accounts (experimental; remote-accounts spec). The password is obscured with
//! `rclone obscure -`, reading it from stdin so it never appears in a command line, and stored
//! only in the user-only `rclone.conf` (`pass = …`, redacted from every log).

use std::path::Path;
use std::process::Stdio;

use tokio::io::AsyncWriteExt;

pub const EXPERIMENTAL_WARNING: &str = "MEGA support is experimental. An account with two-step verification cannot sync unattended: turn it off for this account, or use Dropbox or OneDrive.";

/// Obscure a password with rclone's reversible config obfuscation.
pub async fn obscure(rclone: &Path, password: &str) -> Result<String, String> {
    if password.is_empty() {
        return Err("Enter the password of your MEGA account".into());
    }
    let mut cmd = tokio::process::Command::new(rclone);
    cmd.args(["obscure", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start the sync engine: {e}"))?;
    {
        let mut stdin = child.stdin.take().ok_or("no stdin")?;
        stdin
            .write_all(password.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().await.map_err(|e| e.to_string())?;
    let obscured = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || obscured.is_empty() {
        return Err("Could not store the password".into());
    }
    Ok(obscured)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn obscured_password_reveals_back_and_is_redacted() {
        let Some(bin) = crate::rclone::runner::test_binary() else {
            return;
        };
        let secret = "correct horse battery staple ü";
        let o = obscure(&bin, secret).await.unwrap();
        assert_ne!(o, secret);
        let reveal = std::process::Command::new(&bin)
            .args(["reveal", &o])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&reveal.stdout).trim(), secret);
        assert!(obscure(&bin, "").await.is_err());
        // The stored form never reaches logs.
        let red = crate::rclone::redact::line(&format!("pass = {o}"));
        assert!(!red.contains(&o), "{red}");
        let red = crate::rclone::redact::line(&format!(r#"{{"password":"{secret}"}}"#));
        assert!(!red.contains("horse"), "{red}");
    }
}
