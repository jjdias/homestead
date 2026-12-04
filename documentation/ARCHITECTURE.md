# Architecture

Homestead is a Cargo workspace. Application logic lives in crates under `crates/`. The Dioxus desktop shell in `apps/desktop` is a thin launcher.

The architecture is local-first: a usable writing app never depends on a network.

```text
Dioxus UI
    → editor session, binder, compile input
        → project folder (*.homestead): Markdown and JSON files, with a SQLite cache in .local/
```

Compile (Markdown / DOCX) reads the binder and `documents` table. It does not go through the page's editor.

```text
Binder + stored documents → homestead-export → .md / .docx on disk
```

## Crates that run

| Crate | Responsibility |
| --- | --- |
| `homestead-core` | IDs, timestamps, errors, events, autosave debounce, format version |
| `homestead-document` | Block document model, JSON, restricted HTML interchange, text comparison between two versions, tracked changes |
| `homestead-editor` | Session, undo/redo, the page's text applied as blocks, counts |
| `homestead-project` | Binder tree, with the manuscript and the notes, each item's free context and its summary, settings, drag-and-drop, trash/restore |
| `homestead-manuscript` | Book/chapter/scene outline |
| `homestead-templates` | Blank novel seed and the first note templates |
| `homestead-storage` | The project folder: Markdown and JSON files as the project, a SQLite cache beside them, snapshots, backups, and restore; the project exported as a folder of Markdown, and Markdown brought in; each item's connected list (`connected.rs`), written at the top of its file and shown in Context |
| `homestead-search` | In-memory full-text index of manuscript text, rebuilt from SQLite when a project opens |
| `homestead-diagnostics` | The counts and checks made on a scene's text. No dependencies |
| `homestead-context` | A scene's context: the scene, where it sits, the scenes around it, and the notes linked to it or to what it is in, or mentioned in its text; as Markdown, capped to a length. Reads the model crates only, not the window or the files |
| `homestead-format` | A scene or a note as a Markdown file with front matter, and back; the same Markdown for the page, export, and import; `[[Title]]` links. See [PROJECT_FORMAT.md](PROJECT_FORMAT.md) |
| `homestead-spellcheck` | Checks words against a Hunspell dictionary (English US is compiled in) and the project's own words; suggests replacements. No network |
| `homestead-synchronization` | Merging two copies of a project by paragraph and by field, and sync through the `git` program. See [the guide](GUIDE.md#sync-between-computers) |
| `homestead-export` | Manuscript compile to Markdown (with the format crate's writer) and DOCX, with links to notes in footnote folders as footnotes |
| `homestead-ui` | Workspace UI |
| `homestead-desktop` | Native window |

Notes are binder items under the Notes root, each a Markdown file in `notes/`, as scenes are in `manuscript/`. Every item's file begins with its context and what it is connected to, for any reader, an AI among them: the connected list is the program's, worked out by `homestead_storage::connected` from the item, its text's links, and the binder, and kept current by the head fingerprint of each file, by opening a project, and by **Update connections**. Both are rows in the cache too. A file added to a note is copied into `attachments/`. Search is not stored: the Tantivy index is memory only.

Inline comments, links, code blocks, and scene breaks are fields on the document JSON. A note sits on text runs (`marks.comment`, with `comment_kind` and `comment_resolved`), and so does a highlight (`marks.highlight`). `Document::review_items` lists them, joining neighboring runs that carry the same note. Tracked changes are the difference between the document and a baseline copy kept in `tracking_baselines`; nothing about them is stored in the document.

## Data flow

1. The UI holds a `StudioState` with an optional `ProjectStore`. The files in the project folder are the project. The store also holds a SQLite cache in `.local/`, filled from the files when the project opens. Every save writes the file first and the cache second.
2. Opening a scene loads JSON into an `EditorSession` wrapping a `Document`. Saved JSON is the block model, including links, code blocks, scene breaks, and inline comments. The page is a Markdown editor: CodeMirror 6, built from `crates/ui/codemirror` into one file the program carries (`crates/ui/assets/codemirror.js`), with nothing loaded from the network. Its JavaScript has its own tests (`npm test` there, with Node's runner and a stand-in for the editor view), and CI runs them and checks that the committed bundle is the one its sources make. It shows the scene as the format crate writes it in Markdown, and every change is read back through the format crate's Markdown reader onto that JSON, keeping the blocks' ids.
3. Typing updates the session; idle autosave, blur, scene change, and Ctrl+S write JSON back through `ProjectStore`. A save also updates the in-memory search index.
4. Binder moves and trash update `binder_nodes` (parent, `sort_index`, `label`, `color`, `deleted_at`, `restore_parent_id`). A note's links are its `links`, on the same row. Emptying trash clears notes' links to what it deleted and drops a deleted book's word target.
5. History restore either replaces one document from `snapshots` or copies a `.local/backups/*.sqlite` into the cache and writes the files again from it. That SQLite copy does not include `attachments/`.
6. Compile loads documents, walks the chosen book, and writes a file the user chooses. Which book is compiled, and how today and the sitting follow that book, is in [PROJECT_FORMAT.md](PROJECT_FORMAT.md).

## Non-negotiables

- The UI never owns the document schema.
- Saving is safe against a crash: each file is written whole and renamed into place, and cache writes are transactional. Backups copy SQLite via the backup API.
- Sync, merge, and export work on the same document model as the editor.
- Offline writing stays complete if a future optional sync service is unused or unavailable.
- There is no account gate and no separate “community vs restricted” feature split in the core.

## How the work is done

- Add function, keep the code short, and take on no technical debt. When a feature replaces something, remove what it replaced in the same change, and leave no code that only a test uses.
- No compatibility with earlier versions. When the format changes, do not write a conversion: refuse the old format with a clear message.
- No performance testing for now: measure only what is seen to be slow. Add no query, index rebuild, or compile pass to a path that runs on every keystroke or autosave.

[GUIDE.md](GUIDE.md) says what the program does and how to use it, and [PROJECT_FORMAT.md](PROJECT_FORMAT.md) the on-disk layout.
