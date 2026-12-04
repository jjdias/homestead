// Pictures on the page (`pictures.js`): which lines are pictures, and how
// the page shows them: in their place away from the caret, under their line
// at it, and not at all in Source mode.

import { test } from "node:test";
import assert from "node:assert/strict";
import { pageState, standIn, withSelection } from "./view.js";
import { pictureLines, pictures, pictureBase, projectPath, insertPicture } from "../pictures.js";

// The address of the open item's folder: its pictures' paths are
// relative to its file, as every link is.
const BASE = "wsimage://pictures/notes/";

// What the page draws for each picture: its address, its words, and
// whether it takes its line's place or comes under it.
function drawn(text, options = {}) {
  const state = pageState(text, { ...options, extensions: [pictures, pictureBase.of(BASE)] });
  const out = [];
  state.field(pictures).between(0, state.doc.length, (from, to, decoration) => {
    const widget = decoration.spec.widget;
    out.push({ src: widget.src, alt: widget.alt, place: from < to ? "instead" : "under" });
  });
  return out;
}

test("a line of only ![words](path) inside the project is a picture", () => {
  const lines = (text) => pictureLines(pageState(text)).map(({ src, alt }) => [src, alt]);
  assert.deepEqual(lines("One.\n\n![The quay](attachments/n1/quay.png)\n\nTwo."), [["attachments/n1/quay.png", "The quay"]]);
  assert.deepEqual(lines("![](<attachments/my pic.png>)"), [["attachments/my pic.png", ""]], "a path in angle brackets");
  assert.deepEqual(lines("![a \\] b](x.png)"), [["x.png", "a ] b"]], "escaped words");
  assert.deepEqual(lines("![web](https://example.com/a.png)"), [], "from the web");
  assert.deepEqual(lines("![up](../attachments/a.png)"), [["../attachments/a.png", "up"]], "one step up is the project folder");
  assert.deepEqual(lines("![out](../../a.png)"), [], "out of the project");
  assert.deepEqual(lines("See ![q](q.png) here"), [], "in a sentence");
});

test("a picture's path is checked as the program checks it", () => {
  assert.equal(projectPath("attachments/a.png"), "attachments/a.png");
  assert.equal(projectPath("../attachments/a.png"), "../attachments/a.png");
  for (const outside of ["", "/etc/a.png", "C:/a.png", "../../a.png", "a/../b.png", "http://x/a.png", "a<b>.png"]) {
    assert.equal(projectPath(outside), null, outside);
  }
});

test("a picture takes its line's place, comes under it at the caret, and is not drawn in Source mode", () => {
  const text = "One.\n\n![The quay](<../attachments/the quay.png>)\n\nTwo.";
  assert.deepEqual(drawn(text.replace("Two.", "Two.|")), [{ src: "wsimage://pictures/attachments/the%20quay.png", alt: "The quay", place: "instead" }]);
  assert.equal(drawn("![Beside](beside.png)")[0].src, "wsimage://pictures/notes/beside.png", "beside its file");
  assert.deepEqual(drawn(text.replace("The quay", "The q|uay"))[0].place, "under", "at the caret, its Markdown shows");
  assert.deepEqual(drawn(text.replace("Two.", "Two.|"), { source: true }), []);
});

test("a dropped picture goes on a line of its own, after the line it was dropped on", () => {
  const put = (text, at) => {
    const view = standIn(pageState(text));
    insertPicture(view, at, "![quay](../attachments/q.png)");
    return withSelection(view.state);
  };
  assert.equal(put("One two.\n\nThree.", 3), "One two.\n\n![quay](../attachments/q.png)|\n\nThree.", "after the paragraph it was dropped in");
  assert.equal(put("One.\n\n\n\nTwo.", 6), "One.\n\n![quay](../attachments/q.png)|\n\nTwo.", "on an empty line, in its place");
  assert.equal(put("", 0), "![quay](../attachments/q.png)|");
  assert.equal(put("Last line", 99), "Last line\n\n![quay](../attachments/q.png)|", "past the end, at the end");
});
