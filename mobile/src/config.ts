// Phone app constants (design D3, D4).

/** The project's public Dropbox app key, as in src-tauri/src/accounts/public_apps.rs (a test keeps
 *  the two equal). It identifies a PKCE public client: it is not a secret. */
export const BUILT_IN_APP_KEY = "f88wnrltis1mdpn";

const override = (import.meta.env?.VITE_DROPBOX_APP_KEY as string | undefined)?.trim();
export const DROPBOX_APP_KEY = override || BUILT_IN_APP_KEY;

/** A subset of the Dropbox app's permissions: the phone never needs files.metadata.write. */
export const SCOPES = "account_info.read files.metadata.read files.content.read files.content.write";

export const DEFAULT_VAULT_FOLDER = "/Obsidian";

/** Attachments are downloaded and stored in pieces: a multiple of Dropbox's 4 MiB hash block. */
export const HASH_BLOCK = 4 * 1024 * 1024;
export const CHUNK = 2 * HASH_BLOCK;

/** Dropbox's limit for a single upload request. */
export const MAX_UPLOAD = 150 * 1024 * 1024;

export const NOTICE = "Unofficial — not affiliated with Obsidian";
export const REPO_URL = "https://github.com/federicocunico/obsidian-sync";
