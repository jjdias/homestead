// A link's card: resting the pointer on a `[[link]]` shows a card above it
// with the note's name, where it is, its other names, and the start of its
// text, in place of a one-line tip; for a title no note has, that it has
// none yet. The program sends each note's folder and start with the known
// notes.

import { hoverTooltip } from "@codemirror/view";
import { syntaxTree } from "@codemirror/language";
import { knownNotes, wikiParts } from "./preview.js";
import { embedHtml } from "./embeds.js";

// The link at `pos`, on the side the pointer is: where it is, and its parts.
export function linkCardAt(state, pos, side = 1) {
  for (let node = syntaxTree(state).resolveInner(pos, side < 0 ? -1 : 1); node; node = node.parent) {
    if (node.name === "WikiLink") return { from: node.from, to: node.to, ...wikiParts(state.sliceDoc(node.from + 2, node.to - 2)) };
  }
  return null;
}

// What a link's card says: its name, where the note is, its other names,
// and the start of its text as HTML; or that no note has the title.
export function cardFor(notes, link) {
  const note = notes.get(link.title.toLowerCase());
  if (note === undefined) return { name: link.title, missing: `No note is called “${link.title}” yet. Make one under Notes, or check the spelling.` };
  const start = String(note.start || "")
    .split("\n")
    .join("\n\n");
  return {
    name: link.heading ? `${note.title} > ${link.heading}` : note.title,
    where: note.folder || "",
    aliases: note.aliases || [],
    html: embedHtml(start),
  };
}

function cardElement(card) {
  const dom = document.createElement("div");
  dom.className = card.missing ? "ws-card ws-card-missing" : "ws-card";
  const name = document.createElement("div");
  name.className = "ws-card-name";
  name.textContent = card.name;
  dom.appendChild(name);
  const about = [card.where, ...(card.aliases || []).map((alias) => `also “${alias}”`)].filter(Boolean).join(" · ");
  if (about) {
    const line = document.createElement("div");
    line.className = "ws-card-where";
    line.textContent = about;
    dom.appendChild(line);
  }
  const body = document.createElement("div");
  body.className = "ws-card-body";
  if (card.missing) body.textContent = card.missing;
  else body.innerHTML = card.html || "<p class=\"ws-card-empty\">Nothing written yet.</p>";
  dom.appendChild(body);
  return dom;
}

// The cards, shown when the pointer rests on a link.
export const linkCards = hoverTooltip(
  (view, pos, side) => {
    const link = linkCardAt(view.state, pos, side);
    if (!link) return null;
    const card = cardFor(view.state.field(knownNotes, false) || new Map(), link);
    return { pos: link.from, end: link.to, above: true, create: () => ({ dom: cardElement(card) }) };
  },
  { hoverTime: 350 },
);
