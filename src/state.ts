// Shared UI state: status snapshot, configuration and accounts, refreshed from the backend.
import { api } from "./api";
import { S } from "./strings";
import type { Account, Config, LibraryView, Progress, StatusDto, Theme, Vault, VaultStatus } from "./types";
import type { UpdateUi } from "./update";

export interface Ctx {
  status: StatusDto;
  config: Config;
  accounts: Account[];
  /** Latest progress per vault (throttled events). */
  progress: Map<string, Progress>;
  /** Update banner state for this session only (dismissed, last action error). */
  updateUi: UpdateUi;
}

export const ctx: Ctx = {
  status: {
    coord: null, boot: { stage: "starting" }, app_version: "", engine_version: null, engine_error: null, update: null,
  },
  config: {
    schema_version: 2, accounts: [], vaults: [], last_used_vault: null,
    library: { layout: "grid", sort: { key: "name", desc: false }, groups: [] },
    appearance: { theme: "system" }, updates: { auto_download: true },
  },
  accounts: [],
  progress: new Map(),
  updateUi: { dismissed: false, error: null },
};

export async function refreshStatus(): Promise<void> {
  ctx.status = await api.getStatus();
}

export async function refreshAll(): Promise<void> {
  const [status, config, accounts] = await Promise.all([api.getStatus(), api.getConfig(), api.listProfiles()]);
  ctx.status = status;
  ctx.config = config;
  ctx.accounts = accounts;
  applyTheme(config.appearance?.theme ?? "system");
}

/** Appearance spec: no attribute follows the OS (CSS media query); "light"/"dark" force one. */
export function applyTheme(theme: Theme, root: { dataset: DOMStringMap } = document.documentElement): void {
  if (theme === "light" || theme === "dark") root.dataset.theme = theme;
  else delete root.dataset.theme;
}

export function vaultName(id: string): string {
  return ctx.config.vaults.find((v) => v.id === id)?.name ?? id;
}

export function vaultById(id: string | null): Vault | undefined {
  return id ? ctx.config.vaults.find((v) => v.id === id) : undefined;
}

export function accountById(id: string | null | undefined): Account | undefined {
  return id ? ctx.accounts.find((a) => a.id === id) : undefined;
}

/**
 * Library order (library-organization spec: sort order): by the chosen key and direction;
 * vaults without a value for the key come last either way, by name.
 */
export function sortVaults(
  vaults: Vault[], status: VaultStatus[], sort: LibraryView["sort"], providerOf: (v: Vault) => string,
): Vault[] {
  const byName = (a: Vault, b: Vault) => a.name.localeCompare(b.name, undefined, { sensitivity: "base", numeric: true });
  const lastSuccess = new Map(status.map((s) => [s.id, s.last_success_at]));
  const key = (v: Vault): string | null => {
    switch (sort.key) {
      case "name": return v.name;
      case "added": return v.added_at;
      case "last_success": return lastSuccess.get(v.id) ?? null;
      case "provider": return providerOf(v) || null;
    }
  };
  const dir = sort.desc ? -1 : 1;
  return [...vaults].sort((a, b) => {
    const ka = key(a);
    const kb = key(b);
    if (ka == null || kb == null) return ka == null && kb == null ? byName(a, b) : ka == null ? 1 : -1;
    let c: number;
    if (sort.key === "name" || sort.key === "provider") {
      c = ka.localeCompare(kb, undefined, { sensitivity: "base", numeric: true });
    } else {
      c = Date.parse(ka) - Date.parse(kb);
    }
    return c !== 0 ? c * dir : byName(a, b);
  });
}

/** The library's vaults in the chosen order. */
export function orderedVaults(): Vault[] {
  return sortVaults(ctx.config.vaults, ctx.status.coord?.vaults ?? [], ctx.config.library.sort,
    (v) => { const a = accountById(v.account_id); return a ? S.provider[a.kind] : ""; });
}

export function go(hash: string): void {
  if (location.hash === hash) window.dispatchEvent(new HashChangeEvent("hashchange"));
  else location.hash = hash;
}
