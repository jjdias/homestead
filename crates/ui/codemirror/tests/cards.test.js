// A link's card (`cards.js`): which link the pointer is on, and what its
// card says.

import { test } from "node:test";
import assert from "node:assert/strict";
import { pageState } from "./view.js";
import { linkCardAt, cardFor } from "../cards.js";
import { knownNotes } from "../preview.js";

const notes = [{ title: "Mara Venn", tip: "Characters: A pilot.", folder: "Characters", start: "A *pilot*.\nWants\nThe sea, as [[Tobin|he]] said.", aliases: ["Mara"] }];

test("the card is for the link the pointer is on", () => {
  const state = pageState("Ask [[Mara Venn#Wants|her]] now", { caret: "¦" });
  const link = linkCardAt(state, 8);
  assert.deepEqual([link.from, link.to, link.title, link.heading], [4, 27, "Mara Venn", "Wants"]);
  assert.equal(linkCardAt(state, 1), null, "not on a link");
});

test("a link's card has its note's name, folder, other names, and start", () => {
  const state = pageState("Ask [[mara venn]]", { notes });
  const known = state.field(knownNotes);
  assert.deepEqual(cardFor(known, linkCardAt(state, 8)), {
    name: "Mara Venn",
    where: "Characters",
    aliases: ["Mara"],
    html: "<p>A <em>pilot</em>.</p><p>Wants</p><p>The sea, as he said.</p>",
  });
  assert.equal(cardFor(known, linkCardAt(pageState("[[Mara Venn#Wants]]"), 3)).name, "Mara Venn > Wants");
  assert.match(cardFor(known, linkCardAt(pageState("[[Nobody]]"), 3)).missing, /No note is called “Nobody” yet/);
});
