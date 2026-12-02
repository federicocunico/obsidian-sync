// "Delete vault" dialog (approved mockups "3 · Delete vault dialog" and "4 · Delete: blocked and
// partial failure"; vault-deletion spec): three scopes, typed-name confirmation for the scopes
// that delete files, waiting for a running sync, refusals, and the step report of a partial
// deletion.
import { api, errText } from "../api";
import { banner, button, h } from "../dom";
import { deleteButton } from "../format";
import { accountById, ctx } from "../state";
import { S } from "../strings";
import type { DeleteReport, DeleteScope, DeleteStep, Vault } from "../types";
import type { Dialog } from "./opendialog";

export function deleteVaultDialog(v: Vault, onDone: (deleted: boolean) => void): Dialog {
  const opener = document.activeElement as HTMLElement | null;
  const overlay = h("div", { class: "overlay" });
  const box = h("section", { class: "dialog delete-dialog", role: "dialog", "aria-modal": "true", "aria-labelledby": "dd-title" });
  overlay.append(box);
  document.body.append(overlay);

  const acc = accountById(v.account_id);
  const provider = acc ? S.provider[acc.kind] : "the cloud";
  const remote = `${provider}:/${v.remote_path}`;
  const bin = navigator.userAgent.includes("Windows") ? "Recycle Bin" : "Trash";
  let scope: DeleteScope = "library";
  let typed = "";
  let working = false;
  let refused: string | null = null;
  let report: DeleteReport | null = null;
  let closed = false;

  function close(deleted = false) {
    if (closed) return;
    closed = true;
    overlay.remove();
    document.removeEventListener("keydown", onKey, true);
    opener?.focus?.();
    onDone(deleted);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && !working) {
      e.preventDefault();
      close(false);
    } else if (e.key === "Tab") {
      // Keep focus inside the dialog.
      const f = [...box.querySelectorAll<HTMLElement>("button, input, [href]")].filter((x) => !(x as HTMLButtonElement).disabled);
      if (!f.length) return;
      const first = f[0];
      const last = f[f.length - 1];
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    }
  }
  document.addEventListener("keydown", onKey, true);

  async function run() {
    working = true;
    refused = null;
    report = null;
    render();
    try {
      const r = await api.deleteVault(v.id, scope, typed);
      if (r.library.state === "done") {
        working = false;
        close(true);
        return;
      }
      report = r;
    } catch (e) {
      refused = errText(e);
    }
    working = false;
    render();
  }

  function option(s: DeleteScope, title: string, text: (Node | string)[]): HTMLElement {
    const input = h("input", {
      type: "radio", name: "dd-scope", value: s, checked: scope === s,
      onchange: () => { scope = s; typed = ""; refused = null; render(); },
    });
    return h("label", { class: `scope-option ${scope === s ? "selected" : ""} ${s === "everywhere" ? "danger" : ""}` },
      input,
      h("span", { class: "scope-text" }, h("strong", {}, title), h("span", { class: "small muted" }, ...text)));
  }

  function stepLine(st: DeleteStep, done: string, failed: string, kept: string): HTMLElement | null {
    switch (st.state) {
      case "skipped":
        return null;
      case "done":
        return h("li", {}, h("span", { class: "mark ok", "aria-hidden": "true" }, "✓"), done);
      case "failed":
        return h("li", {}, h("span", { class: "mark err", "aria-hidden": "true" }, "!"), `${failed}: ${st.detail}`);
      case "not_run":
        return h("li", {}, h("span", { class: "mark", "aria-hidden": "true" }, "–"), kept);
    }
  }

  function render() {
    const waitingSync = working && ctx.status.coord?.running_vault === v.id;
    const btn = deleteButton(scope, typed, v.name);
    let body: (Node | null)[];
    if (report) {
      const r = report;
      body = [
        h("h2", { id: "dd-title" }, `“${v.name}” was not fully deleted`),
        h("ol", { class: "delete-steps", "aria-label": "What happened" },
          stepLine(r.remote, `Moved to ${provider}'s deleted files: ${remote}`, `Not deleted: ${remote}`, `Kept: ${remote}`),
          stepLine(r.local, `Moved to the ${bin}: ${v.local_path}`, `Not deleted: ${v.local_path}`, `Kept: ${v.local_path}`),
          stepLine(r.library, "Removed from the library", "Still in the library", "Still in the library, syncing paused")),
        h("p", { class: "small muted" }, `${v.name} stays in your library with syncing paused until you retry, or resume it from its Settings.`),
        h("div", { class: "row end" },
          button("Close", () => close(false)),
          button("Retry deletion", () => void run(), "danger-solid")),
      ];
    } else {
      body = [
        h("div", {},
          h("h2", { id: "dd-title" }, `Delete “${v.name}”`),
          h("p", { class: "muted small" }, `${provider}${acc?.identity ? ` · ${acc.identity}` : ""}`)),
        h("fieldset", { class: "scopes", disabled: working },
          h("legend", { class: "small strong" }, "What do you want to delete?"),
          option("library", "Remove from library only", [`Stops syncing. Every file stays on this computer and on ${provider}.`]),
          option("local", "Also delete it from this computer", ["Moves ", h("code", {}, v.local_path), ` to the ${bin}. The copy on ${provider} stays.`]),
          option("everywhere", "Delete everywhere", ["Also moves ", h("code", {}, remote), ` to ${provider}'s deleted files, where it can be restored for a limited time. Other computers syncing this vault lose it at their next sync.`])),
        scope !== "library"
          ? h("div", { class: "confirm-name" },
            h("label", { for: "dd-name", class: "field-label" }, "Type ", h("code", {}, v.name), " to confirm"),
            h("input", {
              id: "dd-name", type: "text", autocomplete: "off", spellcheck: "false", value: typed, placeholder: v.name, disabled: working,
              oninput: (e: Event) => { typed = (e.target as HTMLInputElement).value; syncButton(); },
            }),
            h("p", { class: "small muted" }, `Deleted folders go to the trash, so they can be restored from there.`))
          : null,
        refused ? banner("warn", h("strong", {}, refused), " Nothing has been deleted.") : null,
        waitingSync
          ? h("div", { class: "waiting", role: "status" }, `Waiting for the current sync of ${v.name} to end… The deletion starts on its own when it does.`)
          : working ? h("p", { class: "muted small", role: "status" }, "Deleting…") : null,
        h("div", { class: "row end" },
          waitingSync
            ? button("Cancel", () => { void api.cancelDelete(v.id); })
            : button("Cancel", () => close(false), "", working),
          refused
            ? button("Try again", () => void run(), "primary", working)
            : h("button", { type: "button", class: "danger-solid", id: "dd-go", disabled: working || !btn.enabled, onclick: () => void run() }, btn.label)),
      ];
    }
    box.replaceChildren(...body.filter((n): n is Node => !!n));
  }

  /** Update only the button while typing, keeping the input's focus and caret. */
  function syncButton() {
    const b = box.querySelector<HTMLButtonElement>("#dd-go");
    if (!b) return;
    const s = deleteButton(scope, typed, v.name);
    b.disabled = working || !s.enabled;
    b.textContent = s.label;
  }

  render();
  setTimeout(() => box.querySelector<HTMLInputElement>("input[type=radio]:checked")?.focus(), 0);
  return { update: () => { if (working) render(); }, close: () => close(false) };
}
