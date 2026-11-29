// Recovery screen (tray-ui spec): only the actions relevant to the outcome.
import { api, errText } from "../api";
import { banner, button, clear, h } from "../dom";
import { needsRecovery, outcomeLabel } from "../format";
import { S } from "../strings";
import type { PreviewDto, StatusDto } from "../types";

export function recoveryView(root: HTMLElement, initial: StatusDto, refresh: () => Promise<StatusDto>): void {
  let st = initial;
  let preview: PreviewDto | null = null;
  let busy = false;
  let error: string | null = null;
  let result: string | null = null;

  async function act(f: () => Promise<void>) {
    busy = true;
    error = null;
    render();
    try {
      await f();
    } catch (e) {
      error = errText(e);
    } finally {
      busy = false;
      st = await refresh();
      render();
    }
  }

  function render() {
    const c = st.coord;
    const last = c?.last ?? null;
    const paused = c?.paused ?? null;
    const outcome = last?.outcome;
    const viewLog = last ? button("View log", () => { location.hash = `#/logs?file=${encodeURIComponent(last.log_file)}`; }) : null;
    const parts: (Node | null)[] = [h("h2", {}, "Recovery")];
    if ((!last || !needsRecovery(last.outcome)) && !paused) {
      parts.push(banner("ok", "Nothing needs attention. Automatic sync is running."));
      if (result) parts.push(banner("info", result));
      clear(root, ...parts.filter((x): x is Node => !!x));
      return;
    }
    if (last) parts.push(banner("error", h("strong", {}, outcomeLabel[last.outcome]), last.cause && !last.cause.cause.startsWith(outcomeLabel[last.outcome]) ? ` — ${last.cause.cause}` : ""));
    parts.push(h("p", {}, paused ? `Automatic sync is paused (${S.pause[paused]}).` : "Automatic sync continues and retries every interval."));
    if (last?.cause?.fixes.length) parts.push(h("ul", { class: "fixes" }, last.cause.fixes.map((f) => h("li", {}, f))));
    if (last?.cause?.excerpt) parts.push(h("pre", { class: "excerpt" }, last.cause.excerpt));

    const resyncFlow = () => {
      const p = preview && preview.summary.outcome === "Success" ? preview.preview : undefined;
      return [
        !preview ? button("Preview resync", () => act(async () => { preview = await api.previewResync(); }), "primary", busy) : null,
        p ? h("table", { class: "counts" },
          h("tr", {}, h("th", {}, "Upload to remote"), h("td", {}, String(p.uploads.copies))),
          h("tr", {}, h("th", {}, "Download to this computer"), h("td", {}, String(p.downloads.copies))),
          h("tr", {}, h("th", {}, "Already in sync"), h("td", {}, String(p.unchanged)))) : null,
        p?.both_sides_non_empty ? banner("warn", "Files that differ resolve to the newer copy.") : null,
        preview ? h("div", { class: "row" },
          button("Run resync", () => act(async () => {
            const s = await api.runResync();
            result = `${outcomeLabel[s.outcome]}${s.cause ? ` — ${s.cause.cause}` : ""}`;
            preview = null;
          }), "primary", busy || preview.summary.outcome !== "Success"),
          button("Cancel", () => { preview = null; render(); })) : null,
      ];
    };

    if (outcome === "NeedsResync" || paused === "needs_resync" || paused === "baseline_changed") {
      parts.push(h("div", { class: "row" }, viewLog), ...resyncFlow());
    } else if (outcome === "SafetyStop" || paused === "safety_stop") {
      const b = last?.blocked;
      if (b) parts.push(h("p", {}, `${b.count} of ${b.total} files would have been deleted on the ${b.side} side. Nothing was deleted.`));
      parts.push(h("div", { class: "row" }, viewLog), h("h3", {}, "Restore from remote (resync)"), ...resyncFlow(),
        h("h3", {}, "Confirm deletions"),
        h("p", {}, "Only if you really deleted these files: apply the deletions to the other side."),
        button("Confirm deletions…", () => {
          if (confirm(`Really delete ${b ? b.count : "these"} files on the other side? This cannot be undone by the launcher.`)) {
            void act(async () => {
              const s = await api.confirmDeletions();
              result = outcomeLabel[s.outcome];
            });
          }
        }, "danger", busy));
    } else if (outcome === "AuthError" || paused === "auth_error") {
      parts.push(h("div", { class: "row" },
        button("Log in again", () => act(async () => {
          const d = await api.listProfiles();
          const p = d.profiles.find((x) => x.id === d.bound);
          if (!p) throw new Error("No account is bound to the vault");
          if (p.kind === "drive_service_account") {
            location.hash = "#/settings";
            return;
          }
          await api.startOauth({ kind: p.kind, label: p.label, profile_id: p.id });
          result = "Logged in. Automatic sync resumes.";
        }), "primary", busy), viewLog));
    } else {
      parts.push(h("div", { class: "row" },
        outcome === "ConfigError" ? button("Open Settings", () => { location.hash = "#/settings"; }, "primary") : null,
        paused === "config_error" ? button("Preview resync", () => act(async () => { preview = await api.previewResync(); })) : null,
        viewLog));
      if (preview) parts.push(...resyncFlow());
    }
    if (result) parts.push(banner("info", result));
    if (error) parts.push(banner("error", error));
    clear(root, ...parts.filter((x): x is Node => !!x));
  }
  render();
}
