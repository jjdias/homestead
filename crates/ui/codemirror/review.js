// Review marks, for revising: filler words and phrases, a word written
// again close by, and adverbs ending in -ly. The program sends the lists
// (`crates/project/src/review.rs`) and whether the switch is on; the page
// finds them in the text and underlines them, with the reason on hover. Not
// in Markdown marks, addresses, or a note's text, as with spelling. Nothing
// changes the text.

import { StateEffect, StateField } from "@codemirror/state";
import { Decoration, ViewPlugin } from "@codemirror/view";
import { isText, WORD } from "./places.js";

const OFF = { on: false, filler: [], small: [], notAdverbs: [], span: 30 };

export const setReviewWords = StateEffect.define();
export const reviewWords = StateField.define({
  create: () => OFF,
  update(review, tr) {
    for (const effect of tr.effects) if (effect.is(setReviewWords)) return { ...OFF, ...effect.value };
    return review;
  },
});

// Each word written as text, in order, lowercase, with where it is.
function wordsOf(state) {
  const words = [];
  for (let n = 1; n <= state.doc.lines; n++) {
    const line = state.doc.line(n);
    WORD.lastIndex = 0;
    let match;
    while ((match = WORD.exec(line.text))) {
      const from = line.from + match.index;
      if (isText(state, from)) {
        words.push({ from, to: from + match[0].length, word: match[0].toLowerCase().replace(/’/g, "'") });
      }
    }
  }
  return words;
}

// What `review` marks in the text: `{ from, to, kind, why }`, in order,
// one to a word. A filler phrase is marked whole when its words follow one
// another with only spaces between. A word marked as filler is not also
// marked as repeated, nor one marked as repeated as an adverb.
export function reviewMarks(state, review) {
  if (!review || !review.on) return [];
  const words = wordsOf(state);
  const marks = [];
  const taken = new Array(words.length).fill(false);
  const small = new Set(review.small);
  const notAdverbs = new Set(review.notAdverbs);
  const phrases = review.filler
    .map((phrase) => phrase.split(" ").filter(Boolean))
    .filter((parts) => parts.length)
    .sort((a, b) => b.length - a.length);
  const together = (a, b) => state.doc.sliceString(a.to, b.from).trim() === "";

  words.forEach((first, index) => {
    if (taken[index]) return;
    for (const parts of phrases) {
      const run = words.slice(index, index + parts.length);
      if (run.length < parts.length) continue;
      if (!parts.every((part, at) => run[at].word === part && (at === 0 || together(run[at - 1], run[at])))) continue;
      const text = parts.join(" ");
      marks.push({ from: first.from, to: run[run.length - 1].to, kind: "filler", why: `“${text}”: a filler ${parts.length > 1 ? "phrase" : "word"}` });
      for (let at = index; at < index + parts.length; at++) taken[at] = true;
      return;
    }
  });

  const last = new Map();
  words.forEach((item, index) => {
    if (small.has(item.word) || /^\p{N}+$/u.test(item.word)) return;
    const before = last.get(item.word);
    last.set(item.word, index);
    if (before === undefined || index - before > review.span) return;
    for (const at of [before, index]) {
      if (taken[at]) continue;
      taken[at] = true;
      marks.push({ from: words[at].from, to: words[at].to, kind: "repeat", why: `“${item.word}”, again within ${review.span} words` });
    }
  });

  words.forEach((item, index) => {
    if (taken[index] || item.word.length < 5 || !item.word.endsWith("ly") || notAdverbs.has(item.word)) return;
    marks.push({ from: item.from, to: item.to, kind: "adverb", why: `“${item.word}”: an adverb` });
  });

  return marks.sort((a, b) => a.from - b.from);
}

const reviewPlugin = ViewPlugin.fromClass(
  class {
    constructor(view) {
      this.decorations = this.build(view.state);
    }
    update(update) {
      if (update.docChanged || update.startState.field(reviewWords) !== update.state.field(reviewWords)) {
        this.decorations = this.build(update.state);
      }
    }
    build(state) {
      const marks = reviewMarks(state, state.field(reviewWords)).map((mark) =>
        Decoration.mark({ class: `ws-review ws-review-${mark.kind}`, attributes: { title: mark.why } }).range(mark.from, mark.to)
      );
      return Decoration.set(marks, true);
    }
  },
  { decorations: (plugin) => plugin.decorations }
);

export const reviewing = [reviewWords, reviewPlugin];

export function setReview(view, review) {
  view.dispatch({ effects: setReviewWords.of(review || OFF) });
  return true;
}
