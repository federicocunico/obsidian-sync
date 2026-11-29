// Status window (obsidian-launcher + tray-ui specs): boot step, progress, outcome banner,
// pre-launch decision, conflicts, filename hazards, Obsidian guidance.
import { api, errText } from "../api";
import { banner, button, clear, copyText, h } from "../dom";
import { bootLabel, bytes, localTime, needsRecovery, outcomeLabel, outcomeTone, phaseLabel, progressFraction, statusLine } from "../format";
import { S } from "../strings";
import type { OpenResult, Progress, RunSummary, StatusDto } from "../types";

export function obsidianGuidance(r: OpenResult): HTMLElement | null {
  if (!r.installed) {
    return banner("warn", S.obsidian.notInstalled, " ", button(S.obsidian.download, () => void api.openExternal("obsidian_download"), "small"));
  }
  if (r.registration === "not_registered") {
    const copy = button(S.obsidian.copy, async () => {
      if (await copyText(r.vault_path)) copy.textContent = S.obsidian.copied;
    }, "small");
    return banner("info", S.obsidian.notRegistered, " ", h("code", {}, r.vault_path), " ", copy);
  }
  return null;
}

function progressBlock(p: Progress): HTMLElement {
  const f = progressFraction(p);
  return h("div", { class: "progress" },
    h("div", {}, `${phaseLabel(p.phase)}`, p.total_transfers ? ` — ${p.transfers} / ${p.total_transfers} files` : "",
      p.total_bytes ? `, ${bytes(p.bytes)} / ${bytes(p.total_bytes)}` : ""),
    h("progress", { max: "1", value: f ?? undefined }),
    p.current_file ? h("div", { class: "muted ellipsis" }, p.current_file) : null);
}

function runDetails(s: RunSummary): HTMLElement {
  return h("div", {},
    h("p", { class: "muted" }, `${localTime(s.started_at)} · ↑ ${s.uploads} · ↓ ${s.downloads}`),
    s.conflicts.length ? h("details", { open: true }, h("summary", {}, `Conflicts (${s.conflicts.length}) — both versions were kept`),
      h("ul", {}, s.conflicts.map((c) => h("li", {}, h("code", {}, c.path), c.copies.length ? ` → ${c.copies.join(", ")}` : "")))) : null,
    s.hazards.length ? h("details", {}, h("summary", {}, `Filename warnings (${s.hazards.length})`),
      h("ul", {}, s.hazards.map((x) => h("li", {}, h("code", {}, x.original ?? x.path), ` — ${x.hint}`)))) : null,
    s.warnings.map((w) => banner("warn", `${w.cause}. ${w.fixes.join(" ")}`)),
  );
}

export function statusView(root: HTMLElement, st: StatusDto, guidance: OpenResult | null): void {
  const c = st.coord;
  const boot = st.boot;
  let error: string | null = null;
  const parts: (HTMLElement | null)[] = [];
  const label = bootLabel(boot);
  parts.push(h("h2", {}, label || "Status"));
  const up = st.update_available;
  if (up) {
    parts.push(banner("info", S.update.available(up.version), " ",
      up.download_url ? button(S.update.download, () => void api.openUpdate(), "small") : button(S.update.page, () => void api.openUpdate(), "small"),
      h("div", { class: "muted" }, S.update.howto)));
  }
  if (st.engine_error) parts.push(banner("error", st.engine_error));
  if (c?.progress && c.running) parts.push(progressBlock(c.progress));
  if (c?.quitting) parts.push(banner("info", "Finishing sync…"));
  if (guidance) parts.push(obsidianGuidance(guidance));

  if (boot.stage === "decision") {
    const s = boot.summary;
    parts.push(banner(outcomeTone(s.outcome) === "ok" ? "ok" : "error",
      h("strong", {}, outcomeLabel[s.outcome]), s.cause && !s.cause.cause.startsWith(outcomeLabel[s.outcome]) ? ` — ${s.cause.cause}` : ""));
    if (s.cause?.fixes.length) parts.push(h("ul", { class: "fixes" }, s.cause.fixes.map((f) => h("li", {}, f))));
    parts.push(h("div", { class: "row" },
      button("Retry", () => void api.prelaunchAction("retry"), "primary"),
      button("Open Obsidian anyway", () => void api.prelaunchAction("open_anyway").catch((e) => { error = errText(e); })),
      button("View log", () => { location.hash = `#/logs?file=${encodeURIComponent(s.log_file)}`; }),
      s.outcome === "NeedsResync" || s.outcome === "SafetyStop" ? button("Recover", () => { location.hash = "#/recovery"; }) : null));
  } else if (c) {
    parts.push(h("p", { class: "status-line" }, statusLine(c)));
    if (c.paused) parts.push(banner("error", `Automatic sync is paused: ${S.pause[c.paused]}. `, button("Open recovery", () => { location.hash = "#/recovery"; }, "small")));
    const last = c.last;
    if (last && !c.running) {
      parts.push(banner(outcomeTone(last.outcome), h("strong", {}, outcomeLabel[last.outcome]), last.cause && !last.cause.cause.startsWith(outcomeLabel[last.outcome]) ? ` — ${last.cause.cause}` : ""));
      if (needsRecovery(last.outcome) && !c.paused) parts.push(button("Open recovery", () => { location.hash = "#/recovery"; }, "small"));
      parts.push(runDetails(last));
    }
    if (c.final_retry_pending) parts.push(banner("warn", "Local changes are not yet uploaded; the sync is retried every interval."));
    parts.push(h("div", { class: "row" },
      button("Sync now", () => void api.syncNow().catch((e) => { error = errText(e); }), "primary", !!c.paused || !!c.running || !c.initialized),
      button("Open Obsidian", () => void api.openObsidian()),
      button("Hide", () => void api.hideWindow())));
  }
  if (error) parts.push(banner("error", error));
  clear(root, ...parts.filter((x): x is HTMLElement => !!x));
}
