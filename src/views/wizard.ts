// First-run wizard (onboarding spec): vault → account → interval → initial resync preview + run.
import { api, errText } from "../api";
import { banner, button, clear, h } from "../dom";
import { outcomeLabel, parseInterval } from "../format";
import type { PreviewDto, StatusDto, VaultCheck, WizardStep } from "../types";
import { accountsView } from "./accounts";
import { obsidianGuidance } from "./status";

const ORDER: WizardStep[] = ["vault", "account", "interval", "initial_resync"];
const TITLES: Record<WizardStep, string> = {
  vault: "1. Vault folder",
  account: "2. Account and remote folder",
  interval: "3. Sync interval",
  initial_resync: "4. Initial sync",
};

export function wizardView(root: HTMLElement, status: StatusDto): () => void {
  const decision = status.boot.stage === "onboarding" ? status.boot.decision : null;
  let step: WizardStep = decision && decision.kind === "onboarding" ? decision.step : "vault";
  const notice = decision && decision.kind === "onboarding" ? decision.notice : null;
  let vault: VaultCheck | null = null;
  let vaultInput = "";
  let intervalRaw = "5";
  let error: string | null = null;
  let busy = false;
  let preview: PreviewDto | null = null;
  let confirmed = false;
  let disposeAccounts: (() => void) | null = null;
  let done = false;
  let guidanceEl: HTMLElement | null = null;

  void (async () => {
    const cfg = await api.getConfig();
    const profiles = await api.listProfiles();
    vaultInput = cfg.vault?.path ?? profiles.pending_vault ?? "";
    intervalRaw = String(cfg.sync.interval_min || 5);
    if (vaultInput) {
      try {
        vault = await api.checkVault(vaultInput);
      } catch {
        vault = null;
      }
    }
    render();
  })();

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

  function go(s: WizardStep) {
    if (s !== "account" && accountsHost) {
      disposeAccounts?.();
      disposeAccounts = null;
      accountsHost = null;
    }
    step = s;
    error = null;
    render();
  }

  function vaultStep(): HTMLElement {
    const input = h("input", { type: "text", value: vaultInput, placeholder: "Choose the local vault folder", oninput: (e: Event) => { vaultInput = (e.target as HTMLInputElement).value; } });
    return h("div", {},
      h("p", {}, "Pick the folder that holds (or will hold) your Obsidian vault."),
      h("div", { class: "row" }, input,
        button("Choose folder…", async () => {
          const p = await api.pickFolder();
          if (p) {
            vaultInput = p;
            await act(async () => { vault = await api.checkVault(p); });
          }
        })),
      vault?.warning ? banner("warn", vault.warning) : null,
      vault && !vault.warning ? banner("ok", `Obsidian vault found: ${vault.path}`) : null,
      h("div", { class: "row end" },
        button("Next", () => act(async () => {
          vault = await api.checkVault(vaultInput);
          await api.setVault(vault.path, parseIntervalOr5());
          go("account");
        }), "primary", busy || !vaultInput.trim())),
    );
  }

  function parseIntervalOr5(): number {
    const r = parseInterval(intervalRaw);
    return r.ok ? r.value : 5;
  }

  let accountsHost: HTMLElement | null = null;

  function accountStep(): HTMLElement {
    if (!accountsHost) {
      accountsHost = h("div", {});
      disposeAccounts = accountsView(accountsHost, {
        wizard: true,
        onBound: () => go("interval"),
      });
    }
    const host = accountsHost;
    return h("div", {},
      h("p", {}, "Add or choose an account, set the remote folder and validate it. You can continue once every check passes."),
      host,
      h("div", { class: "row end" },
        button("Back", () => go("vault")),
        button("Next", () => go("interval"), "primary", true)),
    );
  }

  function intervalStep(): HTMLElement {
    const r = parseInterval(intervalRaw);
    const input = h("input", { type: "number", min: "1", max: "120", value: intervalRaw, oninput: (e: Event) => { intervalRaw = (e.target as HTMLInputElement).value; render(); } });
    return h("div", {},
      h("label", {}, "Sync every ", input, " minutes while Obsidian is open"),
      !r.ok ? banner("error", r.error) : null,
      h("div", { class: "row end" },
        button("Back", () => go("account")),
        button("Next", () => act(async () => {
          if (!r.ok) return;
          await api.saveSettings({ interval_min: r.value });
          go("initial_resync");
        }), "primary", busy || !r.ok)),
    );
  }

  function resyncStep(): HTMLElement {
    const p = preview && preview.summary.outcome === "Success" ? preview.preview : undefined;
    return h("div", {},
      notice ? banner("info", notice) : null,
      h("p", {}, "Before the first two-way sync, the launcher previews what will change. Nothing is modified until you confirm."),
      !preview ? h("div", { class: "row" }, button(busy ? "Previewing…" : "Preview initial sync", () => act(async () => { preview = await api.previewResync(); }), "primary", busy)) : null,
      preview && preview.summary.outcome !== "Success" ? banner("error", `${outcomeLabel[preview.summary.outcome]}: ${preview.summary.cause?.cause ?? ""}`) : null,
      p ? h("table", { class: "counts" },
        h("tr", {}, h("th", {}, "Upload to remote"), h("td", {}, String(p.uploads.copies))),
        h("tr", {}, h("th", {}, "Download to this computer"), h("td", {}, String(p.downloads.copies))),
        h("tr", {}, h("th", {}, "Already in sync (kept)"), h("td", {}, String(p.unchanged)))) : null,
      p?.both_sides_non_empty ? banner("warn", "Both the vault and the remote folder contain notes. Files that differ resolve to the newer copy.") : null,
      p && preview?.summary.outcome === "Success" ? h("label", { class: "check" },
        h("input", { type: "checkbox", checked: confirmed, onchange: (e: Event) => { confirmed = (e.target as HTMLInputElement).checked; render(); } }),
        " I reviewed the preview") : null,
      h("div", { class: "row end" },
        button("Back", () => { preview = null; confirmed = false; go("interval"); }),
        preview ? button("View log", () => { location.hash = `#/logs?file=${encodeURIComponent(preview!.summary.log_file)}`; }) : null,
        button(busy ? "Syncing…" : "Run initial sync", () => act(async () => {
          const s = await api.runResync();
          if (s.outcome === "Success" || s.outcome === "SuccessWithConflicts") {
            done = true;
            const r = await api.finishOnboarding();
            guidanceEl = obsidianGuidance(r);
            if (!guidanceEl) await api.hideWindow();
          } else {
            preview = null;
            confirmed = false;
            error = `${outcomeLabel[s.outcome]}: ${s.cause?.cause ?? ""}. The configuration stays uninitialized — check the log and retry.`;
          }
        }), "primary", busy || !confirmed)),
    );
  }

  function render() {
    if (done) {
      clear(root, h("h2", {}, "Setup complete"), banner("ok", "Your vault is synced. The launcher keeps running in the tray."), error ? banner("error", error) : null, guidanceEl);
      return;
    }
    const body = step === "vault" ? vaultStep() : step === "account" ? accountStep() : step === "interval" ? intervalStep() : resyncStep();
    clear(root,
      h("h2", {}, "Set up Obsidian GDrive Launcher"),
      notice && step !== "initial_resync" ? banner("info", notice) : null,
      h("ol", { class: "wizard-steps" }, ORDER.map((s) => h("li", { class: s === step ? "current" : "" }, TITLES[s]))),
      error ? banner("error", error) : null,
      h("h3", {}, TITLES[step]),
      body,
    );
  }

  render();
  return () => disposeAccounts?.();
}
