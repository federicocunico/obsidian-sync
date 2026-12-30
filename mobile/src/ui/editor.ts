// The Markdown editor (design D7): CodeMirror on the note's source. Loaded only when needed.
import { defaultKeymap, history, historyKeymap, indentLess, indentMore, redo, undo } from "@codemirror/commands";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { HighlightStyle, indentUnit, syntaxHighlighting } from "@codemirror/language";
import { EditorSelection, EditorState, Transaction, type ChangeSpec } from "@codemirror/state";
import { EditorView, keymap, placeholder } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";
import type { MarkdownConfig } from "@lezer/markdown";
import type { IconName } from "./kit";

const style = HighlightStyle.define([
  { tag: t.heading1, class: "md-h1" },
  { tag: t.heading2, class: "md-h2" },
  { tag: [t.heading3, t.heading4, t.heading5, t.heading6], class: "md-h3" },
  { tag: t.strong, class: "md-strong" },
  { tag: t.emphasis, class: "md-em" },
  { tag: t.strikethrough, class: "md-strike" },
  { tag: [t.link, t.url], class: "md-link" },
  { tag: t.monospace, class: "md-code" },
  { tag: t.quote, class: "md-quote" },
  { tag: [t.processingInstruction, t.contentSeparator, t.meta], class: "md-mark" },
]);

/** The properties at the top of a note. Without this, their last line would look like a heading. */
const properties: MarkdownConfig = {
  defineNodes: [{ name: "Properties", block: true, style: t.meta }],
  parseBlock: [{
    name: "Properties",
    before: "HorizontalRule",
    parse(cx, line) {
      if (cx.lineStart !== 0 || !/^---\s*$/.test(line.text)) return false;
      for (let n = 0; ; n++) {
        if (n > 500 || !cx.nextLine()) break;
        if (/^(---|\.\.\.)\s*$/.test(line.text)) {
          cx.nextLine();
          break;
        }
      }
      cx.addElement(cx.elt("Properties", 0, cx.prevLineEnd()));
      return true;
    },
  }],
};

export interface Editor {
  el: HTMLElement;
  text(): string;
  /** Replace the text with a newer version, keeping the cursor near its place. */
  set(text: string): void;
  focus(): void;
  destroy(): void;
  run(command: Command): void;
}

export type Command = "undo" | "redo" | "heading" | "bold" | "italic" | "list" | "task" | "link" | "indent" | "outdent";

export const TOOLBAR: { command: Command; label: string; icon: IconName }[] = [
  { command: "task", label: "Task", icon: "task" },
  { command: "list", label: "List", icon: "list" },
  { command: "heading", label: "Heading", icon: "heading" },
  { command: "bold", label: "Bold", icon: "bold" },
  { command: "italic", label: "Italic", icon: "italic" },
  { command: "link", label: "Link to a note", icon: "link" },
  { command: "outdent", label: "Less indentation", icon: "outdent" },
  { command: "indent", label: "More indentation", icon: "indent" },
  { command: "undo", label: "Undo", icon: "undo" },
  { command: "redo", label: "Redo", icon: "redo" },
];

/** Change every selected line with `change`, which gets a line without its indentation. */
function lines(state: EditorState, change: (rest: string, indent: string) => string): Transaction {
  const changes: ChangeSpec[] = [];
  const seen = new Set<number>();
  for (const r of state.selection.ranges) {
    for (let pos = r.from; pos <= r.to; ) {
      const line = state.doc.lineAt(pos);
      if (!seen.has(line.number)) {
        seen.add(line.number);
        const indent = line.text.match(/^\s*/)![0];
        const next = change(line.text.slice(indent.length), indent);
        if (next !== line.text.slice(indent.length)) changes.push({ from: line.from + indent.length, to: line.to, insert: next });
      }
      pos = line.to + 1;
    }
  }
  const set = state.changes(changes);
  // The cursor stays after what was added in front of it.
  return state.update({ changes: set, selection: state.selection.map(set, 1), userEvent: "input" });
}

const MARKER = /^(?:[-*+]|\d+[.)])\s+(?:\[.\]\s+)?/;

export const toTask = (l: string): string => {
  const m = l.match(/^((?:[-*+]|\d+[.)])\s+)\[.\]\s+/);
  return m ? l.slice(m[0].length) : `- [ ] ${l.replace(MARKER, "")}`;
};
export const toList = (l: string): string => (/^[-*+]\s+(?!\[.\]\s)/.test(l) ? l.replace(MARKER, "") : `- ${l.replace(MARKER, "")}`);
/** None, then level 1 to 3, then none again. */
export const toHeading = (l: string): string => {
  const level = l.match(/^(#{1,6})\s/)?.[1].length ?? 0;
  const text = l.replace(/^#{1,6}\s+/, "");
  return level >= 3 ? text : `${"#".repeat(level + 1)} ${text}`;
};

function wrap(state: EditorState, before: string, after = before): Transaction {
  return state.update(
    state.changeByRange((r) => {
      const inside = state.sliceDoc(r.from - before.length, r.from) === before && state.sliceDoc(r.to, r.to + after.length) === after;
      if (inside) {
        return {
          changes: [{ from: r.from - before.length, to: r.from }, { from: r.to, to: r.to + after.length }],
          range: EditorSelection.range(r.from - before.length, r.to - before.length),
        };
      }
      return {
        changes: [{ from: r.from, insert: before }, { from: r.to, insert: after }],
        range: EditorSelection.range(r.from + before.length, r.to + before.length),
      };
    }),
    { userEvent: "input", scrollIntoView: true },
  );
}

export function apply(state: EditorState, command: Exclude<Command, "undo" | "redo" | "indent" | "outdent">): Transaction {
  switch (command) {
    case "task": return lines(state, toTask);
    case "list": return lines(state, toList);
    case "heading": return lines(state, toHeading);
    case "bold": return wrap(state, "**");
    case "italic": return wrap(state, "*");
    case "link": return wrap(state, "[[", "]]");
  }
}

export function createEditor(text: string, onChange: () => void): Editor {
  const view = new EditorView({
    state: EditorState.create({
      doc: text,
      extensions: [
        history(),
        keymap.of([...defaultKeymap, ...historyKeymap]),
        markdown({ base: markdownLanguage, extensions: [properties] }),
        syntaxHighlighting(style),
        indentUnit.of("\t"),
        EditorState.tabSize.of(4),
        EditorView.lineWrapping,
        placeholder("Write here"),
        EditorView.contentAttributes.of({ autocapitalize: "sentences", autocorrect: "on", spellcheck: "true", "aria-label": "Note text" }),
        EditorView.updateListener.of((u) => {
          if (u.docChanged && !u.transactions.some((x) => x.annotation(Transaction.remote))) onChange();
        }),
      ],
    }),
  });
  return {
    el: view.dom,
    text: () => view.state.doc.toString(),
    set(next) {
      const old = view.state.doc.toString();
      let from = 0;
      while (from < old.length && from < next.length && old[from] === next[from]) from++;
      let end = 0;
      while (end < old.length - from && end < next.length - from && old[old.length - 1 - end] === next[next.length - 1 - end]) end++;
      view.dispatch({ changes: { from, to: old.length - end, insert: next.slice(from, next.length - end) }, annotations: [Transaction.remote.of(true), Transaction.addToHistory.of(false)] });
    },
    focus: () => view.focus(),
    destroy: () => view.destroy(),
    run(c) {
      if (c === "undo") undo(view);
      else if (c === "redo") redo(view);
      else if (c === "indent") indentMore(view);
      else if (c === "outdent") indentLess(view);
      else view.dispatch(apply(view.state, c));
      view.focus();
    },
  };
}
