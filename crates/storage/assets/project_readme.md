# What these files are

This folder is a book project made with Homestead. You do not need that program to read it.

- `manuscript/` holds the book: one Markdown file for each scene, and for each chapter, part, and book. Open any of them in a Markdown editor such as Obsidian, Typora, or iA Writer, or in any text editor.
- `notes/` holds the notes about the book: people, places, research. One Markdown file for each note and each folder of notes.
- `binder.json` says what order everything comes in, and which chapter, book, or folder each item belongs to. The lines are in reading order.
- `mindmap.json`, when there is one, holds the mind map's ideas and lines.
- `project.json` holds the title and the settings that go with the book.
- `templates/` holds the templates for new notes.
- `attachments/` holds pictures and other files added to notes.
- `.local/` belongs to one computer: window layout, writing sessions, snapshots, and backups. It is not part of the book and is not shared.

Each file starts with its details between two `---` lines (its title, context, status, keywords), then its text.

In the text, a link to a note is `[[its title]]`. A note on a passage is `{==the passage==}{>>the note<<}`, and a highlight is `{==the passage==}`, with its color after it as `{.green}` when it is not yellow (CriticMarkup).
