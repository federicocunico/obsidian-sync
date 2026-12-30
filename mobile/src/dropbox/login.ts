// Dropbox login in the browser (design D3): authorization code with PKCE, no secret. With a redirect
// URI Dropbox returns to the app; without one it shows a code for the user to paste.
import { DROPBOX_APP_KEY, SCOPES } from "../config";
import type { Account, TokenSource } from "./client";
import { DropboxError } from "./errors";

const TOKEN_URL = "https://api.dropboxapi.com/oauth2/token";
const REFRESH_MARGIN = 5 * 60_000;
const PENDING = "om-login";
/** A login page left open longer than this is not accepted on return. */
const PENDING_MAX_AGE = 60 * 60_000;

export interface Login {
  refreshToken: string;
  accessToken: string;
  expiresAt: number;
  accountId: string;
  email: string;
  name: string;
}

interface Pending {
  verifier: string;
  state: string;
  redirect: string | null;
  at: number;
}

export type KeyValue = Pick<Storage, "getItem" | "setItem" | "removeItem">;

const base64url = (b: Uint8Array): string =>
  btoa(String.fromCharCode(...b)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");

const random = (n: number): string => base64url(crypto.getRandomValues(new Uint8Array(n)));

export async function challenge(verifier: string): Promise<string> {
  return base64url(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier))));
}

/** Remember the request and return the address of Dropbox's login page. */
export async function startLogin(redirect: string | null, store: KeyValue, now = Date.now()): Promise<string> {
  const p: Pending = { verifier: random(48), state: random(24), redirect, at: now };
  store.setItem(PENDING, JSON.stringify(p));
  const q = new URLSearchParams({
    client_id: DROPBOX_APP_KEY,
    response_type: "code",
    code_challenge: await challenge(p.verifier),
    code_challenge_method: "S256",
    token_access_type: "offline",
    scope: SCOPES,
  });
  if (redirect) {
    q.set("redirect_uri", redirect);
    q.set("state", p.state);
  }
  return `https://www.dropbox.com/oauth2/authorize?${q}`;
}

function pending(store: KeyValue, now: number): Pending | null {
  try {
    const p = JSON.parse(store.getItem(PENDING) ?? "null") as Pending | null;
    return p && now - p.at < PENDING_MAX_AGE ? p : null;
  } catch {
    return null;
  }
}

/** What Dropbox brought back in the address. `null`: this is not a return from the login. */
export function readReturn(search: string, store: KeyValue, now = Date.now()): { code: string } | { error: string } | null {
  const q = new URLSearchParams(search);
  const [code, error] = [q.get("code"), q.get("error")];
  if (!code && !error) return null;
  const p = pending(store, now);
  if (!p?.redirect || q.get("state") !== p.state) return { error: "This login was not started here, or took too long. Try again." };
  if (error === "access_denied") return { error: "Access was not granted." };
  return code ? { code } : { error: `Dropbox did not complete the login (${error}).` };
}

type TokenAnswer = {
  access_token?: string;
  refresh_token?: string;
  expires_in?: number;
  account_id?: string;
  error?: string;
};

async function tokenRequest(params: Record<string, string>, doFetch: typeof fetch): Promise<TokenAnswer> {
  let res: Response;
  try {
    res = await doFetch(TOKEN_URL, {
      method: "POST",
      body: new URLSearchParams({ ...params, client_id: DROPBOX_APP_KEY }),
      signal: AbortSignal.timeout(60_000),
    });
  } catch {
    throw new DropboxError("network", "Dropbox cannot be reached");
  }
  if (res.status >= 500 || res.status === 429) throw new DropboxError("network", "Dropbox is not working right now");
  const body = (await res.json().catch(() => ({}))) as TokenAnswer;
  if (!res.ok) throw new DropboxError("auth", "Dropbox refused the login", body.error ?? "");
  return body;
}

/** Exchange the code for a login. The account's name is filled in by the caller. */
export async function finishLogin(code: string, store: KeyValue, doFetch: typeof fetch = (...a) => fetch(...a), now = Date.now()): Promise<Login> {
  const p = pending(store, now);
  if (!p) throw new DropboxError("auth", "This code belongs to a login that expired. Get a new code.");
  const t = await tokenRequest(
    { grant_type: "authorization_code", code: code.trim(), code_verifier: p.verifier, ...(p.redirect ? { redirect_uri: p.redirect } : {}) },
    doFetch,
  ).catch((e: unknown) => {
    if (e instanceof DropboxError && e.kind === "auth") throw new DropboxError("auth", "Dropbox did not accept the code. Get a new one.", e.summary);
    throw e;
  });
  if (!t.access_token || !t.refresh_token) throw new DropboxError("auth", "Dropbox did not complete the login. Try again.");
  store.removeItem(PENDING);
  return {
    refreshToken: t.refresh_token,
    accessToken: t.access_token,
    expiresAt: now + (t.expires_in ?? 0) * 1000,
    accountId: t.account_id ?? "",
    email: "",
    name: "",
  };
}

export const withAccount = (l: Login, a: Account): Login => ({ ...l, accountId: a.account_id, email: a.email, name: a.name.display_name });

/** Tokens of the stored login, renewed before they expire. One renewal at a time. */
export class Session implements TokenSource {
  private renewal: Promise<string> | null = null;

  constructor(
    private login: Login,
    private readonly save: (l: Login) => Promise<void>,
    private readonly doFetch: typeof fetch = (...a) => fetch(...a),
    private readonly now: () => number = Date.now,
  ) {}

  get current(): Login {
    return this.login;
  }

  async token(renew = false): Promise<string> {
    if (!renew && this.login.expiresAt - REFRESH_MARGIN > this.now()) return this.login.accessToken;
    this.renewal ??= this.refresh().finally(() => (this.renewal = null));
    return this.renewal;
  }

  private async refresh(): Promise<string> {
    const t = await tokenRequest({ grant_type: "refresh_token", refresh_token: this.login.refreshToken }, this.doFetch);
    if (!t.access_token) throw new DropboxError("auth", "Dropbox refused the login");
    this.login = { ...this.login, accessToken: t.access_token, expiresAt: this.now() + (t.expires_in ?? 0) * 1000 };
    await this.save(this.login);
    return this.login.accessToken;
  }
}
