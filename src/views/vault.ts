// Vault settings and per-vault recovery (approved mockup "5 · Vault settings & recovery";
// tray-ui spec: settings window, recovery). Only that vault is paused or resynced.
import { api, errText } from "../api";
import { banner, button, clear, h } from "../dom";
import { allChangedRecovery, canRetrySync, isAllFilesChanged, localDateTime, needsRecovery, outcomeLabel, parseExcludes, parseInterval, progressFraction, progressText, providerLine, runLabel } from "../format";
import type { View } from "../main";
import { accountById, ctx, go, vaultById } from "../state";
import { S } from "../strings";
import type { PreviewDto, Vault } from "../types";
import { deleteVaultDialog } from "./deletedialog";
import type { Dialog } from "./opendialog";

export function vaultView(root: HTMLElement, params: URLSearchParams): View {
  const id = params.get("vault") ?? "";
  let preview: PreviewDto | null = null;
  let busy = false;
  let error: string | null = null;
  let note: string | null = null;
  let formError: string | null = null;
  // Form state survives re-renders from status events.
  let form: { interval: string; closed: string; excludes: string; local: string } | null = null;
  let dialog: Dialog | null = null;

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
      ctx.config = await api.getConfig();
      ctx.status = await api.getStatus();
      render();
    }
  }

  function resyncFlow(v: Vault, label: string, kind: "primary" | "" = "primary"): (Node | null)[] {
    const p = preview?.summary.outcome === "Success" ? preview.preview : null;
    if (!preview) return [button(label, () => act(async () => { preview = await api.previewResync(v.id); }), kind, busy)];
    if (!p) return [banner("error", runLabel(preview.summary), preview.summary.cause ? ` — ${preview.summary.cause.cause}` : "")];
    return [
      h("div", { class: "stats" },
        stat(p.downloads.copies, "to download"), stat(p.uploads.copies, "to upload"), stat(p.unchanged, "already in sync")),
      p.both_sides_non_empty ? h("p", { class: "small" }, "Files that differ keep the newer copy. Nothing is deleted.") : null,
      h("div", { class: "row" },
        button("Run resync", () => act(async () => {
          const s = await api.runResync(v.id);
          note = s.outcome === "Success" ? "Resync completed. Automatic sync resumed." : `${runLabel(s)}${s.cause ? ` — ${s.cause.cause}` : ""}`;
          preview = null;
        }), "primary", busy),
        button("Cancel", () => { preview = null; render(); }, "", busy)),
    ];
  }

  function stat(n: number, label: string): HTMLElement {
    return h("div", { class: "stat" }, h("span", { class: "num" }, String(n)), h("span", { class: "muted small" }, label));
  }

  function option(title: string, text: string, action: Node | (Node | null)[]): HTMLElement {
    return h("div", { class: "option" },
      h("div", { class: "grow" }, h("p", { class: "strong" }, title), h("p", { class: "muted small" }, text)),
      ...(Array.isArray(action) ? action : [action]));
  }

  function recovery(v: Vault): HTMLElement | null {
    const vs = ctx.status.coord?.vaults.find((x) => x.id === v.id);
    if (!vs) return null;
    const last = vs.last;
    const paused = vs.paused;
    const provider = S.provider[accountById(v.account_id)?.kind ?? "dropbox_oauth"];
    const viewLog = last ? h("a", { href: `#/logs?file=${encodeURIComponent(last.log_file)}` }, "View the log") : null;
    if (!vs.initialized && !paused) {
      return h("section", { class: "recovery" },
        h("h2", {}, "First sync not completed"),
        h("p", {}, "This vault has not been synced yet. Preview the first sync, then run it."),
        ...resyncFlow(v, "Preview first sync"), viewLog);
    }
    if ((!last || !needsRecovery(last.outcome)) && !paused) return null;
    const head = (title: string, text: string | Node) => [h("h2", {}, title), h("p", {}, text, " ", h("strong", {}, "Your other vaults keep syncing."))];
    if (isAllFilesChanged(last)) {
      const m = allChangedRecovery(provider);
      return h("section", { class: "recovery" },
        ...head(m.title, m.text),
        option(m.restore.title, m.restore.text, resyncFlow(v, "Preview restore")),
        option(m.force.title, m.force.text,
          button(m.force.button, () => {
            if (confirm(m.force.confirm)) {
              void act(async () => {
                const s = await api.confirmDeletions(v.id);
                note = outcomeLabel[s.outcome];
              });
            }
          }, "danger", busy)),
        viewLog);
    }
    if (last?.outcome === "SafetyStop" || paused === "safety_stop") {
      const b = last?.blocked;
      return h("section", { class: "recovery" },
        ...head("Sync paused: safety stop", b
          ? b.side === "local"
            ? `${b.count} of ${b.total} files are missing on this computer, so the sync stopped before deleting them on ${provider}. Nothing was deleted.`
            : `${b.count} of ${b.total} files are missing on ${provider}, so the sync stopped before deleting them on this computer. Nothing was deleted.`
          : "Too many files would have been deleted, so the sync stopped. Nothing was deleted."),
        option(b?.side === "remote" ? "Restore from this computer" : `Restore from ${provider}`,
          b?.side === "remote" ? `Upload the missing files to ${provider} again.` : "Download the missing files again. Recommended if you didn’t mean to delete them.",
          resyncFlow(v, "Preview restore")),
        option("I deleted them on purpose", `Delete the same ${b ? `${b.count} ` : ""}files ${b?.side === "remote" ? "on this computer" : `on ${provider}`} too. You will be asked to confirm.`,
          button("Confirm deletions…", () => {
            if (confirm(`Really delete ${b ? b.count : "these"} files on the other side? Obsidian Manager cannot undo this.`)) {
              void act(async () => {
                const s = await api.confirmDeletions(v.id);
                note = outcomeLabel[s.outcome];
              });
            }
          }, "danger", busy)),
        viewLog);
    }
    if (last?.outcome === "AuthError" || paused === "auth_error") {
      const acc = accountById(v.account_id);
      return h("section", { class: "recovery" },
        ...head("Sync paused: login required", last?.cause?.cause ?? "The account is no longer authorized."),
        last?.cause?.fixes.length ? h("ul", {}, last.cause.fixes.map((f) => h("li", {}, f))) : null,
        h("div", { class: "row" },
          button("Log in again", () => go(`#/accounts?account=${acc?.id ?? ""}&relogin=1`), "primary"), viewLog));
    }
    const why = last?.outcome === "NeedsResync" && paused !== "baseline_changed" ? last.cause : null;
    const details = [
      why?.excerpt ? h("pre", { class: "excerpt" }, why.excerpt) : null,
      why?.fixes.length ? h("ul", {}, why.fixes.map((f) => h("li", {}, f))) : null,
    ];
    if (canRetrySync(vs)) {
      return h("section", { class: "recovery" },
        ...head("Sync paused: the last sync did not finish", `${last?.cause?.cause ?? S.pause.needs_resync}.`),
        ...details,
        option("Try again", "Run a normal sync now. If a note changed on both sides, both versions are kept. The app also tries by itself every hour and when it starts.",
          button("Try again", () => act(async () => {
            const s = await api.retrySync(v.id);
            preview = null;
            note = s.outcome.startsWith("Success") ? "Sync completed. Automatic sync resumed." : `${runLabel(s)}${s.cause ? ` — ${s.cause.cause}` : ""}`;
          }), "primary", busy)),
        option("Resync", `Compare this computer and ${provider} from scratch. Files that differ keep only the newer copy.`,
          resyncFlow(v, "Preview resync", "")),
        viewLog);
    }
    if (paused === "baseline_changed" || paused === "needs_resync" || last?.outcome === "NeedsResync") {
      return h("section", { class: "recovery" },
        ...head(paused === "baseline_changed" ? "Settings changed: quick resync needed" : "Resync required",
          paused === "baseline_changed" ? "The local folder or the excluded files changed. Preview a resync to continue syncing this vault." : `${last?.cause?.cause ?? S.pause.needs_resync}.`),
        ...details, ...resyncFlow(v, "Preview resync"), viewLog);
    }
    if (paused === "deletion_incomplete" || paused === "deleting" || paused === "unknown") {
      return h("section", { class: "recovery" },
        ...head(paused === "unknown" ? "Sync paused" : "Deletion not finished",
          paused === "unknown"
            ? "A newer version of Obsidian Manager paused this vault."
            : "Deleting this vault stopped half way, so its syncing is paused. Retry the deletion, or resume syncing to keep the vault."),
        h("div", { class: "row" },
          button("Retry deletion…", () => openDelete(v), "danger-solid", busy),
          button("Resume syncing", () => act(async () => { await api.resumeVault(v.id); }), "", busy)));
    }
    return h("section", { class: "recovery" },
      ...head(outcomeLabel[last?.outcome ?? "ConfigError"], last?.cause?.cause ?? (paused ? S.pause[paused] : "")),
      last?.cause?.fixes.length ? h("ul", {}, last.cause.fixes.map((f) => h("li", {}, f))) : null,
      h("div", { class: "row" }, ...resyncFlow(v, "Preview resync"), viewLog));
  }

  function settings(v: Vault): HTMLElement {
    form ??= { interval: String(v.interval_min), closed: String(v.closed_interval_min), excludes: v.extra_excludes.join("\n"), local: v.local_path };
    const f = form;
    const interval = h("input", { type: "number", id: "vs-interval", min: "1", max: "120", value: f.interval, oninput: (e: Event) => { f.interval = (e.target as HTMLInputElement).value; } });
    const closed = h("input", { type: "number", id: "vs-closed", min: "1", max: "120", value: f.closed, oninput: (e: Event) => { f.closed = (e.target as HTMLInputElement).value; } });
    const ex = h("textarea", { id: "vs-ex", rows: "3", oninput: (e: Event) => { f.excludes = (e.target as HTMLTextAreaElement).value; } }, f.excludes);
    const provider = S.provider[accountById(v.account_id)?.kind ?? "dropbox_oauth"];
    return h("section", { class: "settings card" },
      h("h2", {}, "Settings"),
      h("label", { for: "vs-interval", class: "field-label" }, "Sync every"),
      h("div", { class: "row nowrap" }, interval, h("span", { class: "small" }, "minutes while Obsidian is open")),
      h("label", { for: "vs-closed", class: "field-label" }, "Sync every"),
      h("div", { class: "row nowrap" }, closed, h("span", { class: "small" }, "minutes while Obsidian is closed")),
      h("label", { for: "vs-ex", class: "field-label" }, "Don’t sync these files"),
      ex,
      h("p", { class: "muted small" }, "Always skipped: workspace files, .trash, .DS_Store, Thumbs.db, Office’s temporary ~$ files. Changing this list asks for a quick resync of this vault."),
      h("span", { class: "field-label" }, "On this computer"),
      h("div", { class: "row nowrap" }, h("code", { class: "grow path" }, f.local),
        button("Move…", async () => {
          const p = await api.pickFolder();
          if (p) {
            f.local = p;
            render();
          }
        })),
      formError ? h("p", { class: "field-error small" }, formError) : null,
      h("div", { class: "row between divider" },
        button("Delete vault…", () => openDelete(v), "danger-link", busy),
        button("Save", () => {
          const iv = parseInterval(f.interval);
          const cv = parseInterval(f.closed);
          if (!iv.ok || !cv.ok) {
            formError = !iv.ok ? iv.error : !cv.ok ? cv.error : null;
            render();
            return;
          }
          formError = null;
          void act(async () => {
            const r = await api.saveVaultSettings(v.id, {
              interval_min: iv.value,
              closed_interval_min: cv.value,
              extra_excludes: parseExcludes(f.excludes),
              local_path: f.local !== v.local_path ? f.local : undefined,
            });
            form = null;
            note = r.resync_required ? "Saved. Automatic sync of this vault is paused until the quick resync below." : "Saved.";
          });
        }, "primary", busy)),
      h("p", { class: "muted small" }, `Delete vault… lets you choose: only stop syncing, or also move the files to the trash on this computer and on ${provider}.`));
  }

  /** Conflicts whose copies are still in the vault, whatever run created them. */
  function conflicts(v: Vault): HTMLElement | null {
    const list = ctx.status.coord?.vaults.find((x) => x.id === v.id)?.unresolved_conflicts ?? [];
    if (!list.length) return null;
    return h("section", { class: "card" },
      h("h2", {}, `Conflicts (${list.length})`),
      h("p", { class: "small" }, "The same note changed on both sides, so both versions were kept. Merge them into the original note, then delete the conflict copies."),
      h("ul", { class: "small" }, list.map((c) => h("li", {}, h("code", {}, c.path), ` → ${c.copies.join(", ")}`))));
  }

  /** Last run: time, transfers and file warnings (oversized files included). */
  function lastRun(v: Vault): HTMLElement | null {
    const last = ctx.status.coord?.vaults.find((x) => x.id === v.id)?.last;
    if (!last) return null;
    return h("section", { class: "card" },
      h("h2", {}, "Last sync"),
      h("p", { class: "small" }, `${localDateTime(last.started_at)} · ${runLabel(last)} · ↑ ${last.uploads} · ↓ ${last.downloads}`, " · ",
        h("a", { href: `#/logs?file=${encodeURIComponent(last.log_file)}` }, "View the log")),
      last.hazards.length ? h("details", { open: last.hazards.some((x) => x.kind === "too_large" || x.kind === "not_synced") },
        h("summary", {}, `File warnings (${last.hazards.length})`),
        h("ul", { class: "small" }, last.hazards.map((x) => h("li", {}, h("code", {}, x.original ?? x.path), ` — ${x.hint}`)))) : null,
      last.warnings.map((w) => banner("warn", `${w.cause}. ${w.fixes.join(" ")}`)));
  }

  function render() {
    const v = vaultById(id);
    if (!v) {
      clear(root, h("a", { href: "#/library", class: "back" }, "← Vaults"), h("p", {}, "This vault is no longer in the library."));
      return;
    }
    const acc = accountById(v.account_id);
    const running = ctx.status.coord?.running_vault === v.id;
    const pr = ctx.progress.get(v.id);
    clear(root,
      h("a", { href: "#/library", class: "back" }, "← Vaults"),
      h("div", { class: "page-head" },
        h("div", { class: "grow" },
          h("h1", {}, v.name),
          h("p", { class: "muted" }, `${providerLine(acc)} · /${v.remote_path} ⇄ ${v.local_path}`)),
        button("Open in Obsidian", () => act(async () => { await api.openVault(v.id); }), "primary", busy)),
      running ? h("div", { class: "card-progress" },
        h("div", { class: "bar" }, h("div", { style: `width:${Math.round(((pr && progressFraction(pr)) ?? 0.05) * 100)}%` })),
        h("p", { class: "muted small" }, pr ? progressText(pr) : "Syncing…")) : null,
      note ? banner("info", note) : null,
      error ? banner("error", error) : null,
      h("div", { class: "two-col" }, recovery(v), conflicts(v), lastRun(v), settings(v)));
  }

  function openDelete(v: Vault) {
    dialog = deleteVaultDialog(v, (deleted) => {
      dialog = null;
      if (deleted) go("#/library");
      else render();
    });
  }

  render();
  // Copies deleted since the last run drop out of the list (conflict-tracking spec); the
  // coordinator publishes the new status, which re-renders this view.
  if (id) void api.refreshConflicts(id).catch(() => undefined);
  // Status events must not steal focus from a field being edited.
  return {
    update: () => {
      dialog?.update();
      const a = document.activeElement;
      if (a && root.contains(a) && (a.tagName === "INPUT" || a.tagName === "TEXTAREA")) return;
      render();
    },
    dispose: () => dialog?.close(),
  };
}
