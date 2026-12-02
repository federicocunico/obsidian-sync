// Vault library (approved mockups "2 · Vault library", and "1 · Library: grid, groups, sort" /
// "2 · Library: list layout" of vault-library-improvements; tray-ui spec: vault library view;
// library-organization spec): grid or list, sort order, display-only groups.
import { api, errText } from "../api";
import { banner, button, clear, h } from "../dom";
import {
  attentionText, dropGroupAt, progressFraction, progressText, providerLine, shortDate, summaryLine, vaultBadge,
} from "../format";
import type { View } from "../main";
import { accountById, ctx, go, orderedVaults } from "../state";
import { S } from "../strings";
import type { Group, LibraryView, SortKey, Vault } from "../types";
import { deleteVaultDialog } from "./deletedialog";
import type { Dialog } from "./opendialog";
import { obsidianGuidance } from "./status";

const SORT_LABELS: Record<SortKey, string> = {
  name: "Name", added: "Date added", last_success: "Last successful sync", provider: "Provider",
};

export function libraryView(root: HTMLElement): View {
  let error: string | null = null;
  let guidance: HTMLElement | null = null;
  let dialog: Dialog | null = null;
  /** Inline group name editor: a new group (`id: null`) or a rename. */
  let editing: { id: string | null; name: string; error: string | null; forVault?: string } | null = null;
  let saveTimer: number | undefined;
  let drag: { vault: string; ghost: HTMLElement; over: HTMLElement | null } | null = null;

  const view = (): LibraryView => ctx.config.library;
  const groupOf = (v: Vault) => (v.group_id && view().groups.some((g) => g.id === v.group_id) ? v.group_id : null);

  const act = (f: () => Promise<unknown>) => {
    error = null;
    f().catch((e) => {
      error = errText(e);
      render();
    });
  };

  /** Apply a view change at once, and save it shortly after (collapses and toggles batch up). */
  function changeView(next: LibraryView, immediate = false) {
    ctx.config = { ...ctx.config, library: next };
    render();
    window.clearTimeout(saveTimer);
    const save = () => act(async () => {
      ctx.config = await api.setLibraryView(view());
      render();
    });
    if (immediate) save();
    else saveTimer = window.setTimeout(save, 300);
  }

  function moveTo(vaultId: string, groupId: string | null) {
    act(async () => {
      ctx.config = await api.setVaultGroup(vaultId, groupId);
      render();
    });
  }

  function newId(): string {
    return crypto.randomUUID();
  }

  async function saveGroupName() {
    if (!editing) return;
    const name = editing.name.trim();
    const groups = view().groups;
    if (!name) {
      editing.error = "Enter a group name";
      return render();
    }
    if (groups.some((g) => g.id !== editing!.id && g.name.toLowerCase() === name.toLowerCase())) {
      editing.error = "A group with this name already exists";
      return render();
    }
    const id = editing.id ?? newId();
    const next: Group[] = editing.id
      ? groups.map((g) => (g.id === id ? { ...g, name } : g))
      : [...groups, { id, name, collapsed: false }];
    const forVault = editing.forVault;
    try {
      ctx.config = await api.setLibraryView({ ...view(), groups: next });
      editing = null;
      if (forVault) ctx.config = await api.setVaultGroup(forVault, id);
    } catch (e) {
      if (editing) editing.error = errText(e);
    }
    render();
  }

  function deleteGroup(g: Group) {
    changeView({ ...view(), groups: view().groups.filter((x) => x.id !== g.id) }, true);
  }

  function moveGroup(g: Group, delta: number) {
    const gs = [...view().groups];
    const i = gs.findIndex((x) => x.id === g.id);
    const j = i + delta;
    if (i < 0 || j < 0 || j >= gs.length) return;
    [gs[i], gs[j]] = [gs[j], gs[i]];
    changeView({ ...view(), groups: gs }, true);
  }

  function openDelete(v: Vault) {
    dialog = deleteVaultDialog(v, () => {
      dialog = null;
      render();
    });
  }

  // ----- vault entries -----

  function state(v: Vault) {
    const c = ctx.status.coord;
    const vs = c?.vaults.find((x) => x.id === v.id);
    const badge = vaultBadge(c, vs);
    const running = c?.running_vault === v.id;
    const attention = badge.tone === "error" || (vs && !vs.initialized);
    const p = ctx.progress.get(v.id) ?? (running ? c?.progress ?? null : null);
    return { vs, badge, running, attention: !!attention, p };
  }

  function openButton(v: Vault, cls = "primary"): HTMLElement {
    return button("Open in Obsidian", () => act(async () => {
      const r = await api.openVault(v.id);
      guidance = r ? obsidianGuidance(r) : null;
      render();
    }), cls);
  }

  function dragHandle(v: Vault): HTMLElement {
    return h("button", {
      type: "button", class: "drag-handle", "aria-label": `Drag ${v.name} onto a group`, title: "Drag onto a group",
      onpointerdown: (e: PointerEvent) => startDrag(e, v),
    }, "⠿");
  }

  function card(v: Vault): HTMLElement {
    const { vs, badge, running, attention, p } = state(v);
    const acc = accountById(v.account_id);
    const frac = p ? progressFraction(p) : null;
    const detail = attention && vs ? attentionText(vs) : null;
    const last = v.id === ctx.config.last_used_vault;
    return h("article", { class: `vault-card ${attention ? "attention" : ""}`, "data-drop-vault": v.id, "data-vault": v.id },
      h("div", { class: "card-head" },
        h("div", {},
          h("h2", {}, v.name),
          h("p", { class: "muted small" }, providerLine(acc))),
        h("div", { class: "row nowrap" }, h("span", { class: `pill ${badge.tone}` }, badge.label), view().groups.length ? dragHandle(v) : null)),
      running && p
        ? h("div", { class: "card-progress" },
          h("div", { class: "bar" }, h("div", { style: `width:${Math.round((frac ?? 0.05) * 100)}%` })),
          h("p", { class: "muted small ellipsis" }, progressText(p)))
        : detail
          ? h("p", { class: "attention-text small" }, detail)
          : h("p", { class: "muted small ellipsis" }, `${v.local_path}${last ? " · last used" : ""}`),
      h("div", { class: "row" },
        attention ? button("Review", () => go(`#/vault?vault=${v.id}`), "warn-solid") : openButton(v),
        attention
          ? button("Open in Obsidian", () => act(() => api.openVault(v.id)))
          : button("Sync now", () => act(() => api.syncNow(v.id)), "", running || !vs?.initialized || !!vs?.paused),
        menu(v, false)));
  }

  function row(v: Vault): HTMLElement {
    const { vs, badge, attention } = state(v);
    const acc = accountById(v.account_id);
    const last = v.id === ctx.config.last_used_vault;
    return h("div", { class: `lrow ${attention ? "attention" : ""}`, role: "row", "data-drop-vault": v.id, "data-vault": v.id },
      h("span", { role: "cell", class: "lname" },
        view().groups.length ? dragHandle(v) : null,
        h("span", { class: "strong ellipsis" }, v.name), last ? h("span", { class: "small muted" }, " · last used") : null),
      h("span", { role: "cell", class: "small muted ellipsis" }, providerLine(acc)),
      h("span", { role: "cell" }, h("span", { class: `pill ${badge.tone}` }, badge.label)),
      h("span", { role: "cell", class: "small" }, shortDate(vs?.last_success_at ?? null) || "—"),
      h("span", { role: "cell", class: "lacts" },
        attention ? button("Review", () => go(`#/vault?vault=${v.id}`), "warn-solid") : openButton(v),
        menu(v, true)));
  }

  function menu(v: Vault, withSync: boolean): HTMLElement {
    const { vs, running } = state(v);
    const items: (HTMLElement | null)[] = [
      withSync ? item("Sync now", () => act(() => api.syncNow(v.id)), running || !vs?.initialized || !!vs?.paused) : null,
      item("Settings", () => go(`#/vault?vault=${v.id}`)),
      item("Show in folder", () => act(() => api.showVaultFolder(v.id))),
      item("Browse in the cloud", () => go(`#/browser?account=${v.account_id}&path=${encodeURIComponent(v.remote_path.split("/").slice(0, -1).join("/"))}`)),
      h("div", { class: "menu-sep", role: "separator" }),
      h("p", { class: "menu-label" }, "Move to group"),
      ...view().groups.map((g) => item(`${groupOf(v) === g.id ? "✓ " : ""}${g.name}`, () => moveTo(v.id, g.id), false, "menuitemradio", groupOf(v) === g.id)),
      view().groups.length ? item(`${groupOf(v) == null ? "✓ " : ""}Ungrouped`, () => moveTo(v.id, null), false, "menuitemradio", groupOf(v) == null) : null,
      item("+ New group…", () => { editing = { id: null, name: "", error: null, forVault: v.id }; render(); focusEditor(); }, false, "menuitem", false, "accent"),
      h("div", { class: "menu-sep", role: "separator" }),
      item("Delete vault…", () => openDelete(v), false, "menuitem", false, "danger"),
    ];
    return h("details", { class: "menu" },
      h("summary", { "aria-label": `More actions for ${v.name}` }, "⋯"),
      h("div", { class: "menu-list", role: "menu" }, items));
  }

  function item(label: string, f: () => void, disabled = false, role = "menuitem", checked?: boolean, cls = ""): HTMLElement {
    return h("button", {
      type: "button", role, class: cls, disabled, "aria-checked": role === "menuitemradio" ? String(!!checked) : undefined,
      onclick: (e: Event) => { (e.currentTarget as HTMLElement).closest("details")?.removeAttribute("open"); f(); },
    }, label);
  }

  // ----- drag onto a group header (pointer events: HTML5 drag and drop would clash with the
  // native file drop) -----

  function dropTargets() {
    return [...root.querySelectorAll<HTMLElement>("[data-drop-group]")].map((el) => {
      const r = el.getBoundingClientRect();
      const g = el.dataset.dropGroup ?? "";
      return { el, group: g === "" ? null : g, left: r.left, top: r.top, right: r.right, bottom: r.bottom };
    });
  }

  function startDrag(e: PointerEvent, v: Vault) {
    if (e.button !== 0) return;
    e.preventDefault();
    const ghost = h("div", { class: "drag-ghost", "aria-hidden": "true" }, v.name);
    document.body.append(ghost);
    drag = { vault: v.id, ghost, over: null };
    const targets = dropTargets();
    const move = (ev: PointerEvent) => {
      if (!drag) return;
      ghost.style.transform = `translate(${ev.clientX + 12}px, ${ev.clientY + 12}px)`;
      const hit = dropGroupAt(targets, ev.clientX, ev.clientY);
      const el = hit ? targets.find((t) => t.group === hit.group)?.el ?? null : null;
      if (el !== drag.over) {
        drag.over?.classList.remove("drop-over");
        el?.classList.add("drop-over");
        drag.over = el;
      }
    };
    const up = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      ghost.remove();
      drag?.over?.classList.remove("drop-over");
      const hit = dropGroupAt(targets, ev.clientX, ev.clientY);
      const id = drag?.vault;
      drag = null;
      if (hit && id) {
        const v2 = ctx.config.vaults.find((x) => x.id === id);
        if (v2 && groupOf(v2) !== hit.group) moveTo(id, hit.group);
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    move(e);
  }

  // ----- toolbar, sections -----

  function focusEditor() {
    setTimeout(() => root.querySelector<HTMLInputElement>("#group-name")?.focus(), 0);
  }

  function groupEditor(): HTMLElement | null {
    if (!editing) return null;
    const e = editing;
    return h("form", {
      class: "group-editor", onsubmit: (ev: Event) => { ev.preventDefault(); void saveGroupName(); },
    },
    h("label", { for: "group-name", class: "small strong" }, e.id ? "Rename group" : "New group"),
    h("input", {
      id: "group-name", type: "text", value: e.name, maxlength: "40", autocomplete: "off",
      oninput: (ev: Event) => { e.name = (ev.target as HTMLInputElement).value; },
      onkeydown: (ev: KeyboardEvent) => { if (ev.key === "Escape") { editing = null; render(); } },
    }),
    h("button", { type: "submit", class: "primary" }, e.id ? "Rename" : "Create"),
    button("Cancel", () => { editing = null; render(); }),
    e.error ? h("p", { class: "field-error small", role: "alert" }, e.error) : null);
  }

  function toolbar(): HTMLElement {
    const v = view();
    const seg = (layout: LibraryView["layout"], label: string, svg: string) => {
      const b = h("button", {
        type: "button", "aria-pressed": String(v.layout === layout),
        onclick: () => changeView({ ...view(), layout }, true),
      });
      b.innerHTML = `<svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true">${svg}</svg>`;
      b.append(label);
      return b;
    };
    const select = h("select", {
      "aria-label": "Sort by",
      onchange: (e: Event) => changeView({ ...view(), sort: { ...view().sort, key: (e.target as HTMLSelectElement).value as SortKey } }, true),
    }, (Object.keys(SORT_LABELS) as SortKey[]).map((k) => h("option", { value: k, selected: v.sort.key === k }, SORT_LABELS[k])));
    const textual = v.sort.key === "name" || v.sort.key === "provider";
    const dirLabel = textual ? (v.sort.desc ? "↓ Z → A" : "↑ A → Z") : (v.sort.desc ? "↓ Newest first" : "↑ Oldest first");
    return h("div", { class: "lib-toolbar", role: "toolbar", "aria-label": "Library view" },
      h("div", { class: "seg", role: "group", "aria-label": "Layout" },
        seg("grid", "Grid", '<rect x="2" y="2" width="5" height="5" rx="1"/><rect x="9" y="2" width="5" height="5" rx="1"/><rect x="2" y="9" width="5" height="5" rx="1"/><rect x="9" y="9" width="5" height="5" rx="1"/>'),
        seg("list", "List", '<path d="M2 4h12M2 8h12M2 12h12"/>')),
      h("label", { class: "inline small" }, "Sort by", select),
      h("button", {
        type: "button", class: "outline", "aria-label": `Direction: ${dirLabel.slice(2)}`,
        onclick: () => changeView({ ...view(), sort: { ...view().sort, desc: !view().sort.desc } }, true),
      }, dirLabel),
      h("span", { class: "grow" }),
      button("+ New group", () => { editing = { id: null, name: "", error: null }; render(); focusEditor(); }, "link"));
  }

  function entries(vs: Vault[], label: string): HTMLElement {
    if (view().layout === "list") {
      return h("div", { class: "ltable-box" },
        h("div", { class: "ltable", role: "table", "aria-label": label },
          h("div", { class: "lrow lhead", role: "row" },
            ["Name", "Account", "State", "Last sync", ""].map((t) => h("span", { role: "columnheader" }, t))),
          vs.map(row)));
    }
    return h("div", { class: "card-grid" }, vs.map(card));
  }

  function groupHeader(g: Group | null, count: number): HTMLElement {
    const name = g ? g.name : "Ungrouped";
    const collapsed = g?.collapsed ?? false;
    const gm = g
      ? h("details", { class: "menu" },
        h("summary", { "aria-label": `Group actions for ${g.name}` }, "⋯"),
        h("div", { class: "menu-list", role: "menu" },
          item("Rename…", () => { editing = { id: g.id, name: g.name, error: null }; render(); focusEditor(); }),
          item("Move up", () => moveGroup(g, -1), view().groups[0]?.id === g.id),
          item("Move down", () => moveGroup(g, 1), view().groups[view().groups.length - 1]?.id === g.id),
          item("Delete group", () => deleteGroup(g), false, "menuitem", false, "danger")))
      : null;
    return h("div", { class: "grp-head", "data-drop-group": g?.id ?? "" },
      h("button", {
        type: "button", class: "chev", "aria-expanded": String(!collapsed), "aria-label": `${collapsed ? "Expand" : "Collapse"} ${name}`,
        onclick: () => g && changeView({ ...view(), groups: view().groups.map((x) => (x.id === g.id ? { ...x, collapsed: !x.collapsed } : x)) }),
        disabled: !g,
      }, collapsed ? "▸" : "▾"),
      h("h2", { class: g ? "" : "muted" }, name),
      h("span", { class: "count" }, String(count)),
      collapsed ? h("span", { class: "muted small" }, "Collapsed · still syncing on schedule") : null,
      h("span", { class: "grow" }),
      gm);
  }

  function addCard(noAccount: boolean): HTMLElement {
    return h("a", { class: "add-card", href: noAccount ? "#/connect" : "#/browser" },
      h("span", { class: "plus", "aria-hidden": "true" }, "+"),
      h("strong", {}, "Add a vault"),
      h("span", { class: "muted small" }, noAccount ? "Connect an account first" : "Open one from your cloud or create a new one"));
  }

  function render() {
    if (drag) return;
    const vaults = orderedVaults();
    const noAccount = ctx.accounts.length === 0;
    const up = ctx.status.update_available;
    const groups = view().groups;
    let body: (HTMLElement | null)[];
    if (!groups.length) {
      body = [view().layout === "list"
        ? h("div", { class: "stack" }, vaults.length ? entries(vaults, "Vaults") : null, addCard(noAccount))
        : h("div", { class: "card-grid" }, vaults.map(card), addCard(noAccount))];
    } else {
      const ungrouped = vaults.filter((v) => groupOf(v) == null);
      body = [
        ...groups.map((g) => {
          const vs = vaults.filter((v) => groupOf(v) === g.id);
          return h("section", { class: "grp", "aria-label": `Group ${g.name}` },
            groupHeader(g, vs.length),
            g.collapsed ? null : vs.length ? entries(vs, `Vaults in ${g.name}`) : h("p", { class: "muted small grp-empty" }, "No vaults yet. Drag one here or use “Move to group” in its ⋯ menu."));
        }),
        h("section", { class: "grp", "aria-label": "Ungrouped" },
          groupHeader(null, ungrouped.length),
          view().layout === "list"
            ? h("div", { class: "stack" }, ungrouped.length ? entries(ungrouped, "Ungrouped vaults") : null, addCard(noAccount))
            : h("div", { class: "card-grid" }, ungrouped.map(card), addCard(noAccount))),
      ];
    }
    clear(root,
      up ? banner("info", S.update.available(up.version), " ",
        button(up.download_url ? S.update.download : S.update.page, () => void api.openUpdate(), "small"),
        h("div", { class: "small" }, S.update.howto)) : null,
      ctx.status.engine_error ? banner("error", ctx.status.engine_error) : null,
      h("div", { class: "page-head" },
        h("div", { class: "grow" },
          h("h1", {}, "Your vaults"),
          h("p", { class: "muted" }, summaryLine(ctx.status.coord, vaults, ctx.accounts.length))),
        vaults.length ? button("Sync all", () => act(() => api.syncAll())) : null,
        button("+ Add vault", () => go(noAccount ? "#/connect" : "#/browser"), "primary")),
      guidance,
      error ? banner("error", error) : null,
      vaults.length ? toolbar() : null,
      groupEditor(),
      ...body,
      vaults.length
        ? h("p", { class: "muted small" }, groups.length
          ? "Drag files onto a vault to copy them into it. Drag a vault by its ⠿ handle onto a group to move it; groups only change how the library looks."
          : "Drag files onto a vault to copy them into it; they upload with the next sync.")
        : null);
  }

  render();
  return {
    update: () => {
      dialog?.update();
      // Do not re-render under an open menu or the group name being typed.
      const a = document.activeElement;
      if (root.querySelector("details.menu[open]") || (a && a.id === "group-name")) return;
      render();
    },
    dispose: () => {
      dialog?.close();
      window.clearTimeout(saveTimer);
    },
  };
}
