// Log viewer (tray-ui spec): runs and validations newest first, full redacted output.
import { api, errText } from "../api";
import { banner, button, clear, h } from "../dom";
import { duration, localDateTime, outcomeLabel, outcomeTone } from "../format";
import type { View } from "../main";
import type { RunSummary } from "../types";

export function logsView(root: HTMLElement, selectedFile: string | null): View {
  let runs: RunSummary[] = [];
  let selected = selectedFile;
  let text = "";
  let error: string | null = null;

  async function open(file: string) {
    selected = file;
    try {
      text = await api.readRunLog(file);
      error = null;
    } catch (e) {
      error = errText(e);
      text = "";
    }
    render();
  }

  function render() {
    const sel = runs.find((r) => r.log_file === selected);
    clear(root,
      h("div", { class: "page-head" }, h("div", { class: "grow" }, h("h1", {}, "Activity & logs"),
        h("p", { class: "muted" }, "Every sync, check and login of every vault, newest first. Secrets are removed from the output."))),
      h("div", { class: "row" }, button("Open log folder", () => void api.openLogDir()), button("Refresh", () => void load())),
      error ? banner("error", error) : null,
      h("div", { class: "logs" },
        h("ul", { class: "runs" }, runs.map((r) => h("li", { class: r.log_file === selected ? "selected" : "" },
          h("button", { class: `link tone-${outcomeTone(r.outcome)}`, onclick: () => void open(r.log_file) },
            `${localDateTime(r.started_at)} · ${r.kind} · ${outcomeLabel[r.outcome]} · ${duration(r.duration_ms)}`)))),
        h("div", { class: "log" },
          sel?.cause ? banner("error", `${sel.cause.cause}. ${sel.cause.fixes.join(" ")}`) : null,
          text ? h("pre", {}, text) : h("p", { class: "muted" }, "Select a run to see its full output."))));
  }

  async function load() {
    runs = await api.listRuns();
    render();
    if (selected) await open(selected);
  }
  void load();
  return {};
}
