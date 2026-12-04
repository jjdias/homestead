// Pictures on the page: a line that holds only `![words](path)`, whose path
// stays in the project, shows its picture. Away from the caret the picture
// takes the line's place; at the caret the line's Markdown shows, with the
// picture under it; in Source mode only the Markdown shows. The pictures
// come from the program's own scheme, which serves the open project's
// pictures and nothing else.

import { Facet, StateField } from "@codemirror/state";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";
import { sourceMode } from "./preview.js";

// Where the page asks for a picture: the program's scheme and the open
// item's folder, given at mount, which a path is resolved against.
export const pictureBase = Facet.define({ combine: (values) => values[values.length - 1] || "" });

// A picture's path when it stays in the project folder, as the program
// checks it (`project_path`): relative to its item's file, one folder
// down, so one leading `../` reaches the project folder and no other
// `..` is allowed; no scheme, no root or drive, no `<` or `>`. Anything
// else is null.
export function projectPath(src) {
  const path = String(src).trim();
  const inside = path.replace(/^\.\.[/\\]/, "");
  const outside =
    !inside ||
    path.includes(":") ||
    /^[/\\]/.test(inside) ||
    /[\u0000-\u001f<>]/.test(path) ||
    inside.split(/[/\\]/).includes("..");
  return outside ? null : path;
}

const PICTURE_LINE = /^\s*!\[((?:\\.|[^\]\\])*)\]\((<[^<>]*>|[^\s()<>]+)\)\s*$/;

// The picture lines of the text: where each line is, its path, and its
// words with their escapes undone.
export function pictureLines(state) {
  const found = [];
  for (let number = 1; number <= state.doc.lines; number++) {
    const line = state.doc.line(number);
    if (!line.text.includes("![")) continue;
    const match = PICTURE_LINE.exec(line.text);
    if (!match) continue;
    const target = match[2].startsWith("<") ? match[2].slice(1, -1) : match[2];
    const src = projectPath(target);
    if (src === null) continue;
    found.push({ from: line.from, to: line.to, src, alt: match[1].replace(/\\(.)/g, "$1") });
  }
  return found;
}

// Put a picture's line on a line of its own, after the line `at` is on, or
// in that line's place when it is empty; the caret after it.
export function insertPicture(view, at, line) {
  const doc = view.state.doc;
  const here = doc.lineAt(Math.min(Math.max(at, 0), doc.length));
  const empty = !here.text.trim();
  // An empty line between two paragraphs takes the picture with a line
  // either side; a paragraph is followed by it, after a blank line.
  const insert = empty ? line : `\n\n${line}`;
  const from = empty ? here.from : here.to;
  const to = here.to;
  let text = insert;
  if (empty) {
    const before = here.number > 1 && doc.line(here.number - 1).text.trim();
    const after = here.number < doc.lines && doc.line(here.number + 1).text.trim();
    text = (before ? "\n" : "") + line + (after ? "\n" : "");
  }
  view.dispatch({
    changes: { from, to, insert: text },
    selection: { anchor: from + text.indexOf(line) + line.length },
    scrollIntoView: true,
    userEvent: "input.paste",
  });
  return true;
}

// The pictures among a drop's or a paste's files.
function picturesIn(transfer) {
  return [...((transfer && transfer.files) || [])].filter((file) => /^image\/(png|jpeg)$/.test(file.type));
}

// Send each picture dropped or pasted on the page to the program, which
// keeps it with the item and answers with its line.
export function pictureDrops(send) {
  const sendAll = (files, at) => {
    for (const file of files) {
      const reader = new FileReader();
      reader.onload = () => {
        const data = String(reader.result).replace(/^data:[^,]*,/, "");
        send({ kind: "picture", name: file.name || "picture.png", data, at });
      };
      reader.readAsDataURL(file);
    }
  };
  return EditorView.domEventHandlers({
    drop(event, view) {
      const files = picturesIn(event.dataTransfer);
      if (!files.length) return false;
      event.preventDefault();
      const at = view.posAtCoords({ x: event.clientX, y: event.clientY }) ?? view.state.selection.main.head;
      sendAll(files, at);
      return true;
    },
    dragover(event) {
      if (!picturesIn(event.dataTransfer).length && ![...(event.dataTransfer?.types || [])].includes("Files")) return false;
      event.preventDefault();
      return true;
    },
    paste(event, view) {
      const files = picturesIn(event.clipboardData);
      if (!files.length) return false;
      event.preventDefault();
      sendAll(files, view.state.selection.main.head);
      return true;
    },
  });
}

class PictureWidget extends WidgetType {
  constructor(src, alt) {
    super();
    this.src = src;
    this.alt = alt;
  }
  eq(other) {
    return other.src === this.src && other.alt === this.alt;
  }
  toDOM() {
    const frame = document.createElement("div");
    frame.className = "cm-picture";
    const picture = document.createElement("img");
    picture.src = this.src;
    picture.alt = this.alt;
    picture.title = this.alt;
    // A picture whose file is gone says so, where it would be.
    picture.onerror = () => {
      frame.textContent = `No picture at ${decodeURI(this.src.replace(/^[^/]*\/\/[^/]*\//, ""))}`;
      frame.classList.add("cm-picture-missing");
    };
    frame.appendChild(picture);
    return frame;
  }
  ignoreEvent() {
    return false;
  }
}

function decorations(state) {
  if (state.facet(sourceMode)) return Decoration.none;
  const base = state.facet(pictureBase);
  const atCaret = (from, to) => state.selection.ranges.some((range) => range.from <= to && range.to >= from);
  const ranges = pictureLines(state).map(({ from, to, src, alt }) => {
    let address;
    try {
      address = new URL(src.replace(/\\/g, "/"), base).href;
    } catch {
      return null;
    }
    const widget = new PictureWidget(address, alt);
    return atCaret(from, to)
      ? Decoration.widget({ widget, block: true, side: 1 }).range(to)
      : Decoration.replace({ widget, block: true }).range(from, to);
  });
  return Decoration.set(ranges.filter(Boolean), true);
}

// The pictures as the page draws them. A field, as a picture spans the
// page's width, which only a field may draw.
export const pictures = StateField.define({
  create: decorations,
  update(drawn, tr) {
    const changed =
      tr.docChanged ||
      tr.selection ||
      tr.startState.facet(sourceMode) !== tr.state.facet(sourceMode) ||
      tr.startState.facet(pictureBase) !== tr.state.facet(pictureBase);
    return changed ? decorations(tr.state) : drawn;
  },
  provide: (field) => EditorView.decorations.from(field),
});
