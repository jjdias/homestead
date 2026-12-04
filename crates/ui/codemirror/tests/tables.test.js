// Tables on the page (`tables.js`): how a row's cells are found, how the
// page draws the rows, and what Tab, Enter, and the Table menu do. Texts
// mark the caret with `¦`, or a selection with two, as a table has pipes.

import { test } from "node:test";
import assert from "node:assert/strict";
import { pageState, standIn } from "./view.js";
import { rowCells, tables, formatTable, cellHtml, tableRows, nextCell, previousCell, tableEnter, cellBreak } from "../tables.js";
import { runCommand, marksAt } from "../writing.js";

const page = (text, options = {}) => pageState(text, { caret: "¦", ...options });

// The text with `¦` at the caret, or round the selection.
function shown(state) {
  const { from, to } = state.selection.main;
  const text = state.doc.toString();
  return from === to ? text.slice(0, from) + "¦" + text.slice(from) : text.slice(0, from) + "¦" + text.slice(from, to) + "¦" + text.slice(to);
}

function run(text, command) {
  const view = standIn(page(text));
  const done = command(view);
  return [done, shown(view.state)];
}

const TABLE = "| Who | Age |\n| :-- | --: |\n| Mara | 30 |\n| Tobin | 61 |";

test("a row's cells are its text between pipes, a pipe after a backslash the text's", () => {
  assert.deepEqual(rowCells("| a | b\\|c |"), [{ from: 2, to: 3, markdown: "a" }, { from: 6, to: 10, markdown: "b\\|c" }]);
  assert.deepEqual(rowCells("a|b").map((cell) => cell.markdown), ["a", "b"], "no pipes at the ends");
  assert.deepEqual(rowCells("|   | x |")[0], { from: 2, to: 2, markdown: "" }, "an empty cell, one space in");
  assert.deepEqual(rowCells("no pipe").map((cell) => cell.markdown), ["no pipe"]);
});

test("a table is read with its rows, the header first, and how each column aligns", () => {
  const [table] = tables(page(TABLE));
  assert.deepEqual(table.align, ["left", "right"]);
  assert.deepEqual(table.rows.map((row) => row.cells.map((cell) => cell.markdown)), [["Who", "Age"], ["Mara", "30"], ["Tobin", "61"]]);
  assert.deepEqual(tables(page("a | b\nc | d")), [], "no row of dashes, no table");
});

test("a table is written with its columns padded, as crates/format writes it", () => {
  assert.equal(
    formatTable([["Who", "Age"], ["Mara", ""]], ["none", "center"]),
    "| Who  | Age |\n| ---- | :-: |\n| Mara |     |",
  );
  assert.equal(formatTable([["a", "b", "c"]], ["left", "right", "none"]), "| a   | b   | c   |\n| :-- | --: | --- |");
});

test("a cell is drawn as the reader sees it, its links to notes ones that open them", () => {
  assert.equal(cellHtml("**Mara** at the [[Quay\\|north quay]]<br>at dawn"), '<strong>Mara</strong> at the <span class="ws-wikilink" data-note="Quay">north quay</span><br>at dawn');
  assert.equal(cellHtml("3 \\| 4"), "3 | 4");
});

// What the page draws for each line of the text: a row of a grid, hidden,
// or its Markdown.
function drawn(text, options = {}) {
  const state = page(text, { extensions: [tableRows], ...options });
  const lines = Array.from({ length: state.doc.lines }, () => "markdown");
  const field = tableRows[0];
  state.field(field).between(0, state.doc.length, (from, to, decoration) => {
    const number = state.doc.lineAt(from).number;
    const widget = decoration.spec.widget;
    lines[number - 1] = widget ? (widget.header ? "head " : "row ") + widget.cells.join(",") : "hidden";
  });
  return lines;
}

test("each row is drawn as a row of the grid, but the caret's, which shows its Markdown", () => {
  assert.deepEqual(drawn("Before.¦\n\n" + TABLE), ["markdown", "markdown", "head Who,Age", "hidden", "row Mara,30", "row Tobin,61"]);
  assert.deepEqual(drawn(TABLE.replace("Mara", "Ma¦ra")), ["head Who,Age", "hidden", "markdown", "row Tobin,61"]);
  assert.deepEqual(drawn(TABLE.replace("Who", "W¦ho")).slice(0, 2), ["markdown", "hidden"], "the dashes show only at the caret");
  assert.deepEqual(drawn(TABLE + "\n\n¦", { source: true }), ["markdown", "markdown", "markdown", "markdown", "markdown", "markdown"], "Source mode");
});

test("the rows of a table share their columns' widths, from each column's longest cell", () => {
  const state = page("Before.¦\n\n" + TABLE, { extensions: [tableRows] });
  const templates = new Set();
  state.field(tableRows[0]).between(0, state.doc.length, (from, to, decoration) => {
    if (decoration.spec.widget) templates.add(decoration.spec.widget.template);
  });
  assert.deepEqual([...templates], ["minmax(2.5em, 5fr) minmax(2.5em, 3fr)"]);
});

test("Tab selects the next cell's text, and Shift+Tab the one before", () => {
  assert.deepEqual(run(TABLE.replace("Who", "Wh¦o"), nextCell), [true, TABLE.replace("Age", "¦Age¦")]);
  assert.deepEqual(run(TABLE.replace("30", "3¦0"), nextCell), [true, TABLE.replace("Tobin", "¦Tobin¦")], "from a row's last cell, the next row's first");
  assert.deepEqual(run(TABLE.replace("Tobin", "T¦obin"), previousCell), [true, TABLE.replace("30", "¦30¦")]);
  assert.deepEqual(run("Not a ¦table", nextCell), [false, "Not a ¦table"], "outside a table, Tab does what it did");
});

test("Tab in the last cell adds a row, and the table is padded again", () => {
  const [done, text] = run(TABLE.replace("61", "6¦1"), nextCell);
  assert.equal(done, true);
  assert.equal(text, "| Who   | Age |\n| :---- | --: |\n| Mara  | 30  |\n| Tobin | 61  |\n| ¦      |     |");
});

test("Enter adds a row under the caret's, and Enter in an empty last row leaves the table", () => {
  assert.equal(run(TABLE.replace("Mara", "Mara¦"), tableEnter)[1], "| Who   | Age |\n| :---- | --: |\n| Mara  | 30  |\n| ¦      |     |\n| Tobin | 61  |");
  assert.equal(run("| a   |\n| --- |\n| x   |\n| ¦    |", tableEnter)[1], "| a   |\n| --- |\n| x   |\n\n¦");
  assert.equal(run("Text¦", tableEnter)[0], false, "outside a table, Enter does what it did");
});

test("Shift+Enter in a cell writes a line break as a cell holds one", () => {
  assert.equal(run("| a¦ |\n| --- |", cellBreak)[1], "| a<br>¦ |\n| --- |");
  assert.equal(run("a¦", cellBreak)[0], false);
});

test("the Table menu adds and deletes rows and columns, and aligns a column", () => {
  const command = (text, name, argument) => {
    const view = standIn(page(text));
    const done = runCommand(view, name, argument);
    return done ? shown(view.state) : false;
  };
  assert.equal(command("| a¦ | b |\n| --- | --- |", "addColumn"), "| a   | ¦    | b   |\n| --- | --- | --- |");
  assert.equal(command("| a | b |\n| --- | --- |\n| 1¦ | 2 |", "addRow"), "| a   | b   |\n| --- | --- |\n| 1   | 2   |\n| ¦    |     |");
  assert.equal(command("| a | b |\n| --- | --- |\n| 1¦ | 2 |\n| 3 | 4 |", "deleteRow"), "| a   | b   |\n| --- | --- |\n| 3¦   | 4   |");
  assert.equal(command("| a¦ | b |\n| --- | --- |", "deleteRow"), false, "the header stays");
  assert.equal(command("| a | b¦ |\n| --- | --- |\n| 1 | 2 |", "deleteColumn"), "| a¦   |\n| --- |\n| 1   |");
  assert.equal(command("| a¦ |\n| --- |\n\nAfter.", "deleteColumn"), "¦\n\nAfter.", "the last column takes the table");
  assert.equal(command("| a | b¦ |\n| --- | --- |", "alignColumn", "center"), "| a   | b¦   |\n| --- | :-: |");
  assert.equal(command("Text¦", "addRow"), false);
});

test("Insert table puts an empty table at a blank line, or after the caret's", () => {
  const empty = "|     |     |     |\n| --- | --- | --- |\n|     |     |     |\n|     |     |     |";
  const view = standIn(page("Before.\n\n¦"));
  runCommand(view, "insertTable");
  assert.equal(shown(view.state), "Before.\n\n| ¦    |     |     |" + empty.slice(19));
  const after = standIn(page("Line¦\nNext"));
  runCommand(after, "insertTable");
  assert.equal(shown(after.state), "Line\n\n| ¦    |     |     |" + empty.slice(19) + "\n\nNext");
});

test("the toolbar knows when the caret is in a table", () => {
  assert.ok(marksAt(page(TABLE.replace("Mara", "M¦ara"))).includes("table"));
  assert.ok(!marksAt(page("Text¦")).includes("table"));
});
