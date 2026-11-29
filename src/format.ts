// Pure presentation helpers (unit-tested with Vitest).
import type { Boot, CoordStatus, Outcome, PauseReason, Progress, StepStatus } from "./types";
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

export function bootLabel(b: Boot): string {
  switch (b.stage) {
    case "starting":
      return S.boot.starting;
    case "checking_updates":
      return S.boot.checkingUpdates;
    case "updating":
      return S.boot.updating;
    case "syncing":
      return S.boot.syncing;
    case "launching":
      return S.boot.launching;
    case "decision":
      return S.boot.decision;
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

export function statusLine(s: CoordStatus | null): string {
  if (!s) return S.boot.starting;
  if (s.running) return S.tray.syncing;
  if (s.engine_error) return s.engine_error;
  if (s.paused) return S.tray.paused;
  if (!s.last) return S.tray.never;
  const t = localTime(s.last.started_at);
  return s.last.outcome === "Success" ? `${S.tray.last} ${t} ✓` : `${S.tray.lastFailed(t)} — ${outcomeLabel[s.last.outcome]}`;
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

export const ROUTES = ["status", "wizard", "settings", "accounts", "logs", "recovery"] as const;
export type Route = (typeof ROUTES)[number];

export function parseRoute(hash: string): Route {
  const r = hash.replace(/^#\/?/, "").split(/[/?]/)[0];
  return (ROUTES as readonly string[]).includes(r) ? (r as Route) : "status";
}
