import { describe, expect, it } from "vitest";
import {
  allChangedRecovery, isAllFilesChanged,
  attentionText, bytes, canRetrySync, runLabel, crumbs, deleteButton, dropGroupAt, dropSummary, duration, entryDate, needsRecovery, openedVault, outcomeTone, parseExcludes, parseInterval,
  parseRoute, progressFraction, providerLine, shortDate, summaryLine, vaultBadge,
} from "./format";
import type { CoordStatus, Profile, RemoteEntry, RunSummary, Vault, VaultStatus } from "./types";

const vs = (id: string, extra: Partial<VaultStatus> = {}): VaultStatus => ({
  id, paused: null, last: null, initialized: true, consecutive_transient: 0, final_retry_pending: false,
  queued: false, next_periodic_at: null, last_success_at: null, unresolved_conflicts: [], ...extra,
});
const coord = (vaults: VaultStatus[], extra: Partial<CoordStatus> = {}): CoordStatus => ({
  running: null, running_vault: null, progress: null, obsidian_running: false, quitting: false, engine_error: null,
  vaults, ...extra,
});
const vault = (id: string, account = "acc", remote = `Obsidian/${id}`): Vault => ({
  id, name: id, account_id: account, remote_path: remote, local_path: `/v/${id}`, interval_min: 5, closed_interval_min: 5, extra_excludes: [], added_at: null, group_id: null,
});
const run = (o: RunSummary["outcome"]): RunSummary => ({
  id: "i", kind: "periodic", started_at: "2026-11-29T14:32:00Z", duration_ms: 1, outcome: o, cause: null,
  warnings: [], blocked: null, uploads: 0, downloads: 0, bytes: 0, conflicts: [], hazards: [], preview: null, log_file: "l",
});

describe("all-files-changed safety stop", () => {
  it("is recognised by its rule and offers restore and a confirmed sync anyway", () => {
    const stop = { ...run("SafetyStop"), cause: { rule_id: "all_files_changed", outcome: "SafetyStop" as const, cause: "c", fixes: [], excerpt: "" } };
    expect(isAllFilesChanged(stop)).toBe(true);
    expect(isAllFilesChanged({ ...run("SafetyStop"), blocked: { side: "local", count: 3, total: 4 } })).toBe(false);
    expect(isAllFilesChanged(run("Success"))).toBe(false);
    const m = allChangedRecovery("Dropbox");
    expect(m.title).toBe("Sync paused: every file changed");
    expect(m.restore.title).toBe("Restore from Dropbox");
    expect(m.force.button).toBe("Sync anyway…");
    expect(m.force.confirm).toMatch(/^Sync anyway\?/);
  });
});

describe("try again after a failed sync", () => {
  const failed = (rule_id: string, cause = "c"): RunSummary =>
    ({ ...run("NeedsResync"), cause: { rule_id, outcome: "NeedsResync", cause, fixes: [], excerpt: "" } });
  const paused = (last: RunSummary | null, extra: Partial<VaultStatus> = {}) => vs("a", { paused: "needs_resync", last, ...extra });
  it("is offered when a normal sync may recover", () => {
    expect(canRetrySync(paused(failed("file_failed")))).toBe(true);
    // The generic cause, also as saved by earlier versions.
    expect(canRetrySync(paused(failed("needs_resync")))).toBe(true);
    // A resync preview that failed offline replaced the last result.
    expect(canRetrySync(paused({ ...run("TransientError"), cause: { ...failed("network").cause!, outcome: "TransientError" } }))).toBe(true);
  });
  it("is not offered when only a resync helps, or for other pauses", () => {
    expect(canRetrySync(paused(failed("baseline_missing")))).toBe(false);
    expect(canRetrySync(paused(failed("file_failed"), { initialized: false }))).toBe(false);
    expect(canRetrySync(vs("a", { paused: "baseline_changed", last: failed("file_failed") }))).toBe(false);
    expect(canRetrySync(vs("a", { last: run("Success") }))).toBe(false);
  });
  it("labels the run as unfinished unless only a resync helps", () => {
    expect(runLabel(failed("file_failed"))).toBe("Did not finish");
    expect(runLabel(failed("baseline_missing"))).toBe("Resync required");
    expect(runLabel(run("NeedsResync"))).toBe("Resync required");
    expect(runLabel(run("Success"))).toBe("Success");
  });
  it("counts the files left out of a sync on the vault card", () => {
    const hazard = (path: string, kind = "not_synced") => ({ path, kind, hint: "h" });
    const label = (hazards: RunSummary["hazards"]) => vaultBadge(coord([]), vs("a", { last: { ...run("Success"), hazards } }));
    expect(label([hazard("a.md")]).label).toBe("1 file not synced");
    expect(label([hazard("a.md"), hazard("b.md"), hazard("c:.md", "forbidden_chars")]).label).toBe("2 files not synced");
    expect(label([hazard("a.md")]).tone).toBe("warn");
    expect(label([]).tone).toBe("ok");
  });
  it("names the file on the vault card", () => {
    expect(attentionText(paused(failed("file_failed", 'Could not sync "Daily/today.md"')))).toBe('Could not sync "Daily/today.md"');
  });
});

describe("format", () => {
  it("bytes and durations", () => {
    expect(bytes(512)).toBe("512 B");
    expect(bytes(1536)).toBe("1.5 KB");
    expect(bytes(5 * 1024 ** 3)).toBe("5.0 GB");
    expect(bytes(null)).toBe("?");
    expect(duration(250)).toBe("250 ms");
    expect(duration(61_000)).toBe("1 min 1 s");
  });

  it("interval validation matches the onboarding spec", () => {
    expect(parseInterval("5")).toEqual({ ok: true, value: 5 });
    expect(parseInterval("120")).toEqual({ ok: true, value: 120 });
    for (const bad of ["0", "500", "1.5", "", "abc", "-3"]) {
      const r = parseInterval(bad);
      expect(r.ok).toBe(false);
      if (!r.ok) expect(r.error).toContain("1 to 120");
    }
  });

  it("routes with params and legacy routes", () => {
    expect(parseRoute("#/library").route).toBe("library");
    const v = parseRoute("#/vault?vault=abc");
    expect(v.route).toBe("vault");
    expect(v.params.get("vault")).toBe("abc");
    expect(parseRoute("#/recovery?vault=abc").route).toBe("vault");
    // Conflict notifications open the vault view of their vault.
    const conflictRoute = parseRoute("#/vault?vault=abc");
    expect(conflictRoute.route).toBe("vault");
    expect(conflictRoute.params.get("vault")).toBe("abc");
    expect(parseRoute("#/recovery").route).toBe("library");
    expect(parseRoute("#/wizard").route).toBe("welcome");
    expect(parseRoute("#/nope").route).toBe("library");
    expect(parseRoute("").route).toBe("library");
  });

  it("vault badges per state", () => {
    expect(vaultBadge(coord([]), vs("a", { last: run("Success") })).label).toMatch(/^Synced /);
    expect(vaultBadge(coord([]), vs("a", { last: run("Success") })).tone).toBe("ok");
    expect(vaultBadge(coord([], { running: "manual", running_vault: "a" }), vs("a")).label).toBe("Syncing…");
    expect(vaultBadge(coord([], { running: "manual", running_vault: "b" }), vs("a", { last: run("Success") })).tone).toBe("ok");
    expect(vaultBadge(coord([]), vs("a", { paused: "safety_stop", last: run("SafetyStop") }))).toEqual({ tone: "error", label: "Needs attention" });
    expect(vaultBadge(coord([]), vs("a", { initialized: false })).label).toBe("First sync pending");
    const unresolved = [{ path: "Note.md", copies: ["Note.conflict1.md"] }];
    expect(vaultBadge(coord([]), vs("a", { last: run("SuccessWithConflicts"), unresolved_conflicts: unresolved })).label).toMatch(/conflicts$/);
    // Still a warning after a later successful run, while the copies exist.
    expect(vaultBadge(coord([]), vs("a", { last: run("Success"), unresolved_conflicts: unresolved })).tone).toBe("warn");
    // "May have been renamed" hints are informational.
    const hint = { path: "a：b.md", kind: "encoded_name", hint: "h", original: "a:b.md" };
    expect(vaultBadge(coord([]), vs("a", { last: { ...run("Success"), hazards: [hint] } })).tone).toBe("ok");
    expect(vaultBadge(coord([]), vs("a", { last: { ...run("Success"), hazards: [{ ...hint, kind: "long_path" }] } })).tone).toBe("warn");
    // Resolved: a plain success.
    expect(vaultBadge(coord([]), vs("a", { last: run("SuccessWithConflicts") })).tone).toBe("ok");
    expect(vaultBadge(coord([]), vs("a", { last: run("TransientError") }))).toEqual({ tone: "warn", label: "Will retry" });
    expect(vaultBadge(coord([]), vs("a", { queued: true, last: run("Success") })).label).toBe("Waiting to sync");
    expect(vaultBadge(coord([]), undefined).label).toBe("Not synced yet");
  });

  it("attention text explains a safety stop", () => {
    const r = { ...run("SafetyStop"), blocked: { side: "local", count: 214, total: 380 } };
    expect(attentionText(vs("a", { paused: "safety_stop", last: r }))).toBe(
      "Safety stop: 214 of 380 files are missing on this computer, so they were not deleted in the cloud. Nothing was deleted.");
    expect(attentionText(vs("a", { initialized: false }))).toMatch(/first sync/);
    expect(attentionText(vs("a", { last: run("Success") }))).toBeNull();
  });

  it("summary and provider lines", () => {
    expect(summaryLine(coord([vs("a"), vs("b", { paused: "auth_error" })]), [vault("a"), vault("b")], 1)).toBe("2 vaults · 1 account · 1 needs attention");
    expect(summaryLine(coord([], { running: "x" }), [vault("a")], 2)).toBe("1 vault · 2 accounts · syncing…");
    const p = { kind: "onedrive_personal", label: "OneDrive", identity: "me@outlook.com" } as Profile;
    expect(providerLine(p)).toBe("OneDrive · me@outlook.com");
    expect(providerLine(undefined)).toBe("Account missing");
  });

  it("breadcrumbs stay at or below the vault folder", () => {
    expect(crumbs("Obsidian", "Obsidian")).toEqual([{ name: "Obsidian", path: "Obsidian" }]);
    expect(crumbs("/Obsidian/", "Obsidian/Archivio/2024")).toEqual([
      { name: "Obsidian", path: "Obsidian" },
      { name: "Archivio", path: "Obsidian/Archivio" },
      { name: "2024", path: "Obsidian/Archivio/2024" },
    ]);
    expect(crumbs("Obsidian", "Other/x")).toEqual([{ name: "Obsidian", path: "Obsidian" }]);
    expect(crumbs("", "A/B").map((c) => c.path)).toEqual(["", "A", "A/B"]);
  });

  it("opened vault and short dates", () => {
    const e: RemoteEntry = { name: "Lavoro", path: "Obsidian/Lavoro", is_dir: true, is_vault: true, size: null, modified: null };
    expect(openedVault([vault("Lavoro")], "acc", e)?.id).toBe("Lavoro");
    expect(openedVault([vault("Lavoro", "other")], "acc", e)).toBeUndefined();
    const now = new Date("2026-12-01T15:00:00");
    expect(shortDate("2026-12-01T14:32:00", now)).toMatch(/^Today /);
    expect(shortDate(null, now)).toBe("");
    expect(shortDate("2026-10-03T10:00:00", now)).not.toMatch(/2026/);
    expect(shortDate("2025-10-03T10:00:00", now)).toMatch(/2025/);
    for (const p of ["deleting", "deletion_incomplete", "unknown"] as const) {
      expect(vaultBadge(coord([]), vs("a", { paused: p })).tone).toBe("error");
      expect(attentionText(vs("a", { paused: p }))).toMatch(/^Sync paused: \S/);
    }
    const targets = [{ group: "g", left: 0, top: 0, right: 100, bottom: 40 }, { group: null, left: 0, top: 50, right: 100, bottom: 90 }];
    expect(dropGroupAt(targets, 10, 10)).toEqual({ group: "g" });
    expect(dropGroupAt(targets, 10, 60)).toEqual({ group: null });
    expect(dropGroupAt(targets, 10, 45)).toBeUndefined();
    expect(deleteButton("library", "", "Lavoro")).toEqual({ enabled: true, label: "Remove from library" });
    expect(deleteButton("everywhere", "lavoro", "Lavoro").enabled).toBe(false);
    expect(deleteButton("everywhere", "  Lavoro ", "Lavoro")).toEqual({ enabled: true, label: "Delete Lavoro everywhere" });
    expect(deleteButton("local", "Lavoro", "Lavoro").label).toBe("Delete Lavoro from this computer");
    expect(deleteButton("local", "", "Lavoro").enabled).toBe(false);
    expect(entryDate({ is_dir: true, modified: null }, now)).toBe("—");
    expect(entryDate({ is_dir: false, modified: null }, now)).toBe("");
    expect(entryDate({ is_dir: true, modified: "2026-11-28T10:00:00Z" }, now)).not.toBe("—");
  });

  it("progress fraction prefers bytes, then files", () => {
    const p = { job: "x", vault: "a", phase: "transferring" as const, bytes: 50, total_bytes: 200, transfers: 1, total_transfers: 40, current_file: null };
    expect(progressFraction(p)).toBe(0.25);
    expect(progressFraction({ ...p, total_bytes: 0 })).toBe(1 / 40);
    expect(progressFraction({ ...p, total_bytes: 0, total_transfers: 0 })).toBeNull();
  });

  it("tones, recovery outcomes, excludes", () => {
    expect(outcomeTone("Success")).toBe("ok");
    expect(outcomeTone("SuccessWithConflicts")).toBe("warn");
    expect(outcomeTone("AuthError")).toBe("error");
    expect(needsRecovery("NeedsResync")).toBe(true);
    expect(needsRecovery("TransientError")).toBe(false);
    expect(parseExcludes("*.pdf\n\n  Private/**  \r\n")).toEqual(["*.pdf", "Private/**"]);
  });
});

describe("dropSummary", () => {
  const out = (files: number, renamed = 0, skipped = 0) => ({ paths: [], files, renamed, skipped });
  it("counts the files copied, folder contents included", () => {
    expect(dropSummary(out(12), "DnD")).toBe("12 files copied into “DnD”. Uploading with the next sync.");
    expect(dropSummary(out(1), "DnD")).toBe("1 file copied into “DnD”. Uploading with the next sync.");
  });
  it("mentions renamed items and skipped links", () => {
    expect(dropSummary(out(2, 1), "DnD")).toBe("2 files copied into “DnD” (1 renamed to keep both). Uploading with the next sync.");
    expect(dropSummary(out(1, 0, 1), "P")).toBe("1 file copied into “P” (1 link skipped). Uploading with the next sync.");
    expect(dropSummary(out(3, 2, 2), "P")).toBe("3 files copied into “P” (2 renamed to keep both, 2 links skipped). Uploading with the next sync.");
  });
});
