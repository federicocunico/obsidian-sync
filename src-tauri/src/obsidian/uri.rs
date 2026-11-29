//! `obsidian://open?path=…` (obsidian-launcher spec: open Obsidian on the configured vault).

use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};

/// `encodeURIComponent` semantics: everything except `A–Z a–z 0–9 - _ . ! ~ * ' ( )` is
/// encoded. We additionally encode `! * ' ( )` to be safe with URI handlers.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

pub fn open_vault_uri(vault_path: &str) -> String {
    format!(
        "obsidian://open?path={}",
        utf8_percent_encode(vault_path, COMPONENT)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_examples() {
        assert_eq!(
            open_vault_uri("/Users/me/My Notes #1"),
            "obsidian://open?path=%2FUsers%2Fme%2FMy%20Notes%20%231"
        );
        assert_eq!(
            open_vault_uri(r"C:\Users\me\Vault"),
            "obsidian://open?path=C%3A%5CUsers%5Cme%5CVault"
        );
    }

    #[test]
    fn reserved_and_non_ascii() {
        assert_eq!(open_vault_uri("/a&b"), "obsidian://open?path=%2Fa%26b");
        assert_eq!(open_vault_uri("/100%"), "obsidian://open?path=%2F100%25");
        assert_eq!(
            open_vault_uri("/a+b=c?d"),
            "obsidian://open?path=%2Fa%2Bb%3Dc%3Fd"
        );
        assert_eq!(
            open_vault_uri("/Café/日記"),
            "obsidian://open?path=%2FCaf%C3%A9%2F%E6%97%A5%E8%A8%98"
        );
        assert_eq!(
            open_vault_uri("/keep-_.~"),
            "obsidian://open?path=%2Fkeep-_.~"
        );
    }
}
