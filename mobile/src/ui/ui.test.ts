import { EditorSelection, EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import type { Item } from "../store/vaultstore";
import { apply, toHeading, toList, toTask, type Command } from "./editor";
import { size } from "./kit";
import { parseRoute, to } from "./nav";
import { children } from "./vault";

/** Run a toolbar command; `|` marks the cursor or both ends of the selection. */
function run(text: string, command: Exclude<Command, "undo" | "redo" | "indent" | "outdent">): string {
  const [a, b] = [text.indexOf("|"), text.lastIndexOf("|")];
  const doc = text.replaceAll("|", "");
  const s = apply(EditorState.create({ doc, selection: EditorSelection.range(a, b > a ? b - 1 : a) }), command).state;
  const { from, to: end } = s.selection.main;
  const t = s.doc.toString();
  return from === end ? `${t.slice(0, from)}|${t.slice(from)}` : `${t.slice(0, from)}|${t.slice(from, end)}|${t.slice(end)}`;
}

describe("editor toolbar", () => {
  it("adds a task and keeps the cursor in the text", () => {
    expect(run("|", "task")).toBe("- [ ] |");
    expect(run("buy milk|", "task")).toBe("- [ ] buy milk|");
    expect(run("\t- item|", "task")).toBe("\t- [ ] item|");
  });
  it("changes every selected line only", () => {
    expect(run("a\n|b\nc|\nd", "list")).toBe("a\n|- b\n- c|\nd");
  });
  it("turns markers on and off", () => {
    expect([toTask("- [x] a"), toTask("1. a"), toList("- a"), toList("- [ ] a"), toList("a")]).toEqual(["a", "- [ ] a", "a", "- a", "- a"]);
    expect(["a", "# a", "## a", "### a"].map(toHeading)).toEqual(["# a", "## a", "### a", "a"]);
  });
  it("wraps the selection, and unwraps it", () => {
    expect(run("a |b| c", "bold")).toBe("a **|b|** c");
    expect(run("a **|b|** c", "bold")).toBe("a |b| c");
    expect(run("|", "link")).toBe("[[|]]");
  });
});

describe("addresses", () => {
  it("come back as they were, whatever the name", () => {
    for (const key of ["a b/c&d=1?.md", "100%/#tag è.md", "x+y.md"]) {
      expect(parseRoute(to.note("v1", key, "Été & co"))).toEqual({ name: "note", vault: "v1", key, anchor: "Été & co" });
      expect(parseRoute(to.vault("v1", key))).toEqual({ name: "vault", vault: "v1", folder: key });
    }
    expect(parseRoute("#/nonsense/x")).toEqual({ name: "home" });
  });
});

it("lists a folder: folders first, also those known only from their files", () => {
  const i = (path: string, kind: Item["kind"] = "note"): Item => ({ key: path.toLowerCase(), path, kind, size: 0, modified: 0, ready: true, pending: false, hash: "" });
  const all = [i("Plan.md"), i("Work/Clients/A.md"), i("Work/Plan.md"), i("Work", "folder"), i("Workshop/B.md")];
  expect(children(all, "work").map((x) => x.path)).toEqual(["Work/Clients", "Work/Plan.md"]);
  expect(children(all, "").map((x) => x.path)).toEqual(["Work", "Workshop", "Plan.md"]);
});

it("writes sizes", () => {
  expect([12, 1500, 999_600, 12_340_000, 2.5e9].map(size)).toEqual(["12 bytes", "1.5 kB", "1.0 MB", "12 MB", "2.5 GB"]);
});
