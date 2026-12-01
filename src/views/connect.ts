// Shared account pieces: provider forms (one-click Dropbox and OneDrive, advanced Google,
// experimental MEGA) and the step-by-step connection check against the vault folder
// (remote-accounts spec).
import { api, errText, events } from "../api";
import { banner, button, h } from "../dom";
import { bytes, duration, stepIcon } from "../format";
import { S } from "../strings";
import type { OauthState, Profile, ProfileKind, ProviderDto, StepResult, ValidationReport } from "../types";

export function oauthText(s: OauthState): string {
  switch (s.state) {
    case "starting":
      return "Starting login…";
    case "waiting_for_browser":
      return "Waiting for you in the browser… Approve access in the page that opened.";
    case "connected":
      return "Connected";
    case "failed":
      return s.reason;
    case "timed_out":
      return "Login timed out after 5 minutes";
    case "cancelled":
      return "Login cancelled";
  }
}

export function stepsList(steps: StepResult[]): HTMLElement {
  const byStep = new Map(steps.map((s) => [s.step, s]));
  const order = ["config", "connect", "target", "quota", "write_probe"] as const;
  return h("ol", { class: "steps" }, order.map((k) => {
    const s = byStep.get(k);
    const status = s?.status ?? "not_run";
    return h("li", { class: `step ${status}` },
      h("span", { class: "step-icon" }, stepIcon(status)),
      h("span", {}, S.steps[k]),
      s && s.status !== "running" && s.status !== "not_run" ? h("span", { class: "muted small" }, ` ${duration(s.duration_ms)}`) : null,
      s?.detail ? h("div", { class: "detail small" }, s.detail) : null,
      s?.cause ? h("div", { class: "cause" }, s.cause) : null,
      s?.fixes.length ? h("ul", { class: "fixes small" }, s.fixes.map((f) => h("li", {}, f))) : null,
      s?.excerpt ? h("pre", { class: "excerpt" }, s.excerpt) : null);
  }));
}

/** A connection check with live steps. */
export class Checker {
  live: StepResult[] = [];
  report: ValidationReport | null = null;
  running = false;
  private unlisten: Promise<() => void>;

  constructor(private onChange: () => void) {
    this.unlisten = events.validationStep((s) => {
      if (!this.running) return;
      this.live = [...this.live.filter((x) => x.step !== s.step), s];
      this.onChange();
    });
  }

  async run(accountId: string): Promise<ValidationReport> {
    this.live = [];
    this.report = null;
    this.running = true;
    this.onChange();
    try {
      // The vault folder (default /Obsidian) is created when it is missing.
      this.report = await api.validateProfile(accountId, true);
      return this.report;
    } finally {
      this.running = false;
      this.onChange();
    }
  }

  view(): HTMLElement | null {
    const steps = this.live.length ? this.live : this.report?.steps ?? [];
    if (!steps.length && !this.running) return null;
    const r = this.report;
    return h("div", { class: "checker" },
      stepsList(steps),
      r?.quota ? h("p", { class: "muted small" }, `Storage: ${bytes(r.quota.used)} used of ${bytes(r.quota.total)}, ${bytes(r.quota.free)} free`) : null,
      r?.passed ? banner("ok", "All checks passed.") : null,
      r && !r.passed && r.diag_file ? h("a", { href: `#/logs?file=${encodeURIComponent(r.diag_file)}` }, "View diagnostics") : null);
  }

  dispose(): void {
    void this.unlisten.then((f) => f());
  }
}

/** Login (or re-login) state for one provider, rendered by its owner. */
export class Login {
  busy = false;
  message: string | null = null;
  error: string | null = null;
  private unlisten: Promise<() => void>;

  constructor(private onChange: () => void) {
    this.unlisten = events.oauth((s) => {
      if (!this.busy) return;
      this.message = oauthText(s);
      this.onChange();
    });
  }

  async run(f: () => Promise<Profile>): Promise<Profile | null> {
    this.busy = true;
    this.error = null;
    this.message = null;
    this.onChange();
    try {
      return await f();
    } catch (e) {
      this.error = errText(e);
      return null;
    } finally {
      this.busy = false;
      this.onChange();
    }
  }

  status(): HTMLElement | null {
    if (this.busy) {
      return h("div", { class: "waiting" },
        h("p", {}, this.message ?? "Starting…"),
        button("Cancel", () => void api.cancelOauth()));
    }
    return this.error ? banner("error", this.error) : null;
  }

  dispose(): void {
    void this.unlisten.then((f) => f());
  }
}

function providerIcon(kind: ProfileKind): HTMLElement {
  const span = h("span", { class: `provider-icon ${kind}`, "aria-hidden": "true" });
  const path = kind === "dropbox_oauth"
    ? '<path d="M7 3 2 6.5 7 10l5-3.5zM17 3l-5 3.5L17 10l5-3.5zM2 13.5 7 17l5-3.5L7 10zM17 10l-5 3.5 5 3.5 5-3.5zM7 18.5l5 3.5 5-3.5-5-3.5z"/>'
    : '<path d="M7 18h11a4 4 0 0 0 .6-7.95A6 6 0 0 0 7.1 8.5 4.75 4.75 0 0 0 7 18z"/>';
  span.innerHTML = `<svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${path}</svg>`;
  return span;
}

/** One-click provider card (Dropbox, OneDrive). */
export function providerCard(p: ProviderDto, onClick: () => void, disabled: boolean): HTMLElement {
  const text = p.kind === "dropbox_oauth"
    ? "Log in with your browser. Nothing else to set up."
    : "Personal Microsoft accounts (Outlook, Hotmail, Microsoft 365 Personal/Family).";
  const unavailable = p.kind === "onedrive_personal" && !p.one_click;
  return h("button", { type: "button", class: "provider-card", onclick: onClick, disabled: disabled || unavailable },
    h("span", { class: "row nowrap" }, providerIcon(p.kind), h("span", { class: "provider-name" }, S.provider[p.kind])),
    h("span", { class: "muted" }, text),
    h("span", { class: "cta" }, unavailable ? "Not available in this build" : "Log in with browser →"));
}

/** A form built once; `refresh` updates only its login status (typed values are kept). */
export interface Form {
  el: HTMLElement;
  refresh: () => void;
}

/** Google Drive (advanced): own OAuth client, or a Service Account key. */
export function googleForm(login: Login, onDone: (p: Profile) => void, onCancel: () => void): Form {
  let sa = false;
  const box = h("div", { class: "card form" });
  const slot = h("div", {});
  const refresh = () => slot.replaceChildren(login.status() ?? "");
  const render = () => {
    const label = h("input", { type: "text", value: "Google Drive", "aria-label": "Label" });
    if (sa) {
      const key = h("input", { type: "text", placeholder: "Path to the JSON key", readOnly: true, "aria-label": "Key file" });
      const folder = h("input", { type: "text", placeholder: "Folder ID or Drive folder URL", "aria-label": "Shared folder" });
      const shared = h("input", { type: "text", placeholder: "Shared Drive ID (optional)", "aria-label": "Shared Drive ID" });
      box.replaceChildren(
        h("h3", {}, S.kinds.drive_service_account),
        h("p", { class: "small" }, "For teams: the folder you share with the Service Account becomes this account's vault folder."),
        h("label", { class: "field-label" }, "Label"), label,
        h("div", { class: "row nowrap" }, key, button("Choose key file…", async () => { key.value = (await api.pickKeyFile()) ?? key.value; })),
        h("label", { class: "field-label" }, "Shared folder"), folder,
        h("label", { class: "field-label" }, "Shared Drive"), shared,
        h("div", { class: "row" },
          button("Add account", async () => {
            const p = await login.run(() => api.addSaProfile(label.value, key.value, folder.value, shared.value || null));
            if (p) onDone(p);
          }, "primary", login.busy),
          button("Use a user login instead", () => { sa = false; render(); }, "link"),
          button("Cancel", onCancel, "link")),
        slot);
      refresh();
      return;
    }
    const cid = h("input", { type: "text", placeholder: "Client ID (….apps.googleusercontent.com)", "aria-label": "Client ID" });
    const csec = h("input", { type: "password", placeholder: "Client secret", "aria-label": "Client secret" });
    box.replaceChildren(
      h("h3", {}, "Google Drive ", h("span", { class: "tag" }, "ADVANCED")),
      h("p", { class: "small" }, "Google login needs your own OAuth client (free, about 10 minutes, once). Obsidian Manager then sees only the files it creates."),
      h("details", {}, h("summary", {}, "How to create it"),
        h("ol", { class: "small" },
          h("li", {}, "Open console.cloud.google.com and create a project."),
          h("li", {}, "APIs & Services → Library: enable “Google Drive API”."),
          h("li", {}, "Google Auth Platform → Branding: app name and your email. Audience: External."),
          h("li", {}, "Data access: add only the scope …/auth/drive.file."),
          h("li", {}, "Audience: “Publish app” (Testing expires the login after 7 days)."),
          h("li", {}, "Clients → Create client → “Desktop app”. Paste the client ID and secret here.")),
        button("Open the full guide", () => void api.openExternal("readme_accounts"), "small")),
      h("label", { class: "field-label" }, "Label"), label,
      h("label", { class: "field-label" }, "Client ID"), cid,
      h("label", { class: "field-label" }, "Client secret"), csec,
      h("div", { class: "row" },
        button("Log in with browser", async () => {
          const p = await login.run(() => api.startOauth({ kind: "drive_oauth", label: label.value, client_id: cid.value || undefined, client_secret: csec.value || undefined }));
          if (p) onDone(p);
        }, "primary", login.busy),
        button("Use a Service Account key", () => { sa = true; render(); }, "link"),
        button("Cancel", onCancel, "link")),
      slot);
    refresh();
  };
  render();
  return { el: box, refresh };
}

/** MEGA (experimental): warning first, then email and password. */
export function megaForm(login: Login, warning: string, onDone: (p: Profile) => void, onCancel: () => void, existing?: Profile): Form {
  const slot = h("div", {});
  const refresh = () => slot.replaceChildren(login.status() ?? "");
  const email = h("input", { type: "email", value: existing?.identity ?? "", autocomplete: "username", "aria-label": "Email" });
  const pass = h("input", { type: "password", autocomplete: "current-password", "aria-label": "Password" });
  const label = h("input", { type: "text", value: existing?.label ?? "MEGA", "aria-label": "Label" });
  const el = h("div", { class: "card form" },
    h("h3", {}, "MEGA ", h("span", { class: "tag warn" }, "EXPERIMENTAL")),
    banner("warn", warning),
    h("label", { class: "field-label" }, "Email"), email,
    h("label", { class: "field-label" }, "Password"), pass,
    existing ? null : h("label", { class: "field-label" }, "Label"), existing ? null : label,
    h("p", { class: "muted small" }, "The password is stored only on this computer, readable only by you, and never written to logs."),
    h("div", { class: "row" },
      button(existing ? "Save" : "Connect", async () => {
        const p = await login.run(() => api.addMegaProfile(label.value, email.value, pass.value, existing?.id ?? null));
        if (p) onDone(p);
      }, "primary"),
      button("Cancel", onCancel, "link")),
    slot);
  refresh();
  return { el, refresh };
}
