// Tables on the page, as GitHub's Markdown writes them. Each row is drawn
// as a row of a grid, with the columns of a table lined up, except the row
// with the caret, which shows its Markdown; the row of dashes under the
// header shows only at the caret. In Source mode only the Markdown shows.
//
// Tab and Shift+Tab move from cell to cell, Tab in the last cell adding a
// row; Enter adds a row under the caret's, and Enter in an empty last row
// leaves the table; Alt+Enter adds a row and Alt+Shift+Enter a column. The
// toolbar's Table menu inserts a table, adds and deletes rows and columns,
// and aligns a column. Each of those writes the table again with its
// columns padded to line up, as crates/format writes one.

import { EditorSelection, StateField } from "@codemirror/state";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";
import { syntaxTree } from "@codemirror/language";
import { sourceMode, wikiParts } from "./preview.js";
import { inlineHtml } from "./embeds.js";

// --- Reading a table ----------------------------------------------------------

// The cells of a row's line: where each one's text is in the line, without
// the spaces round it, and its Markdown. A pipe after a backslash is the
// text's; the pipes at the two ends are not needed. An empty cell's place
// is one space in from the pipe before it.
export function rowCells(text) {
  const bounds = [];
  let start = 0;
  for (let at = 0; at < text.length; at++) {
    if (text[at] === "\\") at++;
    else if (text[at] === "|") {
      bounds.push([start, at]);
      start = at + 1;
    }
  }
  bounds.push([start, text.length]);
  if (bounds.length > 1 && !text.slice(bounds[0][0], bounds[0][1]).trim()) bounds.shift();
  if (bounds.length > 1 && !text.slice(bounds[bounds.length - 1][0]).trim() && /(^|[^\\])\|\s*$/.test(text)) bounds.pop();
  return bounds.map(([from, to]) => {
    const raw = text.slice(from, to);
    const lead = raw.length - raw.trimStart().length;
    const trail = raw.length - raw.trimEnd().length;
    if (lead === raw.length) {
      const at = Math.min(from + 1, to);
      return { from: at, to: at, markdown: "" };
    }
    return { from: from + lead, to: to - trail, markdown: raw.trim() };
  });
}

const ALIGNS = { "": "none", ":": "left", "::": "center", "-:": "right" };

// How a cell of the row of dashes aligns its column.
function alignOf(cell) {
  const left = cell.startsWith(":") ? ":" : "";
  const right = cell.length > 1 && cell.endsWith(":") ? (left ? ":" : "-:") : "";
  return ALIGNS[left + right] || "none";
}

// The table read from its syntax node: where it is, its rows (the header
// first), each with its line and cells, the line of dashes, and how each
// column is aligned.
function tableOf(state, node) {
  const first = state.doc.lineAt(node.from).number;
  const last = state.doc.lineAt(node.to).number;
  const rows = [];
  let dashes = null;
  for (let number = first; number <= last; number++) {
    const line = state.doc.line(number);
    const cells = rowCells(line.text).map((cell) => ({ ...cell, from: line.from + cell.from, to: line.from + cell.to }));
    if (number === first + 1) dashes = { from: line.from, to: line.to, cells };
    else rows.push({ from: line.from, to: line.to, cells });
  }
  return {
    from: state.doc.line(first).from,
    to: state.doc.line(last).to,
    rows,
    dashes,
    align: dashes.cells.map((cell) => alignOf(cell.markdown)),
  };
}

// Every table of the text, in order.
export function tables(state) {
  const found = [];
  syntaxTree(state).iterate({
    enter(node) {
      if (node.name === "Table") {
        found.push(tableOf(state, node));
        return false;
      }
      return node.name === "Document" || node.name === "Blockquote";
    },
  });
  return found;
}

// The table at `pos`, or null.
export function tableAt(state, pos) {
  return tables(state).find((table) => table.from <= pos && pos <= table.to) || null;
}

// The row and the column of the cell at `pos` in `table`: the row of dashes
// counts as the header.
function placeIn(table, pos) {
  let row = table.rows.findIndex((each) => each.from <= pos && pos <= each.to);
  const line = row < 0 ? table.dashes : table.rows[row];
  if (row < 0) row = 0;
  let column = line.cells.findIndex((cell, at) => {
    const next = line.cells[at + 1];
    return !next || pos < next.from - 1;
  });
  if (column < 0) column = 0;
  return { row, column: Math.min(column, table.align.length - 1) };
}

// --- Writing a table -----------------------------------------------------------

const length = (text) => [...text].length;

// A table's Markdown: each row's cells padded to its column's widest, at
// least three, and the row of dashes under the header, as crates/format
// writes it. `rows` are the cells' Markdown, the header first.
export function formatTable(rows, align) {
  const widths = align.map((_, at) => Math.max(3, ...rows.map((row) => length(row[at] || ""))));
  const line = (cells) => "| " + widths.map((width, at) => (cells[at] || "") + " ".repeat(width - length(cells[at] || ""))).join(" | ") + " |";
  const dashes = widths.map((width, at) => {
    switch (align[at]) {
      case "left":
        return ":" + "-".repeat(width - 1);
      case "center":
        return ":" + "-".repeat(width - 2) + ":";
      case "right":
        return "-".repeat(width - 1) + ":";
      default:
        return "-".repeat(width);
    }
  });
  return [line(rows[0]), "| " + dashes.join(" | ") + " |", ...rows.slice(1).map(line)].join("\n");
}

// Where the end of cell `column` of row `row` is in `formatTable`'s text.
function cellEnd(rows, align, row, column) {
  const text = formatTable(rows, align).split("\n");
  const line = row === 0 ? 0 : row + 1;
  let at = text.slice(0, line).reduce((sum, each) => sum + each.length + 1, 0) + 2;
  const widths = align.map((_, index) => Math.max(3, ...rows.map((each) => length(each[index] || ""))));
  // Positions count UTF-16 units; widths count characters.
  for (let index = 0; index < column; index++) {
    const cell = rows[row][index] || "";
    at += cell.length + widths[index] - length(cell) + 3;
  }
  return at + (rows[row][column] || "").length;
}

// Write `table` again as `rows` and `align`, with the caret at the end of
// the cell at `row` and `column`, or the cell's text selected with `select`.
function rewrite(view, table, rows, align, row, column, select = false) {
  const columns = align.length;
  const even = rows.map((cells) => Array.from({ length: columns }, (_, at) => cells[at] || ""));
  const insert = formatTable(even, align);
  const end = table.from + cellEnd(even, align, row, column);
  const start = end - (even[row][column] || "").length;
  view.dispatch({
    changes: { from: table.from, to: table.to, insert },
    selection: select ? EditorSelection.range(start, end) : EditorSelection.cursor(end),
    scrollIntoView: true,
    userEvent: "input.table",
  });
  return true;
}

const cellsOf = (table) => table.rows.map((row) => row.cells.map((cell) => cell.markdown));

// The table at the caret, and the caret's place in it; null outside one.
function atCaret(view) {
  const { head } = view.state.selection.main;
  const table = tableAt(view.state, head);
  return table && { table, ...placeIn(table, head) };
}

// --- Commands -----------------------------------------------------------------

// Tab: the next cell's text, selected; Tab in the last cell adds a row.
// Shift+Tab (`back`): the cell before. A row with fewer cells than the
// header is filled out first.
export function nextCell(view, back = false) {
  const here = atCaret(view);
  if (!here) return false;
  const { table, row, column } = here;
  const columns = table.align.length;
  let to = row * columns + column + (back ? -1 : 1);
  if (to < 0) return true;
  const rows = cellsOf(table);
  if (to >= rows.length * columns) {
    rows.push([]);
    return rewrite(view, table, rows, table.align, rows.length - 1, 0);
  }
  const target = { row: Math.floor(to / columns), column: to % columns };
  const cell = table.rows[target.row].cells[target.column];
  if (!cell || table.rows[target.row].cells.length !== columns) return rewrite(view, table, rows, table.align, target.row, target.column, true);
  view.dispatch({ selection: EditorSelection.range(cell.from, cell.to), scrollIntoView: true, userEvent: "select" });
  return true;
}

export const previousCell = (view) => nextCell(view, true);

// A row under the caret's, or under the header from the row of dashes, with
// the caret in its first cell.
export function addRow(view) {
  const here = atCaret(view);
  if (!here) return false;
  const rows = cellsOf(here.table);
  rows.splice(here.row + 1, 0, []);
  return rewrite(view, here.table, rows, here.table.align, here.row + 1, 0);
}

// A column to the right of the caret's, with the caret in it.
export function addColumn(view) {
  const here = atCaret(view);
  if (!here) return false;
  const rows = cellsOf(here.table).map((cells) => {
    const out = [...cells];
    while (out.length < here.table.align.length) out.push("");
    out.splice(here.column + 1, 0, "");
    return out;
  });
  const align = [...here.table.align];
  align.splice(here.column + 1, 0, "none");
  return rewrite(view, here.table, rows, align, here.row, here.column + 1);
}

// The caret's row, not the header's.
export function deleteRow(view) {
  const here = atCaret(view);
  if (!here || here.row === 0) return false;
  const rows = cellsOf(here.table);
  rows.splice(here.row, 1);
  return rewrite(view, here.table, rows, here.table.align, Math.min(here.row, rows.length - 1), here.column);
}

// The caret's column; the last column takes the table with it.
export function deleteColumn(view) {
  const here = atCaret(view);
  if (!here) return false;
  const { table } = here;
  if (table.align.length === 1) {
    view.dispatch({ changes: { from: table.from, to: table.to }, selection: EditorSelection.cursor(table.from), userEvent: "delete.table" });
    return true;
  }
  const rows = cellsOf(table).map((cells) => cells.filter((_, at) => at !== here.column));
  const align = table.align.filter((_, at) => at !== here.column);
  return rewrite(view, table, rows, align, here.row, Math.min(here.column, align.length - 1));
}

// The caret's column aligned `left`, `center`, `right`, or as the reader's
// program does (`none`).
export function alignColumn(view, side) {
  const here = atCaret(view);
  if (!here || !["none", "left", "center", "right"].includes(side)) return false;
  const align = [...here.table.align];
  align[here.column] = side;
  return rewrite(view, here.table, cellsOf(here.table), align, here.row, here.column);
}

// A table of three columns, a header and two rows, empty, at the caret's
// line when it is blank, or after it, with a blank line round it; the caret
// in its first cell.
export function insertTable(view) {
  const { state } = view;
  if (tableAt(state, state.selection.main.head)) return false;
  const line = state.doc.lineAt(state.selection.main.head);
  const blank = !line.text.trim();
  const before = line.number > 1 && state.doc.line(line.number - 1).text.trim();
  const after = line.number < state.doc.lines && state.doc.line(line.number + 1).text.trim();
  const table = formatTable([["", "", ""], ["", "", ""], ["", "", ""]], ["none", "none", "none"]);
  const lead = blank ? (before ? "\n" : "") : "\n\n";
  const insert = lead + table + (after ? "\n" : "");
  const from = blank ? line.from : line.to;
  view.dispatch({
    changes: { from, to: line.to, insert },
    selection: EditorSelection.cursor(from + lead.length + 2),
    scrollIntoView: true,
    userEvent: "input.table",
  });
  return true;
}

// Enter in a table: a row under the caret's. In an empty last row, the row
// goes and the caret leaves the table, as Enter in an empty list item ends
// the list.
export function tableEnter(view) {
  const range = view.state.selection.main;
  if (!range.empty) return false;
  const here = atCaret(view);
  if (!here) return false;
  const { table, row } = here;
  const last = row === table.rows.length - 1;
  if (row > 0 && last && table.rows[row].cells.every((cell) => !cell.markdown)) {
    const line = table.rows[row];
    view.dispatch({
      changes: { from: line.from - 1, to: line.to, insert: "\n\n" },
      selection: EditorSelection.cursor(line.from + 1),
      scrollIntoView: true,
      userEvent: "input",
    });
    return true;
  }
  return addRow(view);
}

// Shift+Enter in a cell: a line break, as a cell writes one.
export function cellBreak(view) {
  const range = view.state.selection.main;
  if (!tableAt(view.state, range.head)) return false;
  view.dispatch({
    changes: { from: range.from, to: range.to, insert: "<br>" },
    selection: EditorSelection.cursor(range.from + 4),
    userEvent: "input",
  });
  return true;
}

// --- Drawing ----------------------------------------------------------------------

const escape = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

// A cell's Markdown as the reader sees it, its links to notes ones that
// open them, and `<br>` a line break.
export function cellHtml(markdown) {
  const text = markdown.replace(/\\\|/g, "|");
  const parts = text.split(/(!?\[\[[^[\]\n]+\]\])/);
  return parts
    .map((part, at) => {
      if (at % 2 === 0) return part.split(/<br\s*\/?>/i).map(inlineHtml).join("<br>");
      const { target, words } = wikiParts(part.replace(/^!?\[\[|\]\]$/g, ""));
      return `<span class="ws-wikilink" data-note="${escape(target)}">${escape(words)}</span>`;
    })
    .join("");
}

// How wide each column is drawn, against the others: its longest cell, as
// the reader sees it, and never too narrow.
export function columnWeights(table) {
  return table.align.map((_, at) =>
    Math.max(3, ...table.rows.map((row) => (row.cells[at] ? cellHtml(row.cells[at].markdown).replace(/<[^>]*>/g, "").replace(/&[a-z]+;/g, "x").length : 0))),
  );
}

class RowWidget extends WidgetType {
  constructor(cells, template, align, header, places) {
    super();
    this.cells = cells;
    this.template = template;
    this.align = align;
    this.header = header;
    this.places = places;
  }
  eq(other) {
    return (
      other.template === this.template &&
      other.header === this.header &&
      other.cells.join("\u0000") === this.cells.join("\u0000") &&
      other.align.join() === this.align.join() &&
      other.places.join() === this.places.join()
    );
  }
  toDOM() {
    const row = document.createElement("div");
    row.className = this.header ? "cm-table-row cm-table-head" : "cm-table-row";
    row.style.gridTemplateColumns = this.template;
    this.cells.forEach((html, at) => {
      const cell = document.createElement("div");
      cell.className = "cm-table-cell";
      if (this.align[at] !== "none") cell.style.textAlign = this.align[at];
      cell.setAttribute("data-cell", String(this.places[at]));
      cell.innerHTML = html || "&#8203;";
      row.appendChild(cell);
    });
    return row;
  }
  ignoreEvent() {
    return false;
  }
}

function decorations(state) {
  if (state.facet(sourceMode)) return Decoration.none;
  const touched = (from, to) => state.selection.ranges.some((range) => range.from <= to && range.to >= from);
  const ranges = [];
  for (const table of tables(state)) {
    const template = columnWeights(table).map((weight) => `minmax(2.5em, ${weight}fr)`).join(" ");
    table.rows.forEach((row, index) => {
      if (!touched(row.from, row.to)) {
        const cells = table.align.map((_, at) => (row.cells[at] ? cellHtml(row.cells[at].markdown) : ""));
        const places = table.align.map((_, at) => (row.cells[at] ? row.cells[at].to : row.to));
        const widget = new RowWidget(cells, template, table.align, index === 0, places);
        ranges.push(Decoration.replace({ widget, block: true }).range(row.from, row.to));
      }
      if (index === 0 && !touched(table.dashes.from, table.dashes.to)) {
        ranges.push(Decoration.replace({ block: true }).range(table.dashes.from, table.dashes.to));
      }
    });
  }
  return Decoration.set(ranges, true);
}

// The rows as the page draws them: a field, as they span the page's width.
// A click on a cell puts the caret at the end of its text, but a click on a
// link in it opens the link.
export const tableRows = [
  StateField.define({
    create: decorations,
    update(drawn, tr) {
      const changed =
        tr.docChanged ||
        tr.selection ||
        syntaxTree(tr.startState) !== syntaxTree(tr.state) ||
        tr.startState.facet(sourceMode) !== tr.state.facet(sourceMode);
      return changed ? decorations(tr.state) : drawn;
    },
    provide: (field) => EditorView.decorations.from(field),
  }),
  EditorView.domEventHandlers({
    mousedown: (event, view) => {
      if (!(event.target instanceof Element) || event.button !== 0) return false;
      if (event.target.closest("[data-note], [data-file]")) return false;
      const cell = event.target.closest("[data-cell]");
      if (!cell) return false;
      event.preventDefault();
      view.dispatch({ selection: EditorSelection.cursor(Number(cell.getAttribute("data-cell"))), userEvent: "select.pointer" });
      view.focus();
      return true;
    },
  }),
];
