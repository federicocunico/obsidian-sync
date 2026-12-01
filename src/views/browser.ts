// Vault browser (approved mockup "3 · Vault browser"; vault-browser spec): the account's vault
// folder and below only, vault badges, Open / New vault / Create vault here, root change, and
// opened vaults as drop targets.
import { api, errText } from "../api";
import { banner, button, clear, h, icon } from "../dom";
import { bytes, crumbs, openedVault, shortDate } from "../format";
import type { View } from "../main";
import { accountById, ctx, go } from "../state";
import { S } from "../strings";
import type { RemoteEntry } from "../types";
import { openVaultDialog, type Dialog } from "./opendialog";

export function browserView(root: HTMLElement, params: URLSearchParams): View {
  let accountId = params.get("account") ?? ctx.accounts.find((a) => a.validated_at)?.id ?? ctx.accounts[0]?.id ?? null;
  let path: string | null = params.get("path");
  let entries: RemoteEntry[] | null = null;
  let error: string | null = null;
  let loading = false;
  let editingRoot = false;
  let rootError: string | null = null;
  let dialog: Dialog | null = null;

  const account = () => accountById(accountId);
  const rootPath = () => (account()?.root.path ?? "").replace(/^\/+|\/+$/g, "");

  async function load() {
    if (!accountId) return;
    if (path == null || path === "") path = rootPath();
    loading = true;
    error = null;
    render();
    try {
      entries = await api.listRemote(accountId, path);
    } catch (e) {
      entries = null;
      error = errText(e);
    } finally {
      loading = false;
      render();
    }
  }

  function navigate(p: string) {
    path = p;
    void load();
  }

  function openDialog(mode: "open" | "new" | "here", e?: RemoteEntry) {
    if (!accountId) return;
    dialog = openVaultDialog(
      { accountId, mode, remotePath: e ? e.path : path ?? rootPath(), name: e ? e.name : "" },
      (v) => {
        dialog = null;
        if (v) go("#/library");
        else void load();
      },
    );
  }

  function row(e: RemoteEntry): HTMLElement {
    const opened = accountId ? openedVault(ctx.config.vaults, accountId, e) : undefined;
    const nameCell = h("span", { class: "cell name" },
      icon(e.is_vault ? "vault" : e.is_dir ? "folder" : "file", 20, e.is_vault ? "accent" : "dim"),
      e.is_dir && !e.is_vault
        ? h("a", { href: "#", onclick: (ev: Event) => { ev.preventDefault(); navigate(e.path); } }, e.name)
        : h("span", { class: e.is_vault ? "strong" : "" }, e.name),
      e.is_vault ? h("span", { class: `tag ${opened ? "ok" : ""}` }, opened ? "Vault · opened" : "Vault") : e.is_dir ? h("span", { class: "muted small" }, "Folder") : null);
    const action = opened
      ? button("Open in Obsidian", () => void api.openVault(opened.id).catch((err) => { error = errText(err); render(); }), "soft")
      : e.is_vault
        ? button("Open", () => openDialog("open", e), "primary")
        : e.is_dir
          ? button("Create vault here", () => openDialog("here", e))
          : h("span", { class: "muted small" }, "—");
    return h("div", { class: "trow", role: "row", "data-drop-vault": opened?.id },
      nameCell,
      h("span", { class: "cell", role: "cell" }, e.is_dir ? "" : bytes(e.size)),
      h("span", { class: "cell", role: "cell" }, shortDate(e.modified)),
      h("span", { class: "cell", role: "cell" }, action));
  }

  function rootEditor(): HTMLElement {
    const acc = account()!;
    const sa = acc.kind === "drive_service_account";
    const input = h("input", { type: "text", value: `/${rootPath()}`, "aria-label": "Vault folder" });
    return h("div", { class: "card" },
      h("p", { class: "small" }, "Obsidian Manager only lists and changes this folder and what is inside it. Existing vaults must stay inside the new folder."),
      h("div", { class: "row nowrap" }, input,
        button("Save", async () => {
          try {
            await api.setAccountRoot(acc.id, input.value, sa);
            editingRoot = false;
            rootError = null;
            await refreshAccounts();
            path = null;
            void load();
          } catch (e) {
            rootError = errText(e);
            render();
          }
        }, "primary"),
        button("Cancel", () => { editingRoot = false; render(); })),
      rootError ? h("p", { class: "field-error small" }, rootError) : null);
  }

  async function refreshAccounts() {
    ctx.accounts = await api.listProfiles();
  }

  function render() {
    const acc = account();
    if (!acc) {
      clear(root, h("a", { href: "#/library", class: "back" }, "← Vaults"),
        h("h1", {}, "No account yet"), button("Connect an account", () => go("#/connect"), "primary"));
      return;
    }
    const segs = crumbs(rootPath(), path ?? rootPath());
    const atRoot = segs.length === 1;
    const hasVault = entries?.some((e) => e.is_vault) ?? false;
    const select = h("select", {
      "aria-label": "Account",
      onchange: (e: Event) => { accountId = (e.target as HTMLSelectElement).value; path = null; entries = null; void load(); },
    }, ctx.accounts.map((a) => h("option", { value: a.id, selected: a.id === accountId }, `${S.provider[a.kind]} · ${a.identity ?? a.label}`)));
    clear(root,
      h("div", { class: "topbar" },
        h("a", { href: "#/library", class: "back" }, "← Vaults"),
        h("span", { class: "grow" }),
        h("label", { class: "inline small" }, "Account ", select),
        button("+ Connect", () => go("#/connect"), "small")),
      h("div", { class: "page-head" },
        h("div", { class: "grow" },
          h("nav", { class: "crumbs small", "aria-label": "Folder path" },
            h("span", {}, S.provider[acc.kind]),
            segs.flatMap((s, i) => [
              h("span", { "aria-hidden": "true" }, "/"),
              i === segs.length - 1 ? h("strong", {}, s.name) : h("a", { href: "#", onclick: (ev: Event) => { ev.preventDefault(); navigate(s.path); } }, s.name),
            ]),
            atRoot ? h("span", { class: "tag ok" }, "Vault folder") : null),
          h("h1", {}, segs[segs.length - 1].name)),
        atRoot ? button("Change vault folder…", () => { editingRoot = true; render(); }) : null,
        button("+ New vault", () => openDialog("new"), entries && !hasVault ? "primary pulse" : "primary")),
      editingRoot ? rootEditor() : null,
      acc.validated_at ? null : banner("warn", "This account has not passed the connection check yet. ", button("Check now", () => go(`#/accounts?account=${acc.id}`), "small")),
      error ? banner("error", error, " ", button("Retry", () => void load(), "small")) : null,
      loading && !entries ? h("p", { class: "muted" }, ctx.status.coord?.running ? "Waiting for the current sync…" : "Loading…") : null,
      entries
        ? h("div", { class: "table", role: "table", "aria-label": `Contents of /${path}` },
          h("div", { class: "thead", role: "row" }, ["Name", "Size", "Modified", "Action"].map((t) => h("span", { role: "columnheader" }, t))),
          entries.length ? entries.map(row) : h("div", { class: "empty" },
            h("p", {}, atRoot ? "No vaults here yet." : "This folder is empty."),
            button("+ New vault", () => openDialog("new"), "primary")))
        : null,
      h("p", { class: "muted small" }, "Only the vault folder is shown and used. Drag files onto an opened vault to add them; large files upload in the background."));
  }

  if (accountId) void load();
  else render();
  return { update: () => dialog?.update(), dispose: () => dialog?.close() };
}
