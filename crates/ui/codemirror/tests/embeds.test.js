// Embeds on the page (`embeds.js`): which lines embed a note, what they
// show of it, and how the page draws them: in their place away from the
// caret, under their line at it, and not at all in Source mode.

import { test } from "node:test";
import assert from "node:assert/strict";
import { pageState } from "./view.js";
import { embedLines, embeds, embedHtml } from "../embeds.js";

const notes = [
  { title: "The Song", tip: "Research.", embeds: { "": "Low water.\n\n## Verse\n\n*Slow* water.", verse: "*Slow* water." } },
  { title: "Mara", tip: "Characters." },
];

// What the page draws for each embed: its name, its text or why it has
// none, and whether it takes its line's place or comes under it.
function drawn(text, options = {}) {
  const state = pageState(text, { notes, ...options, extensions: [embeds] });
  const out = [];
  state.field(embeds).between(0, state.doc.length, (from, to, decoration) => {
    const widget = decoration.spec.widget;
    out.push({ target: widget.target, words: widget.words, text: widget.text || widget.missing, place: from < to ? "instead" : "under" });
  });
  return out;
}

test("a line of only ![[Note]] or ![[Note#Heading]] is an embed", () => {
  const lines = (text) => embedLines(pageState(text)).map(({ title, heading }) => [title, heading]);
  assert.deepEqual(lines("One.\n\n![[The Song]]\n\n  ![[the song # Verse]] \n\nTwo."), [["The Song", ""], ["the song", "Verse"]]);
  assert.deepEqual(lines("See ![[The Song]] here\n\n[[The Song]]\n\n![[]]"), [], "in a sentence, a link, or empty");
});

test("an embed shows its note's text in its place, under its line at the caret, and not in Source mode", () => {
  assert.deepEqual(drawn("She sang:\n\n![[the song#verse]]\n\nEnd.|"), [{ target: "the song#verse", words: "the song > verse", text: "*Slow* water.", place: "instead" }]);
  assert.equal(drawn("![[The S|ong]]")[0].place, "under", "at the caret, its Markdown shows");
  assert.deepEqual(drawn("![[The Song]]\n\n|", { source: true }), []);
});

test("an embed of no note, or of a heading the note has not, says so", () => {
  assert.equal(drawn("![[Nobody]]\n\n|")[0].text, "No note is called “Nobody” yet");
  assert.equal(drawn("![[The Song#Chorus]]\n\n|")[0].text, "“The Song” has no heading “Chorus”");
  assert.equal(drawn("![[Mara]]\n\n|")[0].text, "“Mara” is open here", "a note that is not sent, as the open one is not");
});

test("an embed's text is drawn as the reader sees it", () => {
  assert.equal(
    embedHtml("## Verse\n\n*Slow* **water** <b>, as [[Mara|she]] sang{>>Question: why?<<}.\n\n- [ ] one\n- two\n\n> Said."),
    "<h2>Verse</h2><p><em>Slow</em> <strong>water</strong> &lt;b&gt;, as she sang.</p><ul><li>☐ one</li><li>two</li></ul><blockquote>Said.</blockquote>",
  );
});
