// "Open a vault" dialog (approved mockup "4 · Open a vault"; design D5): local folder choice
// and checks, preview of the initial sync, resync with progress, then Obsidian opens on it.
// Used for "Open" (existing remote vault), "New vault" and "Create vault here".
import { api, errText } from "../api";
import { banner, button, clear, h } from "../dom";
import { bytes, outcomeLabel, progressFraction, progressText } from "../format";
import { accountById, ctx } from "../state";
import { S } from "../strings";
import type { LocalCheck, PreviewDto, Vault } from "../types";
import { obsidianGuidance } from "./status";

export interface OpenRequest {
  accountId: string;
  /** Parent folder for "new", the vault folder otherwise. */
  remotePath: string;
  /** Suggested name (the folder name), or empty for "new". */
  name: string;
  mode: "open" | "new" | "here";
}

export interface Dialog {
  update: () => void;
  close: () => void;
}

export function openVaultDialog(req: OpenRequest, onDone: (v: Vault | null) => void): Dialog {
  const overlay = h("div", { class: "overlay" });
  const box = h("section", { class: "dialog", role: "dialog", "aria-modal": "true", "aria-labelledby": "ov-title" });
  overlay.append(box);
  document.body.append(overlay);

  const acc = accountById(req.accountId);
  const provider = acc ? S.provider[acc.kind] : "";
  let step: "name" | "folder" | "preview" | "running" | "done" = req.mode === "new" ? "name" : "folder";
  let name = req.name;
  let local = "";
  let check: LocalCheck | null = null;
  let checkError: string | null = null;
  let confirmedWarning = false;
  let vault: Vault | null = null;
  let preview: PreviewDto | null = null;
  let busy = false;
  let error: string | null = null;
  let result: HTMLElement | null = null;

  const remoteFolder = () => (req.mode === "new" ? `${req.remotePath.replace(/\/+$/, "")}/${name}` : req.remotePath).replace(/^\/+/, "");

  async function proposeFolder() {
    try {
      local = await api.proposeLocalFolder(name);
      await runCheck();
    } catch (e) {
      checkError = errText(e);
    }
  }

  async function runCheck() {
    check = null;
    checkError = null;
    confirmedWarning = false;
    try {
      check = await api.checkLocalFolder(local, null);
    } catch (e) {
      checkError = errText(e);
    }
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

  async function cancel() {
    // A vault entry added for the preview is forgotten again (no file is touched).
    if (vault && step !== "done") await api.removeVault(vault.id).catch(() => undefined);
    close();
    onDone(null);
  }

  function close() {
    overlay.remove();
  }

  function nameStep(): (Node | null)[] {
    const input = h("input", { type: "text", id: "ov-name", value: name, placeholder: "e.g. Diario", autocomplete: "off" });
    setTimeout(() => input.focus(), 0);
    return [
      h("label", { for: "ov-name", class: "field-label" }, "Name of the new vault"),
      input,
      h("p", { class: "muted small" }, `It is created in ${provider} under /${req.remotePath.replace(/^\/+/, "")}.`),
      h("div", { class: "row end" },
        button("Cancel", () => void cancel()),
        button("Next", () => {
          name = input.value.trim();
          if (!name) return;
          step = "folder";
          void proposeFolder();
        }, "primary")),
    ];
  }

  function folderStep(): (Node | null)[] {
    const input = h("input", { type: "text", id: "ov-folder", value: local, onchange: () => { local = input.value; void runCheck(); } });
    const ok = check && (!check.warning || confirmedWarning);
    return [
      h("label", { for: "ov-folder", class: "field-label" }, "Keep it on this computer in"),
      h("div", { class: "row nowrap" }, input,
        button("Choose…", async () => {
          const p = await api.pickFolder();
          if (p) {
            local = p;
            void runCheck();
          }
        })),
      checkError ? h("p", { class: "field-error small" }, checkError) : null,
      check && !check.warning ? h("p", { class: "field-ok small" }, check.will_create ? "✓ The folder will be created" : "✓ Folder ready") : null,
      check?.warning ? h("label", { class: "check warn small" },
        h("input", { type: "checkbox", checked: confirmedWarning, onchange: (e: Event) => { confirmedWarning = (e.target as HTMLInputElement).checked; render(); } }),
        ` ${check.warning}`) : null,
      h("div", { class: "row end" },
        button("Cancel", () => void cancel()),
        button("Next", () => act(async () => {
          vault = await api.addVault({ account_id: req.accountId, remote_path: remoteFolder(), name, local_path: check!.path, create: req.mode !== "open" });
          step = "preview";
          render();
          preview = await api.previewResync(vault.id);
        }), "primary", busy || !ok)),
    ];
  }

  function stat(n: number | string, label: string): HTMLElement {
    return h("div", { class: "stat" }, h("span", { class: "num" }, String(n)), h("span", { class: "muted small" }, label));
  }

  function previewStep(): (Node | null)[] {
    const p = preview?.summary.outcome === "Success" ? preview.preview : null;
    const failed = preview && !p;
    return [
      h("div", { class: "what" },
        h("h2", {}, "What will happen"),
        !preview ? h("p", { class: "muted" }, "Checking both sides…") : null,
        p ? h("div", { class: "stats" },
          stat(p.downloads.copies, "files to download"),
          stat(p.uploads.copies, "files to upload"),
          stat(p.unchanged, "already in sync")) : null,
        p ? h("p", { class: "muted small" }, p.both_sides_non_empty
          ? "Files that exist on both sides keep the newer copy. Nothing is deleted."
          : `Nothing on ${provider} will be deleted.`) : null,
        failed ? banner("error", outcomeLabel[preview!.summary.outcome], preview!.summary.cause ? ` — ${preview!.summary.cause.cause}` : "") : null),
      h("div", { class: "row end" },
        button("Cancel", () => void cancel(), "", busy),
        button(req.mode === "open" ? "Download and open in Obsidian" : "Create and open in Obsidian", () => act(async () => {
          step = "running";
          render();
          const s = await api.runResync(vault!.id);
          if (s.outcome !== "Success") {
            step = "preview";
            preview = null;
            throw new Error(`${outcomeLabel[s.outcome]}${s.cause ? ` — ${s.cause.cause}` : ""}`);
          }
          step = "done";
          const r = await api.finishOnboarding(vault!.id);
          result = obsidianGuidance(r);
          if (!result) {
            close();
            onDone(vault);
          }
        }), "primary", busy || !p)),
    ];
  }

  function runningStep(): (Node | null)[] {
    const pr = vault ? ctx.progress.get(vault.id) : undefined;
    const f = pr ? progressFraction(pr) : null;
    return [
      h("div", { class: "progress-block" },
        h("div", { class: "row between small" },
          h("span", {}, pr ? progressText(pr) : "Starting…"),
          pr?.total_bytes ? h("span", {}, `${bytes(pr.bytes)} of ${bytes(pr.total_bytes)}`) : null),
        h("div", { class: "bar big" }, h("div", { style: `width:${Math.round((f ?? 0.03) * 100)}%` }))),
    ];
  }

  function render() {
    const title = req.mode === "new" ? `New vault${name && step !== "name" ? ` “${name}”` : ""}`
      : req.mode === "here" ? `Create vault “${name}”` : `Open “${name}”`;
    const body: (Node | null)[] =
      step === "name" ? nameStep()
        : step === "folder" ? folderStep()
          : step === "preview" ? previewStep()
            : step === "running" ? runningStep()
              : [result ?? h("p", {}, "Opening Obsidian…"), h("div", { class: "row end" }, button("Close", () => { close(); onDone(vault); }, "primary"))];
    clear(box,
      h("div", {},
        h("p", { class: "muted small" }, `${provider} · /${remoteFolder()}`),
        h("h1", { id: "ov-title" }, title)),
      ...body,
      error ? banner("error", error) : null);
  }

  if (step === "folder") void proposeFolder();
  render();
  return { update: () => { if (step === "running") render(); }, close };
}
