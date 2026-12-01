// Shared UI state: status snapshot, configuration and accounts, refreshed from the backend.
import { api } from "./api";
import type { Account, Config, Progress, StatusDto, Vault } from "./types";

export interface Ctx {
  status: StatusDto;
  config: Config;
  accounts: Account[];
  /** Latest progress per vault (throttled events). */
  progress: Map<string, Progress>;
}

export const ctx: Ctx = {
  status: {
    coord: null, boot: { stage: "starting" }, app_version: "", engine_version: null, engine_error: null, update_available: null,
  },
  config: { schema_version: 2, accounts: [], vaults: [], last_used_vault: null },
  accounts: [],
  progress: new Map(),
};

export async function refreshStatus(): Promise<void> {
  ctx.status = await api.getStatus();
}

export async function refreshAll(): Promise<void> {
  const [status, config, accounts] = await Promise.all([api.getStatus(), api.getConfig(), api.listProfiles()]);
  ctx.status = status;
  ctx.config = config;
  ctx.accounts = accounts;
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

/** Vaults with the last used first, then library order. */
export function orderedVaults(): Vault[] {
  const last = ctx.config.last_used_vault;
  return [...ctx.config.vaults].sort((a, b) => (a.id === last ? -1 : b.id === last ? 1 : 0));
}

export function go(hash: string): void {
  if (location.hash === hash) window.dispatchEvent(new HashChangeEvent("hashchange"));
  else location.hash = hash;
}
