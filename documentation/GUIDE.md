# Homestead guide

Everything Homestead does, and how to use it, from writing a first scene to compiling the book. The sections go from the first things you need to the last.

Homestead comes with a sample book, *The Tide Keeper*, to try each feature on. The first time the program runs, it copies the book to a `Homestead` folder in your Documents, and **Open the sample** on the welcome screen opens it there. The portable zip has it in the `sample` folder beside the program, and the repository in [`documentation/sample`](sample/The-Tide-Keeper.homestead). Its **Guide** folder of notes walks through the program in the same order as this page. The screenshots here are of that book.

**Contents**

1. [Start](#start)
2. [Write on the page](#write-on-the-page)
3. [Make the page yours](#make-the-page-yours)
4. [Organize the book](#organize-the-book)
5. [Notes and links](#notes-and-links)
6. [Context](#context)
7. [Pictures, tables, tasks, and files](#pictures-tables-tasks-and-files)
8. [Revise](#revise)
9. [Keywords and filters](#keywords-and-filters)
10. [See the whole book](#see-the-whole-book)
11. [Series, targets, and sessions](#series-targets-and-sessions)
12. [Keep your work safe](#keep-your-work-safe)
13. [Sync between computers](#sync-between-computers)
14. [Compile](#compile)
15. [The window](#the-window)
16. [Keyboard shortcuts](#keyboard-shortcuts)
17. [What it does not do](#what-it-does-not-do)

## Start

Homestead keeps a book as a folder on your computer. It needs no account and no network, and nothing leaves your computer unless you choose to sync.

- **New project**, on the welcome screen, asks where the project goes and makes a `Title.homestead` folder there. If you choose an empty folder whose name already ends in `.homestead`, the project goes in it as it is. A folder that is a project, or is inside one, is refused, so projects never end up one inside another.
- **Open project** (**Ctrl+O**) opens an existing `.homestead` folder.
- **Open the sample** opens *The Tide Keeper* from the `Homestead` folder in your Documents. It shows while the sample is there.
- Add a chapter and a scene, and start writing. **Ctrl+/** lists every shortcut, and **Ctrl+Shift+P** finds any command by its name.

### The project folder

The folder is the whole project, as plain files you can read without this program:

- Each scene is a Markdown file in `manuscript/`, named from its title when it was made (`the-harbor-3f9a.md`). Each chapter, part, and book has a file there too. Each note and folder of notes is a file in `notes/`, and each note template one in `templates/`.
- A file starts with its details between two `---` lines (its title, context, what it is connected to, status, and keywords), then its text. Open one in Obsidian, Typora, iA Writer, or any text editor.
- `project.json`, `binder.json`, and `mindmap.json` hold the title and settings, the order of everything, and the mind map. `attachments/` holds pictures and files added to notes. A `README.md` in the folder says what each file is.
- `.local/` belongs to this computer: the search cache, snapshots, backups, writing sessions, and the window's layout. It is never shared, and it can be deleted; the program fills it again from the files when the project opens.
- A project made by a newer version of Homestead says so and is not opened.

[PROJECT_FORMAT.md](PROJECT_FORMAT.md) describes every file in detail.

## Write on the page

![Writing a scene: the library on the left, the page in the middle, and the scene's context on the right](images/writing.png)

Choose a scene in the library on the left and type on the page. It is set in a reading font, about seventy characters to the line.

### Markdown, shown as it reads

The page is Markdown, shown as it reads: **bold** is bold and a heading is large, and the marks (`**`, `#`, `>`, `[text](address)`) show only where the caret is, so you can see and change them there. **Ctrl+E**, the **</>** button at the end of the format toolbar, or **Settings** → **Show every Markdown mark** shows them all (Source mode).

The editor is CodeMirror 6, carried inside the program, so nothing is loaded from the network.

### The format toolbar and keys

- The toolbar above the page has **Bold**, **Italic**, the paragraph style (Body, Heading 1 to 3, Code), **Quote**, **List**, **Link**, **Note**, and **More**. A button is lit when its mark is on at the caret, and clicking one leaves the caret and the selection where they were.
- **More** holds Underline, Strikethrough, Numbered list, Scene break, the highlight colors, Remove highlight, Remove link, Remove note, and Track changes.
- **Link** and **Note** ask in a small field under the selection. **Enter** adds it; **Escape** or **Cancel** leaves the text as it was.
- Or type the marks, or use the keys: **Ctrl+B** bold, **Ctrl+I** italic, **Ctrl+U** underline, **Ctrl+Shift+X** strikethrough, **Ctrl+K** a link, **Ctrl+Alt+1** to **6** a heading, **Ctrl+Alt+0** body text. With text selected, a key wraps it; inside a mark, it takes the mark off.

### Paragraphs and lists

- **Enter** starts a new paragraph, and **Shift+Enter** breaks the line inside one.
- In a list or a quote, Enter starts the next item or quoted line, and Enter on an empty one ends it.
- In a list, **Tab** nests an item under the one above it and **Shift+Tab** brings it back a level. A nested list is indented in every compiled format.

### Typing and pasting

- **Settings** → **Smart quotes and dashes** turns `"` and `'` into curly quotes as you type, `--` into an em dash, and `...` into an ellipsis. **Close brackets and marks** types the closing `)`, `]`, `"`, `*`, or `_` for you. Both are off until chosen, and saved in the project.
- Text pasted from a web page or a word processor comes in as Markdown, with its bold, italic, links, headings, and lists. A web address pasted over selected text makes it a link.

### Title, words, and saving

- The scene's title is the large heading at the top of the page: click it to rename the scene. Its word count is small at its right.
- The page saves a few seconds after you stop typing, when you leave it, or with **Ctrl+S**.
- **Ctrl+Z** undoes, and **Ctrl+Y** or **Ctrl+Shift+Z** redoes.

### Tabs and a page beside

- Each scene or note you open gets a tab above the page. A click on a tab shows that text as it was left: its caret, its scroll, and its undo history. Close a tab with its × or a middle click; its text is saved. The tabs come back when the project opens again on this computer.
- Right-click a scene or a note in the library for **Open beside**: it opens on a second page to the right, and the page you were on stays as it was. The page beside saves on its own, and a link clicked on it opens there. The format toolbar and the review tabs on the right stay with the main page.

## Make the page yours

How the page looks while you write is set for this computer, in **Settings** at the top of the library. None of it changes the text or the compiled book.

- **Manuscript font**: serif or sans serif (code stays in a fixed-width font). Below it, sliders set the line length (45 to 100 characters), line height, space between paragraphs, and first-line indent. **Reset the page** puts them back.
- **Theme**: **Dark**, **Light**, or **Paper**, saved in the project. Paper sets the manuscript on a cream page. Text and controls meet WCAG AA contrast in every theme.

### Keeping your place

These are off until chosen, and work in focus mode too:

- **Keep the line I type** holds the caret's line near the top, in the middle, or near the bottom of the page while the page scrolls under it.
- **Fade the rest of the page** keeps the current paragraph or sentence at full strength and fades the rest. For revising, it can instead fade **All but the dialogue** or **All but the narration** (see [Revise](#revise)).
- **Mark the line I am on** lays a faint band under the caret's line.
- **Hide everything but the page while I type** fades the toolbar, the bars, and the side panels while you type. They keep their room, so the page does not move, and come back when you move the pointer, press a key with **Ctrl** or **Alt**, or leave the page.

### Focus mode

**Focus** over the page, or **Ctrl+Shift+F**, hides everything but the page and a word count. **Escape** leaves it.

## Organize the book

The library on the left has two tabs. **Book** holds the manuscript: books, parts, chapters, folders, and scenes, in reading order, with the saved filters and its trash under them. **Notes** holds the notes, then **Views** (Mind map, Outline), the keywords, and the notes' trash. **Settings** → **Show the book and the notes in one list** puts everything in one list with no tabs.

### Statuses and colors

- Each scene has a ring that fills with its status, in the status's color: **To do**, **Draft** (a third), **Revise** (two thirds), **Done** (all of it), and **On hold**. Its tooltip gives the status, words, characters, and reading time. A chapter's ring fills as its scenes are finished.
- Set the status in **Context**, the column on the right, or from the right-click menu.
- Colors are None, Gold, Green, Red, Blue, and Violet.

### Adding, renaming, and moving

- **+ Add** adds a scene, chapter, part, book, or folder. **Ctrl+N** adds a scene and **Ctrl+Shift+N** a chapter. New items go in the book on screen.
- Double-click a book, part, chapter, or folder, or press **F2** on it, to rename it. **Enter** keeps the name and **Escape** leaves it as it was.
- Drag anything wherever it can go, within a book or into another one. The top edge of a row puts the item before it, the bottom edge after it, and the middle inside it; a line or an outline shows where. The notice offers **Undo**.
- **Ctrl+click** picks several scenes and **Shift+click** a run of them; right-click one to give them all a status, merge them, or move them to the trash.
- **Right-click** a row to open, rename, set a status, split, merge, or move it to the trash.
- **Up**, **Down**, **Home**, **End**, and **Enter** move through the library and open a row.

### Splitting and merging

- **Split at the caret** (**Ctrl+Shift+K**) makes a new scene right after the open one, from the caret to the end, named after it with the next number ("Dawn" gives "Dawn (2)"), with its status, keywords, and color.
- **Merge with next scene** (**Ctrl+Shift+M**) joins the next scene onto the end of the open one and moves it to the trash. Its keywords and context join the open scene's.
- Notes on the text, highlights, tracked changes, and linked notes go with the text. Each takes a snapshot first and is one undo step.

### The trash and leaving things out

- The × on a row, or **Move to trash** in Context, moves the item to the trash with what it holds. Each library tab has its own **Trash**, at its end: the Book tab's holds trashed books, parts, chapters, folders, and scenes, and the Notes tab's holds trashed notes. Choose one to **Restore** what is in it, or **Empty trash** to delete what is in that one for good; the other stays as it is (it asks for a second click).
- **Include in compile**, in Context and in the right-click menu, leaves a book, part, chapter, or scene out of the compiled book. It stays in the library, dimmed.

### Finding things

- The search at the top of the library (**Ctrl+F**) searches the scenes' titles, statuses, keywords, and text, and their chapters' names, in the Book tab, and the notes in the Notes tab. Each tab keeps its own search, so what you type in one leaves the other as it is; in one list, one search covers both. Every word typed must be there, and the last may be unfinished: "finch des" finds a scene with "Finch" and "desert".
- **Go to** (**Ctrl+P**) opens a scene, chapter, part, book, folder, or note by part of its name, or of what it is in.
- **Find a command** (**Ctrl+Shift+P**) runs any command by part of its name, and shows its shortcut, so the list is also a way to learn them.

## Notes and links

Notes are everything that is not the book: people, places, research, anything. They live in the library's **Notes** tab, in folders you make, and are written on the page like scenes. A new project has two folders, **Footnotes** and **Research**, yours to rename or delete.

- **+ Note** and **+ Folder** add one in the chosen folder. A folder's own text says what it is about.
- Right-click a note for **Pin to the top**: **Pinned** at the top of the tab lists those notes, and **Recent** under it the last five opened.
- The menu under the Notes heading orders each folder's notes **As arranged**, **By name**, or **Last changed**.
- Right-click a note or folder for its **Color**, shown as a dot beside it.

### Links

- Write `[[Mara]]` in a scene or a note to link to the note titled Mara, or `[[Mara|the pilot's daughter]]` to show other words. Typing `[[` offers the notes' titles.
- Click a link to open its note (**Ctrl+click** in Source mode), or press **Ctrl+Enter** with the caret in it.
- Resting the pointer on a link shows a card with the note's name, folder, other names, and the start of its text. A link to a title no note has is shown faint.
- `[[Mara#Wants]]` links to the heading Wants in Mara, and opens the note there. After `[[Mara#`, the suggestions are Mara's headings.
- A line of only `![[Mara]]` embeds the note: the page shows its text there, read-only, under its name, which opens it. `![[Mara#Wants]]` shows only what is under that heading. A compiled book has the embedded text in its place.
- Renaming a note changes every link to it, and the notice offers to keep the old title as another name. Renaming a heading changes the links to it.

### Other names

**Also called**, under a note's title, keeps its other names, such as a nickname: type one and press **Enter**. A note is found by any of them as by its title: in links, in Named here, in the diagnostics, and by the spelling.

### Who uses a note

With a note open, the **Linked here** tab on the right lists everything that links to it: each scene, chapter, or note with a link to it in its text or context, and each item it is linked to from Context. Under them, **Named without a link** lists the texts that name the note without linking to it, each with its sentence, and **Link** links it from there.

### Templates

Right-click a folder of notes for **New note from template**: a template is a note to start from, with a title, keywords, and headings that say what goes under each. A new project has Character, Place, Source, and Research note. Right-click a note for **Save as template**. Templates are files in `templates/`, yours to change.

## Context

**Context**, the first tab of the panel on the right (**Ctrl+Alt+I**), is what you say about the chosen scene, chapter, part, or book: what it is for, what the reader should not know yet ("the reader should not trust Mara yet"), what happens. It is never compiled or counted.

- **The context box** is free text, saved as you type. It is kept at the top of the item's file, right after its title, so anyone (or any AI) reading the file reads it first. Its first paragraph is the item's summary, which the outline, the mind map, and Copy context show. A `[[link]]` in it counts as a link.
- **Connected**, under the box, lists the item's keywords and the notes it is tied to. Click a keyword to narrow the Book tab to the scenes that carry it (it goes into the search as `#keyword`; click it again to let it go), or a note to open it. The list is also written into the file, as `connected:`, for whoever reads it. **Project** → **Update connections** brings every file's list up to date, including files changed outside the program.
- **Notes in this scene** lists the notes that reach the scene: those linked to it, those its text mentions, and those linked to its chapter. **Named here** offers the notes whose names the text uses, each with **+** to link it. **Link a note…** links any other.
- Under them: the status, keywords, color, **Include in compile**, **Diagnostics**, **Snapshots**, and **Move to trash**.
- A note has no Context tab: its keywords and other names are at the top of its page, so its panel holds only the review tabs (see [Revise](#revise)).

### Copy context

**Copy context** puts a level's context on the clipboard as Markdown, at most 16,000 characters, to paste wherever you need it. Nothing is sent anywhere.

- For a scene: where it sits, the scenes before and after, and every note that reaches it, with the note's text.
- For a chapter, part, book, or folder: what it holds two levels down with their summaries, and its notes, so the whole book can be understood from its summaries.
- When it is longer than 16,000 characters, the last line says what was left out.

## Pictures, tables, tasks, and files

![A note with two tables on the page](images/tables.png)

### Pictures

Drop or paste a PNG or JPEG picture, of up to 20 MB, on the page: it is copied into `attachments/` and its line, `![words](path)`, goes after the line it was dropped on. The picture shows in its place; with the caret on it, its Markdown shows too. The window shows only the project's own pictures, never one from the web. Compiled, a picture is in the Word file, the ebook, and the web page.

### Tables

- Tables are written as GitHub writes them. **Insert table**, in the format toolbar's **⋯** menu, puts an empty one at the caret.
- Each row shows as a row of a grid, its columns lined up, except the caret's row, which shows its Markdown. Click a cell to edit it.
- **Tab** goes to the next cell and **Shift+Tab** to the one before; Tab in the last cell adds a row. **Enter** adds a row under the caret's. **Alt+Enter** adds a row and **Alt+Shift+Enter** a column.
- The **⋯** menu also deletes the caret's row or column, and aligns its column left, centered, or right.
- Compiled, a table is a Word table, a table in the ebook and the web page, and Markdown as written.

### Tasks

A list item written `- [ ]` is a task and `- [x]` a done one. The page shows a box to click, Enter starts another task, and a note's row in the library shows how many of its tasks are open (☐ 2). Compiled, a task is ☐ or ☑.

### Files

Right-click an open note for **Add a file…**, which copies a file into `attachments/` and links it at the caret. A click on a link to a file of the project opens it on the page beside: a picture as it is, and a PDF in the window's own viewer.

## Revise

![Revising a scene: review marks on the text, and its notes in the Notes tab on the right](images/revising.png)

When the draft is written, these help you go over it. The panel on the right has, after **Context**, one tab each for **Notes**, **Changes**, **Spelling**, **Navigate**, and, for an open note, **Linked here**, each with how many things it holds. A tab shows when it has something in it, only beside the page, and choosing one leaves the caret where it was. **Navigate** lists the scene's headings, links, and notes in order.

### Notes and highlights on the text

- Select some text and choose **Note**: a Comment, Question, Revise, or Check, kept on that text. On the page it is underlined, with a mark after it that shows it.
- **More** has the highlight colors: Yellow, Green, Blue, and Pink. Text can carry a highlight and a note together.
- The **Notes** tab lists them: click the quoted text to select it, change a note's kind or text, **Resolve** it (it stays on the text, dimmed), or **Remove** it.
- Compiled, open notes are footnotes in Markdown and bracketed text in Word. Resolved notes and highlights are left out.
- In the files, a note is `{==text==}{>>the note<<}` and a highlight `{==text==}{.green}` (CriticMarkup). A footnote from another program, `word[^1]` with a line `[^1]: its text` at the end, becomes a note on the word before it.

### Tracked changes

**More** → **Track changes** starts tracking the open scene. Each paragraph you rewrite, add, or remove is then listed in the **Changes** tab: **Accept** keeps it, **Reject** puts it back as it was, and **Accept all** and **Reject all** do the whole list. **Ctrl+Z** undoes a reject. Tracking lasts until **Stop tracking changes**, across closing the project.

### Spelling

- Unknown words are underlined in red and listed in the **Spelling** tab. The word you are still typing is not underlined until the caret leaves it.
- Click a word for suggestions. A suggestion replaces every copy of that word in the scene, as one undo step. **Add to project dictionary** accepts it in this project.
- Notes' titles and their other names, numbers, single letters, and words in capitals are accepted.
- **Settings** → **Spelling** chooses the dictionary or turns spelling off. English (US) is built in. For another language, put its Hunspell files (`name.aff` and `name.dic`) in a `dictionaries` folder in the project folder; dictionaries installed on the computer are listed too.
- The check runs on this computer. No text leaves it.

### Review marks

The check button at the end of the format toolbar, or **Review marks** in **Ctrl+Shift+P**, underlines with dots three things the text may not need:

- filler words and phrases ("just", "very", "began to"), in yellow;
- a word written again within 30 words, in blue, in both places (small words such as "the" and "and" do not count);
- adverbs ending in -ly, in purple, but not words that only look like them, such as "only" or "family".

Rest the pointer on a mark for its reason. Nothing changes the text. The marks stay on or off as you left them, on this computer. **Settings** → **Filler words, for review marks** lists the filler words, one to a line, to take some away or add your own; the list is saved in the project.

### Reading only the dialogue

**Settings** → **Fade the rest of the page** → **All but the dialogue** keeps only what is between double quotes at full strength, so you can read a scene as its talk. **All but the narration** is the other way round.

## Keywords and filters

![The library narrowed to the keyword "secret", with two saved filters under the book](images/keywords.png)

### Keywords

- In Context, type a keyword and press **Enter**; × takes it off. An item can have as many as you like.
- A `/` nests a keyword: `plot/subplot` is under `plot`, and choosing `plot` also takes in `plot/subplot`.
- Case does not matter, in any alphabet. A keyword keeps the spelling it was first given.
- A keyword has one color everywhere: click its dot to change it.

### The keyword list

**Keywords**, under the notes in the Notes tab, lists every keyword as a tree, with its color and how many items carry it, **By name** or **By use**. Click a keyword to narrow the notes to it; click it again, or press **Escape**, to see everything. The Book tab is not narrowed by it: type `#keyword` in the Book tab's search, or save a filter, to narrow the scenes. The mind map and the outline have their own keyword menu. The pencil, or **F2**, renames a keyword on every item at once; renaming it to a keyword already in use merges the two. **Undo** in the notice puts them back.

In the search, `#plot` asks for the keyword plot and `-#plot` leaves it out. A keyword with spaces goes in quotes: `#"act two"`.

### Saved filters

**+ Filter**, in the Book tab, keeps a question as its own row: scenes with some keywords (all of them, or any), without others, reached by some notes, with a status, or with words in their text, from every book. Choose the row to narrow the library to those scenes. A filter with no name is named for what it looks for. Keywords and filters belong to the project, so every computer that syncs it sees them.

## See the whole book

**Ctrl+1** to **Ctrl+4** open Writing, the mind map, the outline, and History. The mind map and the outline are also under **Views** in the Notes tab.

### The mind map

![The mind map: the book in the middle, its chapters and scenes branching out, an idea, and a line between two scenes](images/mind-map.png)

The mind map (**Ctrl+2**) shows the book in the middle and its parts, chapters, and scenes branching out, in reading order. A node shows its title, its status, and its keyword colors.

- Click a node to choose it, and double-click a scene, or press **Ctrl+Enter**, to open it. The arrows move from node to node, and **Space** folds a branch.
- **Tab** adds a node inside the chosen one and **Enter** one beside it. **F2** renames and **Delete** moves to the trash. Drag a node onto another to move it in the book. The notice offers **Undo**.
- **+ Idea** hangs an idea, with a title and a short note, from the chosen node. An idea is never compiled or counted. **Make it a scene**, or dragging it onto a chapter, makes it a scene.
- **Join** draws a line from the chosen node to the next one clicked, with a word on it ("echoes", "pays off").
- Drag a node to an empty part of the map to place it there; **Tidy** lays everything out again.
- **Fit** shows the whole map; − and +, or **Ctrl** with the mouse wheel, zoom. The filter and the keyword menu dim what does not match.

**Show**, at the start of the map's bar, adds the **Notes** beside the book and draws the links: between notes, and from the book to the notes it links. **Only the chosen item's links** fades all but what is one, two, or three links from the chosen item. **Fade notes nothing links to** dims the notes no link reaches. **Arrange** → **By links** lays the map out by its links instead of the book's order: groups of linked items together, and the notes nothing links in a row along the bottom.

### The outline

![The outline: each chapter's scenes with their status, summary, and words](images/outline.png)

The outline (**Ctrl+3**) is a table of chapters and scenes. Edit a scene's status and summary in its row; the summary is the first paragraph of its context. Click a scene's title to open it.

### Diagnostics

![Diagnostics: each scene's words, dialogue, the notes it names, and its checks](images/diagnostics.png)

**Diagnostics**, beside **Outline**, shows for each scene its words, its share of dialogue (the text inside “ ”, " ", or « »), the notes whose names it uses, and its checks: no text; much longer than the book's usual scene (more than twice it) or much shorter (under a third of it), once the book has four scenes with text; no note named; and sentences averaging over 30 words. The same checks are in Context for the chosen scene. They count what is in the text; they do not judge it.

## Series, targets, and sessions

- **A series.** A project can hold several books that share their notes. Choosing a book in the library makes it the current book: the one on screen, counted, and compiled. On the mind map and in the outline, **Whole series** shows every book at once.
- **Word targets.** Under the project's name in the library are the current book's words against its target, with a ring, and under them the words written today and in this sitting. Click it to set the book's target and the daily one.
- **A deadline.** **Finish by**, in the same place, gives the book a date: the library shows the time left, and the tooltip of today's count says how many words a day meet it.
- **Writing sessions.** Each sitting is kept, and **History** lists them. Today's count starts again on the next day.

Targets and deadlines belong to the project, so every computer that syncs it sees them.

## Keep your work safe

Your writing is plain files in the project folder, and is yours without this program.

- **Autosave.** The page saves as you write. Each file is written whole and renamed into place, so a crash never leaves half a file.
- **Snapshots.** **Ctrl+Shift+S**, or **Snapshot this document** in Context, keeps the scene as it is now. Restore one from Context or **History**. **Compare** shows what changed between a snapshot and the current text, or another snapshot: added text green, removed text struck through. **Changed paragraphs only** hides the rest.
- **Backups.** **Project** → **Backup** keeps a copy of the whole project in `.local/backups/`. In **History**, **Restore this scene** puts back one scene as it was in the backup (the text it replaces is kept as a snapshot), and **Restore all** the whole project (a safety copy is written first).
- **Changed outside.** A file edited in another program, or by git, is read again when you come back to the window, if nothing in it is unsaved. If a save would write over such a file, the other version is kept beside it as `name.conflict-<time>.md`, and **History** → **Kept from outside** lists it, to compare, restore, or delete.
- **Repairs.** If files were changed outside in ways the program had to repair, the notice says so when the project opens and **History** lists what was done. A file that came in from outside goes in **Recovered**, at the top of the manuscript, and a scene whose file is gone is marked **missing**.

**History** (**Ctrl+4**, or the **Project** menu) shows the chosen scene first (Snapshots, Earlier syncs, Kept from outside), then the project (Backups, Sync, Found when the project opened, Writing sessions).

## Sync between computers

Sync is optional: a project that is never synced works the same. Homestead syncs through **git**, with any git host you choose. It runs the `git` program installed on your computer, with the keys or tokens you set up for git, and stores no passwords.

### Before the first sync

1. **Install git.** If it is not installed, History says so, and everything else still works.
2. **Tell git who you are**, once per computer:

   ```bash
   git config --global user.name "Your Name"
   ```

   ```bash
   git config --global user.email "you@example.com"
   ```

3. **Make a private repository** with a git host, empty, with no README. **Anyone who can read the repository can read the book.**
4. **Let git reach it without a password prompt**, which the program cannot show: add your SSH key to the host and use the address that starts with `git@`, or set up git's credential helper with an access token and use the `https://` address. Test it with `git ls-remote <address>`: if that works without a prompt, sync will.

### Connecting a project

Open the project, go to **History**, paste the repository's address under **Sync**, and choose **Connect**. The first **Sync** sends the project there. On another computer, clone the repository and open its folder:

```bash
git clone <address> "My Novel.homestead"
```

### Syncing

**Sync** in the top bar, or **Sync now** in History, saves and commits everything, brings in what the other computer sent, merges the two if both changed, and sends the result. The page cannot be edited while it runs. History shows when the project last synced and how much there is to send or receive. **Earlier syncs** lists the chosen scene as it was at each sync, to compare or restore.

### When both computers changed the same thing

Nothing written on either computer is dropped.

- Paragraphs changed on only one computer are taken.
- Paragraphs changed differently on both are both kept, this computer's first, and the scene opens with tracked changes to accept or reject.
- A context merges by paragraph in the same way. A title, status, or other detail changed on both keeps this computer's.
- Something deleted on one computer and changed on the other is kept.
- A file in `attachments/` changed on both keeps this computer's, with the other's beside it, ending in `-theirs`.

History lists anything the last sync could not combine. `.local/` is never synced: snapshots, backups, writing sessions, and the window's layout stay on each computer.

### When sync stops

The notice at the foot of the window says why. The common cases:

- **"git does not know your name and email yet"**: step 2 above.
- **A message about permission, authentication, or a host key**: git could not reach the repository without a prompt; step 4 above.
- **"git took too long"**: the network is slow or down. Sync again later; nothing was lost.
- **"git is in the middle of a merge or rebase"**: something was started with git in a terminal. Finish or abort it there.
- **"inside another git repository"**: move the project folder out of the other repository's folder.

Files in `attachments/` are stored as they are, and many large ones (scans, audio) make a repository slow. Git LFS keeps them outside the main history; set it up in the project folder before adding them:

```bash
git lfs track "attachments/**"
```

## Compile

![The Compile dialog with the Manuscript profile](images/compile.png)

**Project** → **Compile…** turns the current book into a file. Choose the book and a profile, then **Compile…** and where to save it.

### Profiles

A profile says what the file is and how it looks:

- **The format**: Word (DOCX), an ebook (EPUB 3), a web page (one HTML file), or Markdown.
- **The language**: English, Português, Español, or Français. It sets the number words, "Chapter" and "Part", the copyright line, and the matter headings; a word you changed yourself is kept.
- **Headings**: how a chapter or part is headed (its number and title, its number, its number in words, or its title).
- **Between scenes**: a scene break (* * *), an empty line, the scene's title, or nothing.
- **For Word**: the font (from this computer's fonts), size, line spacing, page size, margins, indented paragraphs, and whether each chapter starts on a new page.

The project starts with four: **Manuscript** (Word, 12 point Times New Roman, double spaced, one-inch margins), **Ebook** (EPUB, with a copyright page and contents), **Web page** (HTML, with contents), and **Plain text** (Markdown). **Copy** makes one of your own, **Remove** takes one away, and **Reset** puts a built-in one back. Profiles go with the project, so every computer that syncs it compiles the same book.

### Front and back matter

Each profile can put in a **Title page** (the book's title, **Subtitle**, and **Author**), a **Copyright page** (one line; `{year}` and `{author}` are filled in), a **Dedication**, and **Contents** before the text, and **About the author** and **Also by** after it. Tick a page to add it and write its text below.

### What each format gives

- **Word**: real footnotes, tables, pictures, and the profile's page.
- **Ebook**: a page for each part, chapter, and page of matter, a table of contents, notes at the end linked both ways, and an id that stays the same across compiles. **Cover** takes a PNG or JPEG picture of up to 20 MB, kept with the project.
- **Web page**: one `.html` file with its stylesheet inside and no scripts, with linked contents and notes. Printed, each chapter starts a new page.
- **Markdown**: the text as written, with open notes as footnotes.

### Preview and the check before compiling

![The check before compiling: an item left out, a scene with no words, and open notes](images/compile-check.png)

**Preview** shows the book as the profile sets it, before anything is written.

**Compile…** looks over the book first, and lists what may not be meant to go out: items left out of the compile, scenes with no words, items with no title where the profile prints one, open notes, tracked changes not yet accepted or rejected, unknown words, links to notes that are not there, and pictures whose file is gone. Click a line to open that item, **Back** to return, or **Compile anyway…**. Nothing in the list stops a compile. Afterwards the notice names the file and how many chapters and words went in.

### Footnotes

Right-click a folder of notes for **Compile as footnotes**; it is on for the **Footnotes** folder. A link to such a note becomes a footnote holding the note's opening, up to its first heading: `fast[[Smith 1990]]` puts the number after "fast". It is a real footnote in Word, a note at the end in the ebook and the web page, and `[^1]` in Markdown. Every other link prints as its words.

### Markdown in and out

- **Project** → **Markdown folder…** writes the whole project as Markdown files: every scene in reading order, every note, and a `README.md` that lists them, to read anywhere or take to another program. Keywords are `tags:`, as Obsidian reads them.
- **Project** → **Import Markdown files…** brings Markdown files in as scenes, taking the title from the front matter (or the file's name) and keywords from `tags:` or `keywords:`.

## The window

- **Three columns**: the library, the page (or the mind map or the outline), and Context. **Ctrl+Alt+B** shows or hides the library and **Ctrl+Alt+I** Context, and the page stays in the middle while they move.
- Drag the edge of a side panel to resize it, and double-click the edge to reset it.
- In a narrow window, Context folds away first, then the library; each comes back over the page from its button. The window is never smaller than 720 × 520.
- **Notices** show for a few seconds at the foot of the window, with **Undo** while it still applies. Saving says nothing.
- **Menus**, under the target in the library: **Project** (Save, Backup, Compile, Import, the exports, Update connections, and Sync once connected), **Settings**, and **Help** (the shortcuts and **About**).
- **Escape** closes or cancels the innermost thing: a menu, a panel over the page, a waiting delete, focus mode, the mind map's filter, the search, or a chosen keyword.
- **Tab** moves through the window in the order it is laid out, and every control shows a ring when it has the focus.

## Keyboard shortcuts

**Ctrl+/** lists every shortcut, and **Ctrl+Shift+P** finds any command with its shortcut.

| Keys | What they do |
| --- | --- |
| **Ctrl+S** | Save |
| **Ctrl+Shift+S** | Snapshot this document |
| **Ctrl+Z** | Undo |
| **Ctrl+Y**, **Ctrl+Shift+Z** | Redo |
| **Ctrl+B**, **Ctrl+I**, **Ctrl+U** | Bold, italic, underline |
| **Ctrl+Shift+X** | Strikethrough |
| **Ctrl+K** | Link |
| **Ctrl+Alt+1** to **6**, **Ctrl+Alt+0** | Heading 1 to 6, body text |
| **Ctrl+E** | Show every Markdown mark, or only where the caret is |
| **Ctrl+F** | Search. On the mind map, the map's filter |
| **Ctrl+Shift+F**, **Ctrl+\\** | Focus mode |
| **Escape** | Close or cancel the innermost thing |
| **Ctrl+1** to **Ctrl+4** | Writing, Mind map, Outline, History |
| **Ctrl+N** | New scene |
| **Ctrl+Shift+N** | New chapter |
| **Ctrl+P** | Go to a scene, chapter, or note by name |
| **Ctrl+Shift+P** | Find a command |
| **Ctrl+Shift+K** | Split the scene at the caret |
| **Ctrl+Shift+M** | Merge the scene with the next one |
| **Ctrl+Enter** | Open the link at the caret; on the mind map, open the chosen scene |
| **Ctrl+O** | Open project |
| **Ctrl+Alt+B** | Show or hide the library |
| **Ctrl+Alt+I** | Show or hide Context |
| **Ctrl+/** | List every shortcut |
| **Tab**, **Shift+Tab** | In a list, nest or un-nest; in a table, the next or previous cell |
| **Alt+Enter**, **Alt+Shift+Enter** | In a table, add a row or a column |

## What it does not do

- **Other systems.** It runs on Windows and on Debian and Ubuntu. macOS, iOS, Android, and the web are not supported.
- **No network.** There are no accounts, no server, no automatic updates, and no assistance that sends your text anywhere. Sync needs git installed.
- **Not in the program:** grammar checking, two people editing at once, PDF output, print-on-demand, math or diagram engines, and comments written as `<!-- -->` or `%%`.
- **No fields read from your text.** Context and notes are free text: nothing reads "Goal:" or a date out of them.
- **Two kinds of undo.** **Ctrl+Z** undoes text, merges, and splits. Moving to the trash, dragging, additions on the map, and keyword renames are undone from the notice's **Undo**, which goes when another notice replaces it. A new keyword, a status change, or a rename has no undo.
- **Diagnostics count; they do not read.** Single quotation marks and dashes are not counted as dialogue, a first-person scene names no note, abbreviations such as "Mr." end a sentence early, and the thresholds are fixed.
- **Pictures in a Markdown export** keep their line as written (`../attachments/…`), which finds the picture from the project's files, not from the exported file.
- **The context box** has no live preview, Markdown keys, or spelling, and its links are not clickable.
- **The Windows installer is not signed yet**, so Windows may warn on its first run.
