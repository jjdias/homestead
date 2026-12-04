// Embeds on the page: a line that holds only `![[Note]]` or
// `![[Note#Heading]]` shows that note's text, or the part of it under the
// heading, read-only, under the note's name, which opens it. Away from the
// caret the text takes the line's place; at the caret the line's Markdown
// shows, with the text under it; in Source mode only the Markdown shows. The
// program sends the text with the known notes, for the notes the open text
// embeds (`embeds`, by the heading in lowercase, "" for the whole note).

import { StateField } from "@codemirror/state";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";
import { knownNotes, sourceMode, wikiParts } from "./preview.js";

const EMBED_LINE = /^\s*!\[\[([^[\]\n]+)\]\]\s*$/;

// The embed lines of the text: where each line is, and its link's parts.
export function embedLines(state) {
  const found = [];
  for (let number = 1; number <= state.doc.lines; number++) {
    const line = state.doc.line(number);
    if (!line.text.includes("![[")) continue;
    const match = EMBED_LINE.exec(line.text);
    if (!match) continue;
    const parts = wikiParts(match[1]);
    if (!parts.title) continue;
    found.push({ from: line.from, to: line.to, ...parts });
  }
  return found;
}

// What an embed shows: the text, or why there is none.
export function embedded(notes, { title, heading }) {
  const note = notes.get(title.toLowerCase());
  if (note === undefined) return { missing: `No note is called “${title}” yet` };
  const texts = note.embeds || {};
  const text = texts[heading.toLowerCase()];
  if (text === undefined) {
    return { missing: heading ? `“${note.title}” has no heading “${heading}”` : `“${note.title}” is open here` };
  }
  return { text };
}

const escape = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

// A line of Markdown as the reader sees it: its emphasis drawn, its links
// and notes read as their words, its review marks taken out.
export function inlineHtml(text) {
  return escape(
    text
      .replace(/\{>>[\s\S]*?<<\}/g, "")
      .replace(/\{==([\s\S]*?)==\}/g, "$1")
      .replace(/\{\.[a-z]+\}/g, "")
      .replace(/\[\^[^\]]+\]/g, "")
      .replace(/!?\[\[([^[\]\n]+)\]\]/g, (_, inside) => wikiParts(inside).words)
      .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1"),
  )
    .replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>")
    .replace(/\*(.+?)\*/g, "<em>$1</em>")
    .replace(/==(.+?)==/g, "<mark>$1</mark>")
    .replace(/~~(.+?)~~/g, "<s>$1</s>")
    .replace(/&lt;u&gt;(.+?)&lt;\/u&gt;/g, "<u>$1</u>")
    .replace(/\\(.)/g, "$1");
}

const LIST_ITEM = /^\s*(?:[-*+]|\d+[.)])\s+(?:\[([ xX])\]\s+)?(.*)$/;

// The text an embed shows, as HTML: its headings, paragraphs, quotes, and
// lists, each drawn plainly.
export function embedHtml(markdown) {
  const out = [];
  for (const block of String(markdown).split(/\n\s*\n/)) {
    const lines = block.split("\n").filter((line) => line.trim());
    if (!lines.length) continue;
    const heading = /^(#{1,6})\s+(.*?)[\s#]*$/.exec(lines[0]);
    if (heading && lines.length === 1) {
      out.push(`<h${heading[1].length}>${inlineHtml(heading[2])}</h${heading[1].length}>`);
    } else if (lines.every((line) => LIST_ITEM.test(line))) {
      const tag = /^\s*\d/.test(lines[0]) ? "ol" : "ul";
      const items = lines.map((line) => {
        const [, task, text] = LIST_ITEM.exec(line);
        const box = task === undefined ? "" : task === " " ? "☐ " : "☑ ";
        return `<li>${box}${inlineHtml(text)}</li>`;
      });
      out.push(`<${tag}>${items.join("")}</${tag}>`);
    } else if (lines.every((line) => /^\s*>/.test(line))) {
      out.push(`<blockquote>${inlineHtml(lines.map((line) => line.replace(/^\s*>\s?/, "")).join(" "))}</blockquote>`);
    } else {
      out.push(`<p>${inlineHtml(lines.join(" "))}</p>`);
    }
  }
  return out.join("");
}

class EmbedWidget extends WidgetType {
  constructor(target, words, text, missing) {
    super();
    this.target = target;
    this.words = words;
    this.text = text;
    this.missing = missing;
  }
  eq(other) {
    return other.target === this.target && other.words === this.words && other.text === this.text && other.missing === this.missing;
  }
  toDOM() {
    const frame = document.createElement("div");
    frame.className = this.missing ? "cm-embed cm-embed-missing" : "cm-embed";
    const name = document.createElement("div");
    name.className = this.missing ? "cm-embed-name ws-wikilink ws-wikilink-missing" : "cm-embed-name ws-wikilink";
    name.textContent = this.words;
    name.setAttribute("data-note", this.target);
    name.title = this.missing || "Open it to edit";
    frame.appendChild(name);
    const body = document.createElement("div");
    body.className = "cm-embed-body";
    if (this.missing) body.textContent = this.missing;
    else body.innerHTML = embedHtml(this.text) || "<p class=\"cm-embed-empty\">Nothing here yet.</p>";
    frame.appendChild(body);
    return frame;
  }
  ignoreEvent() {
    return false;
  }
}

function decorations(state) {
  if (state.facet(sourceMode)) return Decoration.none;
  const notes = state.field(knownNotes, false) || new Map();
  const atCaret = (from, to) => state.selection.ranges.some((range) => range.from <= to && range.to >= from);
  const ranges = embedLines(state).map((line) => {
    const { text, missing } = embedded(notes, line);
    const widget = new EmbedWidget(line.target, line.words, text || "", missing || "");
    return atCaret(line.from, line.to)
      ? Decoration.widget({ widget, block: true, side: 1 }).range(line.to)
      : Decoration.replace({ widget, block: true }).range(line.from, line.to);
  });
  return Decoration.set(ranges, true);
}

// The embeds as the page draws them: a field, as they span the page's width.
export const embeds = StateField.define({
  create: decorations,
  update(drawn, tr) {
    const changed =
      tr.docChanged ||
      tr.selection ||
      tr.startState.facet(sourceMode) !== tr.state.facet(sourceMode) ||
      tr.startState.field(knownNotes, false) !== tr.state.field(knownNotes, false);
    return changed ? decorations(tr.state) : drawn;
  },
  provide: (field) => EditorView.decorations.from(field),
});
