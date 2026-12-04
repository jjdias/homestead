// Review marks (`review.js`): filler words and phrases, words written again
// close by, and -ly adverbs, found in the text and not in its marks.

import { test } from "node:test";
import assert from "node:assert/strict";
import { pageState } from "./view.js";
import { reviewMarks, reviewWords, setReviewWords } from "../review.js";

const REVIEW = {
  on: true,
  filler: ["just", "very", "began to", "in order to", "a bit"],
  small: ["a", "the", "and", "to", "she", "was", "in", "of"],
  notAdverbs: ["only", "early", "family"],
  span: 5,
};

// Each mark as `kind:text`, in order.
function marked(text, review = REVIEW) {
  const state = pageState(text);
  return reviewMarks(state, review).map((mark) => `${mark.kind}:${state.doc.sliceString(mark.from, mark.to)}`);
}

test("nothing is marked while the switch is off", () => {
  assert.deepEqual(marked("She just ran, very quickly.", { ...REVIEW, on: false }), []);
});

test("filler words and phrases are marked, a phrase whole", () => {
  assert.deepEqual(marked("She Just began to run, in order to hide."), ["filler:Just", "filler:began to", "filler:in order to"]);
  assert.deepEqual(marked("A bit of rain."), ["filler:A bit"]);
});

test("a phrase split by more than spaces is not one", () => {
  assert.deepEqual(marked("She began, to her surprise, to run."), []);
  assert.deepEqual(marked("She began\nto run."), ["filler:began\nto"], "a line break is a space");
});

test("a word written again close by is marked twice, a far one not", () => {
  assert.deepEqual(marked("The harbor was dark. Harbor lights."), ["repeat:harbor", "repeat:Harbor"]);
  assert.deepEqual(marked("Harbor one two three four five six harbor."), [], "seven words apart is past the span of five");
});

test("small words and numbers are never repeats", () => {
  assert.deepEqual(marked("The dog and the cat and the 3 or 3."), []);
});

test("adverbs ending in -ly are marked, the words that only look like them not", () => {
  assert.deepEqual(marked("She slowly turned, only early, with family, fly ugly."), ["adverb:slowly"]);
});

test("a word gets one mark: filler before repeat before adverb", () => {
  assert.deepEqual(marked("Very cold, very cold."), ["filler:Very", "repeat:cold", "filler:very", "repeat:cold"]);
  assert.deepEqual(marked("Slowly, slowly."), ["repeat:Slowly", "repeat:slowly"]);
});

test("words in Markdown marks, addresses, and note text are not marked", () => {
  assert.deepEqual(marked("See [the harbor](https://just.example/very) and {==x==}{>>just very<<}."), []);
  assert.deepEqual(marked("**Just** in *time*."), ["filler:Just"]);
});

test("the reason is on each mark", () => {
  const state = pageState("Just now, quietly.");
  const why = reviewMarks(state, REVIEW).map((mark) => mark.why);
  assert.deepEqual(why, ["“just”: a filler word", "“quietly”: an adverb"]);
});

test("the program's lists reach the page's state, the switch with them", () => {
  let state = pageState("Just.", { extensions: [reviewWords] });
  assert.equal(state.field(reviewWords).on, false);
  state = state.update({ effects: setReviewWords.of(REVIEW) }).state;
  assert.equal(reviewMarks(state, state.field(reviewWords)).length, 1);
});
