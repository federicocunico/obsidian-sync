// Accounts (tray-ui spec: settings window — connect, re-login, change the vault folder,
// disconnect). Disconnecting is refused while vaults use the account.
import { api, errText } from "../api";
import { banner, button, clear, h } from "../dom";
import { localDateTime } from "../format";
import type { View } from "../main";
import { ctx, go } from "../state";
import { S } from "../strings";
import type { Account, ProviderDto } from "../types";
import { Checker, Login, megaForm, type Form } from "./connect";

export function accountsView(root: HTMLElement, params: URLSearchParams): View {
  let selected = params.get("account");
  let error: string | null = null;
  let note: string | null = null;
  let renaming: string | null = null;
  let megaRelogin: Form | null = null;
  let providers: ProviderDto[] = [];
  const login = new Login(() => render());
  const checker = new Checker(() => render());

  async function reload() {
    ctx.accounts = await api.listProfiles();
    render();
  }

  async function act(f: () => Promise<void>) {
    error = null;
    note = null;
    try {
      await f();
    } catch (e) {
      error = errText(e);
    }
    await reload();
  }

  async function relogin(a: Account) {
    selected = a.id;
    if (a.kind === "mega") {
      const w = providers.find((p) => p.kind === "mega")?.warning ?? "";
      megaRelogin = megaForm(login, w, () => { megaRelogin = null; note = "Saved."; void reload(); }, () => { megaRelogin = null; render(); }, a);
      render();
      return;
    }
    if (a.kind === "drive_service_account") {
      error = "Add the account again with a fresh JSON key to replace the Service Account key.";
      render();
      return;
    }
    const p = await login.run(() => api.startOauth({ kind: a.kind, label: a.label, profile_id: a.id }));
    if (p) {
      note = "Logged in again. Paused vaults of this account resume.";
      await checker.run(a.id).catch(() => null);
      await reload();
    }
  }

  function detail(a: Account): HTMLElement {
    const nameInput = h("input", { type: "text", value: a.label, "aria-label": "Account label" });
    return h("section", { class: "card account-detail" },
      renaming === a.id
        ? h("div", { class: "row nowrap" }, nameInput,
          button("Save", () => act(async () => { await api.renameProfile(a.id, nameInput.value); renaming = null; }), "primary"),
          button("Cancel", () => { renaming = null; render(); }, "link"))
        : h("h2", {}, a.label),
      h("p", { class: "muted" }, `${S.kinds[a.kind]}${a.identity ? ` · ${a.identity}` : ""}`),
      a.client_email ? h("p", { class: "small" }, "Service Account: ", h("code", {}, a.client_email)) : null,
      h("p", { class: "small" }, "Vault folder: ", h("code", {}, a.root.folder_id ? `${a.root.folder_id}/${a.root.path}` : `/${a.root.path}`)),
      h("p", { class: "small" }, a.validated_at ? `Connection checked ${localDateTime(a.validated_at)}` : "Connection not checked yet"),
      h("p", { class: "small" }, a.vaults.length ? `Used by: ${a.vaults.join(", ")}` : "No vault uses this account yet."),
      h("div", { class: "row" },
        button("Browse vaults", () => go(`#/browser?account=${a.id}`), "primary"),
        button("Check connection", () => void checker.run(a.id).then(reload).catch((e) => { error = errText(e); render(); }), "", checker.running),
        a.kind !== "drive_service_account" ? button("Log in again", () => void relogin(a), "", login.busy) : null,
        button("Rename", () => { renaming = a.id; render(); }, "link"),
        button("Disconnect", () => {
          if (a.vaults.length) {
            error = `“${a.label}” is used by ${a.vaults.join(", ")}. Remove ${a.vaults.length === 1 ? "that vault" : "those vaults"} from the library first.`;
            render();
            return;
          }
          if (confirm(`Disconnect “${a.label}”? Its stored login is deleted from this computer. No file is deleted.`)) {
            void act(async () => {
              await api.deleteProfile(a.id);
              selected = null;
            });
          }
        }, "danger-link")),
      megaRelogin && selected === a.id ? megaRelogin.el : login.status(),
      checker.view());
  }

  function render() {
    const accounts = ctx.accounts;
    if (selected && !accounts.some((a) => a.id === selected)) selected = null;
    selected ??= accounts[0]?.id ?? null;
    const sel = accounts.find((a) => a.id === selected);
    megaRelogin?.refresh();
    clear(root,
      h("div", { class: "page-head" },
        h("div", { class: "grow" }, h("h1", {}, "Accounts"),
          h("p", { class: "muted" }, "Each account has a vault folder (default /Obsidian). Obsidian Manager never touches anything outside it.")),
        button("+ Connect an account", () => go("#/connect"), "primary")),
      note ? banner("ok", note) : null,
      error ? banner("error", error) : null,
      accounts.length
        ? h("div", { class: "split" },
          h("ul", { class: "account-list" }, accounts.map((a) => h("li", {},
            h("button", { type: "button", class: a.id === selected ? "selected" : "", onclick: () => { selected = a.id; megaRelogin = null; render(); } },
              h("strong", {}, a.label), h("span", { class: "muted small ellipsis" }, [a.label === S.provider[a.kind] ? a.identity : S.provider[a.kind], a.validated_at ? null : "not checked"].filter(Boolean).join(" · ")))))),
          sel ? detail(sel) : null)
        : h("p", { class: "muted" }, "No account connected yet."));
  }

  void api.listProviders().then((p) => { providers = p; });
  if (params.get("relogin") && selected) {
    const a = ctx.accounts.find((x) => x.id === selected);
    if (a) void relogin(a);
  }
  render();
  return {
    update: () => {
      const a = document.activeElement;
      if (a && root.contains(a) && a.tagName === "INPUT") return;
      render();
    },
    dispose: () => {
      login.dispose();
      checker.dispose();
    },
  };
}
