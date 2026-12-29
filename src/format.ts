// Pure presentation helpers (unit-tested with Vitest).
import type { Boot, CoordStatus, DeleteScope, DropOutcome, Hazard, Outcome, PauseReason, Profile, Progress, RemoteEntry, RunSummary, StepStatus, Vault, VaultStatus } from "./types";
import { S } from "./strings";

export function bytes(n: number | null | undefined): string {
  if (n == null) return "?";
  const u = ["B", "KB", "MB", "GB", "TB"];
  let v = n;
  let i = 0;
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i++;
  }
  return `${i === 0 ? v : v.toFixed(1)} ${u[i]}`;
}

export function duration(ms: number): string {
  if (ms < 1000) return `${ms} ms`;
  const s = Math.round(ms / 1000);
  if (s < 60) return `${s} s`;
  return `${Math.floor(s / 60)} min ${s % 60} s`;
}

export function localTime(iso: string): string {
  const d = new Date(iso);
  if (isNaN(d.getTime())) return "";
  return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

export function localDateTime(iso: string): string {
  const d = new Date(iso);
  if (isNaN(d.getTime())) return iso;
  return d.toLocaleString([], { dateStyle: "short", timeStyle: "short" });
}

/** "Today 14:32" or a short date, for listings. */
export function shortDate(iso: string | null, now = new Date()): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (isNaN(d.getTime())) return "";
  if (d.toDateString() === now.toDateString()) return `Today ${localTime(iso)}`;
  return d.toLocaleDateString([], { day: "numeric", month: "short", year: d.getFullYear() === now.getFullYear() ? undefined : "numeric" });
}

/** Group header under the pointer while dragging a vault (`null`: ungrouped section). */
export function dropGroupAt(
  targets: { group: string | null; left: number; top: number; right: number; bottom: number }[], x: number, y: number,
): { group: string | null } | undefined {
  const t = targets.find((r) => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom);
  return t ? { group: t.group } : undefined;
}

/** Delete dialog's main button: file scopes need the exact (trimmed, case-sensitive) name. */
export function deleteButton(scope: DeleteScope, typed: string, name: string): { enabled: boolean; label: string } {
  if (scope === "library") return { enabled: true, label: "Remove from library" };
  return {
    enabled: typed.trim() === name,
    label: scope === "local" ? `Delete ${name} from this computer` : `Delete ${name} everywhere`,
  };
}

/** Modification-time cell of the browser: a dash for a folder whose time is unknown. */
export function entryDate(e: { is_dir: boolean; modified: string | null }, now = new Date()): string {
  const s = shortDate(e.modified, now);
  return s || (e.is_dir ? "—" : "");
}

export const outcomeLabel: Record<Outcome, string> = S.outcomes;

export type Tone = "ok" | "warn" | "error" | "info";

export function outcomeTone(o: Outcome): Tone {
  switch (o) {
    case "Success":
      return "ok";
    case "SuccessWithConflicts":
    case "TransientError":
    case "Cancelled":
      return "warn";
    default:
      return "error";
  }
}

export function pauseText(p: PauseReason): string {
  return S.pause[p];
}

/** Recovery screen applies to these outcomes (tray-ui spec). */
export function needsRecovery(o: Outcome): boolean {
  return ["NeedsResync", "SafetyStop", "AuthError", "QuotaExceeded", "ConfigError"].includes(o);
}

export function bootLabel(b: Boot, vaultName: (id: string) => string = (id) => id): string {
  switch (b.stage) {
    case "starting":
      return S.boot.starting;
    case "syncing":
      return `${S.boot.syncing} ${vaultName(b.vault)}`;
    case "launching":
      return S.boot.launching;
    case "decision":
      return `${vaultName(b.vault)}: ${S.boot.decision}`;
    case "onboarding":
      return S.boot.onboarding;
    case "resident":
      return "";
  }
}

export function phaseLabel(p: Progress["phase"]): string {
  return S.phases[p];
}

/** Fraction 0..1 of the run's progress, or null when totals are unknown. */
export function progressFraction(p: Progress): number | null {
  if (p.total_bytes > 0) return Math.min(1, p.bytes / p.total_bytes);
  if (p.total_transfers > 0) return Math.min(1, p.transfers / p.total_transfers);
  return null;
}

export function progressText(p: Progress): string {
  const parts = [phaseLabel(p.phase)];
  if (p.total_transfers) parts.push(`${p.transfers} of ${p.total_transfers}`);
  if (p.current_file) parts.push(p.current_file);
  return parts.join(" · ");
}

export interface Badge { tone: Tone | "sync"; label: string }

/** Hazards that put a vault in the warning state; "may have been renamed" hints do not. */
export function isWarningHazard(h: Hazard): boolean {
  return h.kind !== "encoded_name";
}

/** A vault card's badge: syncing, needs attention, warning, synced at, not synced. */
export function vaultBadge(c: CoordStatus | null, v: VaultStatus | undefined): Badge {
  if (!v) return { tone: "info", label: S.vault.notSynced };
  if (c?.running_vault === v.id) return { tone: "sync", label: S.vault.syncing };
  if (v.paused || (v.last && needsRecovery(v.last.outcome))) return { tone: "error", label: S.vault.attention };
  if (!v.initialized) return { tone: "warn", label: S.vault.setup };
  if (v.queued) return { tone: "info", label: S.vault.queued };
  if (!v.last) return { tone: "info", label: S.vault.notSynced };
  const t = localTime(v.last.started_at);
  // Unresolved conflicts, not the last run's, decide the conflict warning: it lasts until the
  // copies are gone (conflict-tracking spec).
  if (v.last.outcome === "Success" || v.last.outcome === "SuccessWithConflicts") {
    if (v.unresolved_conflicts?.length) return { tone: "warn", label: `${S.vault.syncedAt(t)} · ${S.vault.conflicts}` };
    const skipped = v.last.hazards.filter((x) => x.kind === "not_synced").length;
    if (skipped) return { tone: "warn", label: S.vault.notSyncedFiles(skipped) };
    return v.last.hazards.some(isWarningHazard) ? { tone: "warn", label: `${S.vault.syncedAt(t)} · ${S.vault.warnings}` } : { tone: "ok", label: S.vault.syncedAt(t) };
  }
  return outcomeTone(v.last.outcome) === "warn" ? { tone: "warn", label: S.vault.retry } : { tone: "error", label: S.vault.attention };
}

/** A run's outcome in words. "Resync required" only when nothing but a resync helps. */
export function runLabel(r: RunSummary): string {
  return r.outcome === "NeedsResync" && r.cause && r.cause.rule_id !== "baseline_missing" ? S.didNotFinish : outcomeLabel[r.outcome];
}

/** A normal sync may still recover this paused vault, so "Try again" makes sense (tray-ui spec). */
export function canRetrySync(v: VaultStatus): boolean {
  return v.paused === "needs_resync" && v.initialized && v.last?.cause?.rule_id !== "baseline_missing";
}

/** The safety stop bisync raises when every file on one side changed (sync-engine spec). */
export function isAllFilesChanged(last: RunSummary | null | undefined): boolean {
  return last?.outcome === "SafetyStop" && last.cause?.rule_id === "all_files_changed";
}

/** Recovery screen content for the all-files-changed safety stop; `provider` names the cloud. */
export function allChangedRecovery(provider: string) {
  return {
    title: "Sync paused: every file changed",
    text: `Every file changed on one side since the last sync (on this computer or on ${provider}), so the sync stopped before copying anything. Nothing was synced.`,
    restore: { title: `Restore from ${provider}`, text: `Replace the changes with the files on ${provider}. Recommended if a plugin or tool changed your notes by mistake.` },
    force: {
      title: "The changes are intended",
      text: "Sync anyway: copy the changed files to the other side. Edits made on both sides are still kept as conflict copies. You will be asked to confirm.",
      button: "Sync anyway…",
      confirm: "Sync anyway? Every changed file will replace its version on the other side.",
    },
  };
}

/** One line explaining a vault that needs attention. */
export function attentionText(v: VaultStatus): string | null {
  const last = v.last;
  if (last?.outcome === "SafetyStop" && last.blocked) {
    return S.vault.safetyStop(last.blocked.count, last.blocked.total, last.blocked.side);
  }
  if (last && needsRecovery(last.outcome)) return last.cause?.cause ?? outcomeLabel[last.outcome];
  if (v.paused) return `${S.vault.paused}: ${S.pause[v.paused]}`;
  if (!v.initialized) return S.vault.needsFirstSync;
  return null;
}

export function summaryLine(c: CoordStatus | null, vaults: Vault[], accounts: number): string {
  const n = vaults.length;
  const parts = [`${n} ${n === 1 ? "vault" : "vaults"}`, `${accounts} ${accounts === 1 ? "account" : "accounts"}`];
  if (c?.running) parts.push(S.vault.syncing.toLowerCase());
  else {
    const bad = c?.vaults.filter((v) => v.paused || (v.last && needsRecovery(v.last.outcome))).length ?? 0;
    if (bad) parts.push(bad === 1 ? "1 needs attention" : `${bad} need attention`);
  }
  return parts.join(" · ");
}

export function providerLine(p: Profile | undefined): string {
  if (!p) return S.vault.noAccount;
  const who = p.identity ?? p.label;
  return `${S.provider[p.kind]} · ${who}`;
}

export function stepIcon(s: StepStatus): string {
  return { running: "…", passed: "✓", warning: "!", not_reported: "–", failed: "✗", not_run: "·" }[s];
}

export function parseInterval(raw: string): { ok: true; value: number } | { ok: false; error: string } {
  const t = raw.trim();
  if (!/^\d+$/.test(t)) return { ok: false, error: S.interval.range };
  const v = Number(t);
  if (v < 1 || v > 120) return { ok: false, error: S.interval.range };
  return { ok: true, value: v };
}

export function parseExcludes(text: string): string[] {
  return text
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
}

/** Breadcrumb segments from the account root down to `path` (both relative, `/`-separated). */
export function crumbs(root: string, path: string): { name: string; path: string }[] {
  const r = root.replace(/^\/+|\/+$/g, "");
  const p = path.replace(/^\/+|\/+$/g, "");
  const out = [{ name: r.split("/").pop() || "/", path: r }];
  if (p === r || !p.startsWith(r ? `${r}/` : "")) return out;
  const rest = (r ? p.slice(r.length + 1) : p).split("/").filter(Boolean);
  let acc = r;
  for (const seg of rest) {
    acc = acc ? `${acc}/${seg}` : seg;
    out.push({ name: seg, path: acc });
  }
  return out;
}

/** The library vault opened from this remote folder, if any. */
export function openedVault(vaults: Vault[], accountId: string, e: RemoteEntry): Vault | undefined {
  return vaults.find((v) => v.account_id === accountId && v.remote_path === e.path);
}

export const ROUTES = ["library", "welcome", "connect", "browser", "vault", "accounts", "logs", "settings", "status", "wizard", "recovery"] as const;
export type Route = (typeof ROUTES)[number];

export interface ParsedRoute { route: Route; params: URLSearchParams }

/** `#/vault?vault=abc` → route and params. Legacy routes map to their new screens. */
export function parseRoute(hash: string): ParsedRoute {
  const body = hash.replace(/^#\/?/, "");
  const [name, query = ""] = body.split("?");
  const params = new URLSearchParams(query);
  const r = name.split("/")[0];
  if (r === "recovery") return { route: params.get("vault") ? "vault" : "library", params };
  if (r === "wizard") return { route: "welcome", params };
  return { route: (ROUTES as readonly string[]).includes(r) ? (r as Route) : "library", params };
}

/** Confirmation after a drop: files copied (folder contents included), renamed and skipped items. */
export function dropSummary(out: DropOutcome, vault: string): string {
  const notes = [
    out.renamed ? `${out.renamed} renamed to keep both` : "",
    out.skipped ? `${out.skipped} ${out.skipped === 1 ? "link" : "links"} skipped` : "",
  ].filter(Boolean);
  return `${out.files} ${out.files === 1 ? "file" : "files"} copied into “${vault}”${notes.length ? ` (${notes.join(", ")})` : ""}. Uploading with the next sync.`;
}
