# Homestead

A writing app for novels and series. Plan the book, write it scene by scene, revise it, and compile it, all on your own computer. No account is needed, and nothing leaves your machine unless you choose to sync.

![Writing a scene: the library on the left, the page in the middle, and the scene's context on the right](documentation/images/writing.png)

## What you can do

- **Write in Markdown that reads like a book**, with the marks showing only where the caret is, a page you set up your way, and a focus mode.
- **Organize the book** in a library of books, parts, chapters, and scenes, each with a status, keywords, and a color, and see it as a mind map or an outline.
- **Keep notes beside the book** for people, places, and research, linked from the text with `[[links]]`.
- **Say what each part is for.** Every scene, chapter, and book has a context, kept at the top of its file, and **Copy context** puts it on the clipboard.
- **Revise** with notes and highlights on the text, tracked changes, spelling, review marks for filler words and repeats, and snapshots to compare.
- **Keep track** with word targets, a deadline, and saved filters.
- **Never lose work.** Autosave, snapshots, and backups, and every scene is a plain Markdown file any editor can open.
- **Compile** a book to Word, an ebook, a web page, or Markdown, with a title page, contents, and footnotes.
- **Sync if you want to**, through git, with any host you choose.

![The mind map: the book in the middle, its chapters and scenes branching out](documentation/images/mind-map.png)

![Revising a scene: review marks on the text, and its notes in the Notes tab on the right](documentation/images/revising.png)

## Try it

Homestead comes with a sample book, *The Tide Keeper*. The first time it runs, the program copies the book to a `Homestead` folder in your Documents, and **Open the sample** on the welcome screen opens it. Its **Guide** folder walks through every feature, from the basics to compiling. The portable zip has the book in the `sample` folder beside the program, and the repository in [`documentation/sample`](documentation/sample/The-Tide-Keeper.homestead).

## Download

Homestead runs on **Windows 10 and 11** and on **Debian and Ubuntu**. Download the latest release from the [Releases page](https://github.com/jjdias/homestead/releases): an MSI installer and a portable zip for Windows, and a `.deb` for Linux, with a checksum for each file. The repository is private, so downloading needs a GitHub account with access to it.

## Build from source

You need [Rust](https://www.rust-lang.org/tools/install) (stable, 1.89 or later). On Windows, also the [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/); on Debian or Ubuntu, `sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libxdo-dev libayatana-appindicator3-dev`. Then:

```bash
cargo run -p homestead-desktop
```

## Documentation

- [The guide](documentation/GUIDE.md): every feature and how to use it, with screenshots
- [How a project is stored](documentation/PROJECT_FORMAT.md)
- For contributors: [architecture](documentation/ARCHITECTURE.md) and [releasing](documentation/RELEASING.md)

## License

Homestead is not under a license yet: all rights are reserved, and no one may copy, change, or share it without permission. Spelling uses the `spellbook` crate (MPL-2.0) and the Hunspell English (US) dictionary, under its own permissive license: see [`crates/spellcheck/dictionaries/`](crates/spellcheck/dictionaries/README.md). Each package has a `licenses` folder with every license and a notice of the libraries it is built from.
