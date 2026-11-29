// Account profiles: add (Service Account / Drive login / Dropbox), choose folder, validate, bind.
// Shared by the wizard's account step and the Settings window (remote-accounts spec).
import { api, errText, events } from "../api";
import { banner, button, clear, copyText, h } from "../dom";
import { bytes, duration, localDateTime, stepIcon } from "../format";
import { S } from "../strings";
import type { Profile, ProfileKind, ProfilesDto, StepResult, ValidationReport } from "../types";

export interface AccountsOptions {
  /** Called after a profile was validated and bound to the vault. */
  onBound: (resyncRequired: boolean) => void;
  /** Wizard mode hides delete/rename and auto-binds after a passing validation. */
  wizard: boolean;
}

export function accountsView(root: HTMLElement, opts: AccountsOptions): () => void {
  let data: ProfilesDto = { profiles: [], bound: null, pending_vault: null };
  let selected: string | null = null;
  let report: ValidationReport | null = null;
  let live: StepResult[] = [];
  let busy = false;
  let error: string | null = null;
  let adding: ProfileKind | null = null;
  let oauthMsg: string | null = null;

  const unlisten: Promise<() => void>[] = [
    events.validationStep((s) => {
      live = [...live.filter((x) => x.step !== s.step), s];
      render();
    }),
    events.oauth((s) => {
      oauthMsg =
        s.state === "waiting_for_browser" ? "Waiting for browser login… Approve access in the page that opened." :
        s.state === "starting" ? "Starting login…" :
        s.state === "connected" ? "Connected" :
        s.state === "failed" ? `Login failed: ${s.reason}` :
        s.state === "timed_out" ? "Login timed out after 5 minutes" : "Login cancelled";
      render();
    }),
  ];

  async function load() {
    data = await api.listProfiles();
    if (!selected) selected = data.bound ?? data.profiles[0]?.id ?? null;
    render();
  }

  async function act(f: () => Promise<void>) {
    busy = true;
    error = null;
    render();
    try {
      await f();
    } catch (e) {
      error = errText(e);
    } finally {
      busy = false;
      render();
    }
  }

  function validate(p: Profile, createMissing: boolean) {
    live = [];
    report = null;
    void act(async () => {
      report = await api.validateProfile(p.id, createMissing);
      await load();
      if (report.passed && opts.wizard) {
        const r = await api.bindProfile(p.id);
        await load();
        opts.onBound(r.resync_required);
      }
    });
  }

  function stepsList(steps: StepResult[]): HTMLElement {
    const byStep = new Map(steps.map((s) => [s.step, s]));
    const order = ["config", "connect", "target", "quota", "write_probe"] as const;
    return h("ol", { class: "steps" }, order.map((k) => {
      const s = byStep.get(k);
      const status = s?.status ?? "not_run";
      return h("li", { class: `step ${status}` },
        h("span", { class: "icon" }, stepIcon(status)),
        h("span", { class: "title" }, S.steps[k]),
        s && s.status !== "running" && s.status !== "not_run" ? h("span", { class: "muted" }, ` ${duration(s.duration_ms)}`) : null,
        s?.status === "not_run" ? h("span", { class: "muted" }, " not run") : null,
        s?.detail ? h("div", { class: "detail" }, s.detail) : null,
        s?.cause ? h("div", { class: "cause" }, s.cause) : null,
        s?.fixes.length ? h("ul", { class: "fixes" }, s.fixes.map((f) => h("li", {}, f))) : null,
        s?.excerpt ? h("pre", { class: "excerpt" }, s.excerpt) : null,
      );
    }));
  }

  function targetEditor(p: Profile): HTMLElement {
    const isDrive = p.kind !== "dropbox_oauth";
    const sa = p.kind === "drive_service_account";
    const current = p.target ? (p.target.folder_id ?? `/${p.target.path}`) : "";
    const input = h("input", { type: "text", value: current, placeholder: sa ? "Folder ID or https://drive.google.com/drive/folders/…" : isDrive ? "Path under My Drive, e.g. Obsidian/MyVault" : "/Obsidian/MyVault" });
    return h("div", {},
      isDrive && !sa ? h("p", { class: "muted" }, "With Google login the launcher creates this folder and only sees the files it syncs itself. To bring an existing vault, keep it in the local vault folder: the initial sync uploads it.") : null,
      h("div", { class: "row" },
      h("label", {}, "Remote folder ", input),
      button("Save folder", () => act(async () => {
        await api.setProfileTarget(p.id, input.value, sa);
        report = null;
        await load();
      }), "", busy),
    ));
  }

  function detail(p: Profile): HTMLElement {
    const steps = live.length ? live : report?.steps ?? [];
    const bound = data.bound === p.id;
    return h("section", { class: "card" },
      h("h3", {}, p.label, " ", h("span", { class: "muted" }, S.kinds[p.kind])),
      p.client_email ? h("p", {},
        "Share the Drive folder (or Shared Drive) with ", h("code", {}, p.client_email),
        " as Editor / Content manager. ",
        button("Copy", () => void copyText(p.client_email!), "small")) : null,
      p.identity ? h("p", {}, "Connected as ", h("strong", {}, p.identity)) : null,
      p.validated_at ? h("p", { class: "muted" }, `Validated ${localDateTime(p.validated_at)}`) : h("p", { class: "muted" }, "Not validated"),
      targetEditor(p),
      h("div", { class: "row" },
        button(report && !report.passed ? "Retry" : "Validate", () => validate(p, false), "primary", busy || !p.target),
        report?.can_create_folder ? button("Create folder", () => {
          if (confirm("Create this folder on the remote?")) validate(p, true);
        }, "", busy) : null,
        report?.diag_file ? button("View diagnostics", () => { location.hash = `#/logs?file=${encodeURIComponent(report!.diag_file!)}`; }, "") : null,
        !opts.wizard && p.validated_at && !bound ? button("Bind to vault", () => act(async () => {
          if (!confirm("Binding another account pauses automatic sync until the guided resync completes. Continue?")) return;
          const r = await api.bindProfile(p.id);
          await load();
          opts.onBound(r.resync_required);
        }), "", busy) : null,
        p.kind !== "drive_service_account" ? button("Log in again", () => act(async () => {
          await api.startOauth({ kind: p.kind, label: p.label, profile_id: p.id });
          await load();
        }), "", busy) : null,
        !opts.wizard && !bound ? button("Delete", () => act(async () => {
          if (!confirm(`Delete “${p.label}” and its stored credentials?`)) return;
          await api.deleteProfile(p.id);
          selected = null;
          await load();
        }), "danger", busy) : null,
        opts.wizard && report && !report.passed ? button("Choose another account", () => { selected = null; report = null; live = []; render(); }) : null,
      ),
      steps.length ? stepsList(steps) : null,
      report?.quota ? h("p", { class: "muted" }, `Quota: total ${bytes(report.quota.total)}, used ${bytes(report.quota.used)}, free ${bytes(report.quota.free)}`) : null,
      report?.passed ? banner("ok", "All checks passed.") : null,
    );
  }

  function addForm(kind: ProfileKind): HTMLElement {
    const label = h("input", { type: "text", placeholder: "Label, e.g. Personal Drive" });
    if (kind === "drive_service_account") {
      const key = h("input", { type: "text", placeholder: "Path to the JSON key", readOnly: true });
      const folder = h("input", { type: "text", placeholder: "Folder ID or Drive folder URL" });
      const shared = h("input", { type: "text", placeholder: "Shared Drive ID (optional)" });
      return h("section", { class: "card" },
        h("h3", {}, S.kinds[kind]),
        h("label", {}, "Label ", label),
        h("div", { class: "row" }, key, button("Choose key file…", async () => { key.value = (await api.pickKeyFile()) ?? key.value; })),
        h("label", {}, "Target folder ", folder),
        h("label", {}, "Shared Drive ", shared),
        h("div", { class: "row" },
          button("Add account", () => act(async () => {
            const p = await api.addSaProfile(label.value, key.value, folder.value, shared.value || null);
            adding = null;
            selected = p.id;
            await load();
          }), "primary", busy),
          button("Cancel", () => { adding = null; render(); })),
      );
    }
    const google = kind === "drive_oauth";
    const cid = h("input", { type: "text", placeholder: google ? "Client ID (….apps.googleusercontent.com)" : "App key (optional)" });
    const csec = h("input", { type: "password", placeholder: google ? "Client secret" : "App secret (optional)" });
    return h("section", { class: "card" },
      h("h3", {}, S.kinds[kind]),
      h("label", {}, "Label ", label),
      google
        ? h("div", {},
          h("p", {}, "Google login uses your own OAuth client (created once, free). Paste its client ID and secret:"),
          h("label", {}, "Client ID ", cid),
          h("label", {}, "Client secret ", csec),
          h("details", {}, h("summary", {}, "How to get them (about 10 minutes, once)"),
            h("ol", {},
              h("li", {}, "Open console.cloud.google.com and create a project."),
              h("li", {}, "APIs & Services → Library: enable “Google Drive API”."),
              h("li", {}, "Google Auth Platform → Branding: app name and your email. Audience: External."),
              h("li", {}, "Data access: add only the scope …/auth/drive.file."),
              h("li", {}, "Audience: “Publish app” so the status is In production (Testing expires the login after 7 days)."),
              h("li", {}, "Clients → Create client → type “Desktop app”. Copy the client ID and secret here.")),
            button("Open the full guide", () => void api.openExternal("readme_accounts"), "small")))
        : h("details", {}, h("summary", {}, "Advanced: use your own Dropbox app"),
          h("p", { class: "muted" }, "Optional. Without it, rclone's Dropbox app is used."), cid, csec),
      oauthMsg ? h("p", { class: "muted" }, oauthMsg) : null,
      h("div", { class: "row" },
        button("Log in with browser", () => act(async () => {
          const p = await api.startOauth({ kind, label: label.value, client_id: cid.value || undefined, client_secret: csec.value || undefined });
          adding = null;
          oauthMsg = null;
          selected = p.id;
          await load();
        }), "primary", busy),
        busy ? button("Cancel login", () => void api.cancelOauth()) : button("Cancel", () => { adding = null; render(); })),
    );
  }

  function render() {
    const list = h("ul", { class: "profiles" }, data.profiles.map((p) =>
      h("li", { class: p.id === selected ? "selected" : "" },
        h("button", { class: "link", onclick: () => { selected = p.id; report = null; live = []; render(); } },
          p.label, " ", h("span", { class: "muted" }, S.kinds[p.kind]),
          data.bound === p.id ? h("span", { class: "badge" }, "bound") : null,
          p.validated_at ? h("span", { class: "badge ok" }, "validated") : null))));
    const sel = data.profiles.find((p) => p.id === selected);
    clear(root,
      h("div", { class: "accounts" },
        h("div", { class: "row" },
          h("strong", {}, "Add account: "),
          (["drive_service_account", "drive_oauth", "dropbox_oauth"] as const).map((k) =>
            button(S.kinds[k], () => { adding = k; render(); }, adding === k ? "selected" : ""))),
        error ? banner("error", error) : null,
        adding ? addForm(adding) : null,
        data.profiles.length ? list : h("p", { class: "muted" }, "No accounts yet."),
        sel && !adding ? detail(sel) : null,
      ));
  }

  void load();
  return () => unlisten.forEach((u) => void u.then((f) => f()));
}
