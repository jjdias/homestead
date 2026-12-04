// Fading by kind (`places.js`): the dialogue, between double quotes, or the
// narration around it, stays at full strength.

import { test } from "node:test";
import assert from "node:assert/strict";
import { pageState } from "./view.js";
import { dialogueRanges, narrationRanges } from "../places.js";

function pieces(text, ranges) {
  const state = pageState(text, { caret: "\u0000" });
  return ranges(state).map((range) => state.doc.sliceString(range.from, range.to));
}

test("dialogue is between straight or curly double quotes", () => {
  assert.deepEqual(pieces(`"Go," she said. “Now.”`, dialogueRanges), [`"Go,"`, "“Now.”"]);
});

test("a quote over a line break in one paragraph is one piece", () => {
  assert.deepEqual(pieces("“Come back\nbefore dark,” he said.", dialogueRanges), ["“Come back\nbefore dark,”"]);
});

test("a quote left open runs to the end of its paragraph, and no further", () => {
  assert.deepEqual(pieces("“I never meant it. Not once.\n\nShe left.", dialogueRanges), ["“I never meant it. Not once."]);
  assert.deepEqual(pieces("“I never meant it.\n\nShe left.", narrationRanges), ["She left."]);
});

test("the narration is the rest of each paragraph, without its edge spaces", () => {
  assert.deepEqual(pieces(`"Go," she said. "Now."\n\nThe door shut.`, narrationRanges), ["she said.", "The door shut."]);
});

test("code is neither dialogue nor narration", () => {
  assert.deepEqual(pieces('```\nsay "hi"\n```', dialogueRanges), []);
  assert.deepEqual(pieces('```\nsay "hi"\n```', narrationRanges), []);
});
