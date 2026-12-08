use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Instant, SystemTime};

use homestead_document::{
    accept_change, compare_documents, BlockKind, reject_change, tracked_changes, Document, DocumentDiff,
    NavItem, NoteKind, ReviewItem, ReviewKind, ReviewTarget, TrackedChange,
};
use homestead_diagnostics::{
    findings, mentions, scene_facts, typical_words, BookContext, Finding, Mention, SceneFacts,
};
use homestead_core::{autosave_due, autosave_wait, local_day, Id, Timestamp, PRODUCT_NAME};
use homestead_editor::EditorSession;
use homestead_manuscript::{book_outline_words, outline_rows};
use homestead_project::{
    binder_color_hex, format_elapsed, keyword_covers, normalize_binder_color, MindMap, same_keyword, KeywordQuery, KeywordRow, KeywordSort, pace, tidy_keyword, BinderNode, BinderTree, NodeKind, Pace, PanelLayout,
    DropPlace, KeepPlace, MarkdownOptions, NotesOrder, PageStyle, ProjectMeta, ProseFont, SavedFilter, StoredSession, Theme, TrashSide,
};
use homestead_search::ManuscriptIndex;
use homestead_spellcheck::{
    available_dictionaries, name_words, normalize_word, replace_in_document, DictionaryInfo,
    Speller, UnknownWord,
};
use homestead_synchronization::git::{self, Revision, SyncReport, SyncStatus};
use homestead_storage::{scene_document, BackupInfo, ProjectStore, SetAside, SnapshotInfo};

mod compile;
mod maplinks;
mod restructure;
mod side;
mod tabs;

pub use side::SidePage;

pub use compile::{CheckFinding, CompileCheck};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceMode {
    Writing,
    MindMap,
    Outliner,
    History,
}

impl WorkspaceMode {
    /// The activity bar's order, which Ctrl+1 to Ctrl+4 follow.
    pub const ALL: [WorkspaceMode; 4] = [WorkspaceMode::Writing, WorkspaceMode::MindMap, WorkspaceMode::Outliner, WorkspaceMode::History];

    /// The views listed in the library under "Views", on the Notes tab.
    /// The page opens from a scene or a note, and History from the
    /// Project menu, Context's snapshots, or its shortcut.
    pub const LIBRARY_VIEWS: [WorkspaceMode; 2] = [WorkspaceMode::MindMap, WorkspaceMode::Outliner];

    /// The scene list is beside the page in Writing, and in History, which
    /// is about the scene chosen there. The mind map and the outliner show the
    /// scenes themselves; the library is in every mode.
    pub fn shows_binder(self) -> bool {
        matches!(self, Self::Writing | Self::History)
    }

    /// Context shows the item being written, or the node chosen on the
    /// mind map or in the outline.
    pub fn shows_inspector(self) -> bool {
        matches!(self, Self::Writing | Self::MindMap | Self::Outliner)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Writing => "Writing",
            Self::MindMap => "Mind map",
            Self::Outliner => "Outline",
            Self::History => "History",
        }
    }
}

/// The mind map's layout by links, with the items and links it was worked
/// out from.
type GraphCache = (Vec<crate::mindmap::graph::GraphItem>, Vec<crate::mindmap::MapLink>, crate::mindmap::graph::GraphLayout);

/// A note that reaches an item itself: its id, its title, and whether the
/// link is one to take away.
pub type OwnLink = (Id, String, bool);

/// A note that reaches an item through what it is in: its id, its title,
/// and the title of what it is linked to.
pub type InheritedLink = (Id, String, String);

/// One row of the binder: a book, part, chapter, folder, or scene, with
/// what the row shows of it.
#[derive(Clone, Debug, PartialEq)]
pub struct BinderRow {
    pub id: Id,
    pub depth: u32,
    pub kind: NodeKind,
    pub title: String,
    pub has_children: bool,
    pub collapsed: bool,
    /// A scene's status; empty for the rest.
    pub status: String,
    /// Its keywords, each with its color's hex, or `""` for none.
    pub keywords: Vec<(String, String)>,
    /// Compile leaves it out, by itself or with what it is in.
    pub left_out: bool,
    /// For what holds scenes: how many it holds, and how many are final.
    pub scenes: usize,
    pub finished: usize,
    /// For a scene: its words and characters, for its ring's tooltip.
    pub words: u32,
    pub characters: u32,
    /// For a note: how many of its tasks are open.
    pub open_tasks: u32,
    /// Under Notes: whether it is compiled with the book, as footnotes.
    /// `None` elsewhere.
    pub compiles: Option<bool>,
    /// Its own color's hex, or `""` for none. Under Notes the row's dot is
    /// this color, in place of its keywords'.
    pub color: String,
}

/// A binder search: does the item, or something in it, match the words, by
/// its title, label, status, keywords, or text (`hits`, from the index)?
pub(crate) fn binder_matches(tree: &BinderTree, id: Id, query: &str, hits: &HashSet<Id>) -> bool {
    if query.trim().is_empty() {
        return true;
    }
    let Some(node) = tree.get(id) else {
        return false;
    };
    if homestead_search::matches_query(&node.title, query)
        || homestead_search::matches_query(&node.label, query)
        || homestead_search::matches_query(&node.status, query)
        || node.keywords.iter().any(|word| homestead_search::matches_query(word, query))
    {
        return true;
    }
    if node.document_id.is_some_and(|document_id| hits.contains(&document_id)) {
        return true;
    }
    tree.children(Some(id)).iter().any(|child| binder_matches(tree, child.id, query, hits))
}

/// How many notes the Notes tab lists as opened last.
const RECENT_NOTES: usize = 5;

/// What the library shows: the book, with only what writing it needs, or
/// the notes, with the views, keywords, and trash. One at a time, so the
/// panel stays quiet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibraryTab {
    #[default]
    Book,
    Notes,
}

/// A part of the library's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibrarySection {
    /// The books, parts, chapters, and scenes, and + Add.
    Manuscript,
    /// The saved filters, which narrow the scene list.
    Filters,
    /// Pinned, Recent, and the notes in their folders.
    Notes,
    Views,
    Keywords,
    /// The notes' trash.
    Trash,
    /// The book's trash: trashed books, parts, chapters, folders, and scenes.
    BookTrash,
}

impl LibraryTab {
    /// What the library lists, in order: the tab's sections, or all of
    /// them in one list.
    pub fn sections(self, one_list: bool) -> Vec<LibrarySection> {
        use LibrarySection::*;
        let book = [Manuscript, Filters, BookTrash];
        let notes = [Notes, Views, Keywords, Trash];
        match (one_list, self) {
            (true, _) => book.into_iter().chain(notes).collect(),
            (false, LibraryTab::Book) => book.to_vec(),
            (false, LibraryTab::Notes) => notes.to_vec(),
        }
    }
}

/// A menu or small panel opened from the top bar or the status bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameMenu {
    Project,
    Settings,
    /// Shortcuts and the version, from the binder's Help menu.
    Help,
    Goals,
    /// The paragraph style menu on the format toolbar.
    Heading,
    /// The format toolbar's less common marks.
    More,
    /// The binder's Book, Part, and Folder.
    Add,
    /// What the mind map shows.
    MapShow,
    /// The form for a new saved filter.
    Filter,
}

/// What the status line's Undo button can take back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UndoOffer {
    /// The last merge or split, through Ctrl+Z.
    Structure,
    /// An item moved (to the trash, or by dragging), put back where it
    /// was.
    PutBack { id: Id, parent: Id, after: Option<Id>, reopen: bool },
    /// An item added on the mind map, moved to the trash again.
    Added { id: Id },
    /// A keyword renamed or merged, from `StudioState::keyword_undo`.
    Keywords,
}

/// The binder's keywords before a rename, to put back with Undo.
#[derive(Clone, Debug)]
pub struct KeywordSnapshot {
    items: Vec<(Id, Vec<String>)>,
    keywords: Vec<homestead_project::Keyword>,
    filters: Vec<SavedFilter>,
    chosen: Option<String>,
    notes_chosen: Option<String>,
}

/// A book, part, chapter, folder, or scene the Go to box can open.
#[derive(Clone, Debug, PartialEq)]
pub struct QuickMatch {
    pub id: Id,
    pub kind: NodeKind,
    pub title: String,
    /// What it is in: "Book One › Chapter 2".
    pub place: String,
}

/// Where a right-click opened the menu of a binder item, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemMenu {
    pub id: Id,
    pub x: f64,
    pub y: f64,
}

/// A review tab of the right panel, after Context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewTab {
    Notes,
    Changes,
    Spelling,
    /// The scene's headings, links, and notes, to jump to.
    Navigate,
    /// For a note: what links to it.
    LinkedHere,
}

impl ReviewTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::Notes => "Notes",
            Self::Changes => "Changes",
            Self::Spelling => "Spelling",
            Self::Navigate => "Navigate",
            Self::LinkedHere => "Linked here",
        }
    }

    /// The review tab the right panel shows: the one chosen while it has
    /// something in it; else none, for Context, when there is a Context
    /// tab; else the first that has something. `None` without Context is
    /// a note with nothing to review.
    pub fn side_shown(chosen: Option<ReviewTab>, available: &[ReviewTab], context: bool) -> Option<ReviewTab> {
        chosen
            .filter(|tab| available.contains(tab))
            .or_else(|| if context { None } else { available.first().copied() })
    }
}

/// An item that links to a note: by a `[[link]]` in its text or context,
/// or, with `from_context`, by the note being linked to it from its Context.
#[derive(Clone, Debug, PartialEq)]
pub struct Backlink {
    pub id: Id,
    /// Where it is: "Book / Chapter / Scene", or "Folder / Note".
    pub caption: String,
    pub from_context: bool,
}

/// A note a `[[link]]` can name, as the page is told of it: its title, its
/// tip, its other names, and its headings, for `[[Note#Heading]]`.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkTarget {
    pub title: String,
    pub tip: String,
    /// The folder it is in, and the start of its text, for a link's card.
    pub folder: String,
    pub start: String,
    pub aliases: Vec<String>,
    pub headings: Vec<String>,
    /// What the open text's embeds show of it, as Markdown: by the heading
    /// in lowercase, "" for the whole note. Only for a note it embeds, and
    /// not for the open note itself.
    pub embeds: Vec<(String, String)>,
}

/// A document's headings, in order, as their text; an empty one is kept,
/// so a heading being retyped keeps its place.
fn headings_of(document: &homestead_document::Document) -> Vec<String> {
    document
        .blocks
        .iter()
        .filter(|block| matches!(block.kind, BlockKind::Heading { .. }))
        .map(|block| block.plain_text().trim().to_string())
        .collect()
}

/// The start of a text, for a link's card: its first lines, up to about
/// 400 characters, cut at a word.
fn opening_of(text: &str) -> String {
    const ENOUGH: usize = 400;
    let mut out = String::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if !out.is_empty() {
            out.push('\n');
        }
        let room = ENOUGH.saturating_sub(out.chars().count());
        if line.chars().count() <= room {
            out.push_str(line);
            continue;
        }
        let cut: String = line.chars().take(room).collect();
        let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(kept, _)| kept).trim_end();
        out.push_str(cut);
        out.push('…');
        break;
    }
    out
}

/// A session's text as the Markdown page shows it: what the Markdown export
/// writes, without its last line end, and nothing for an empty text.
pub(crate) fn markdown_of(session: &EditorSession) -> String {
    let blocks = &session.document().blocks;
    let empty = blocks
        .iter()
        .all(|block| matches!(&block.kind, BlockKind::Paragraph { inlines } if inlines.iter().all(|inline| inline.text.is_empty())));
    if empty {
        return String::new();
    }
    let mut text = homestead_format::blocks_to_markdown(blocks);
    if text.ends_with('\n') {
        text.pop();
    }
    text
}

/// The one heading renamed between two saves of a text, as (old, new): the
/// same headings in the same places but one, whose old name is gone. An
/// added, removed, or moved heading is no rename, nor is one left empty.
fn renamed_heading(before: &[String], after: &[String]) -> Option<(String, String)> {
    if before.len() != after.len() {
        return None;
    }
    let mut changed = before.iter().zip(after).filter(|(was, now)| !homestead_format::same_title(was, now));
    let (old, new) = changed.next()?;
    let gone = !after.iter().any(|heading| homestead_format::same_title(heading, old));
    (changed.next().is_none() && !old.is_empty() && !new.is_empty() && gone).then(|| (old.clone(), new.clone()))
}

/// An item whose text names a note without linking to it: where it is,
/// and the sentence that names it.
#[derive(Clone, Debug, PartialEq)]
pub struct UnlinkedMention {
    pub id: Id,
    pub caption: String,
    pub sentence: String,
}

/// The sentence of `text` that names a note, by the longest of `words`
/// written there as a whole word, capitals as given: the whole title
/// first, and a name before its article. "Tobin" in "The ferry came in.
/// Tobin waited!" gives "Tobin waited!".
fn sentence_naming(text: &str, words: &[&str]) -> Option<String> {
    let whole = |at: usize, word: &str| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    };
    let mut longest_first = words.to_vec();
    longest_first.sort_by_key(|word| std::cmp::Reverse(word.chars().count()));
    let (at, word) = longest_first
        .iter()
        .find_map(|word| text.match_indices(word).find(|(at, _)| whole(*at, word)).map(|(at, _)| (at, *word)))?;
    let ends = ['.', '!', '?', '\n'];
    let start = text[..at].rfind(ends).map(|end| end + 1).unwrap_or(0);
    let end = text[at + word.len()..]
        .find(ends)
        .map(|end| {
            let end = at + word.len() + end;
            // The stop belongs to the sentence; a line break does not.
            if text[end..].starts_with('\n') { end } else { end + 1 }
        })
        .unwrap_or(text.len());
    let sentence: String = text[start..end].trim().chars().take(240).collect();
    Some(sentence)
}

/// A side panel that has folded away in a narrow window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoldedPanel {
    Binder,
    Inspector,
}

/// Rich text pasted on the Markdown page, as Markdown: read as the
/// rich-text page read what was pasted into it, and written as the Markdown
/// export writes it. Only what was copied is read: the fragment a browser
/// or word processor marks, without its styles, scripts, and title. One
/// paragraph comes back as a line, to go into the paragraph pasted in.
pub fn pasted_markdown(html: &str) -> String {
    let fragment = match (html.find("<!--StartFragment-->"), html.find("<!--EndFragment-->")) {
        (Some(start), Some(end)) if start < end => &html[start + "<!--StartFragment-->".len()..end],
        _ => html,
    };
    let mut cleaned = fragment.to_string();
    for tag in ["head", "style", "script", "title", "template"] {
        cleaned = without_element(&cleaned, tag);
    }
    let mut document = Document::new(Id::new());
    document.replace_html(&cleaned);
    let empty = document.blocks.iter().all(|block| {
        matches!(&block.kind, BlockKind::Paragraph { inlines } if inlines.iter().all(|inline| inline.text.trim().is_empty()))
    });
    if empty {
        return String::new();
    }
    homestead_format::blocks_to_markdown(&document.blocks).trim_end_matches('\n').to_string()
}

/// `html` without every `<tag …>…</tag>` and what is in it, whatever the case.
fn without_element(html: &str, tag: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = String::new();
    let mut at = 0;
    while let Some(found) = lower[at..].find(&open) {
        let start = at + found;
        // `<header>` is not `<head>`.
        let next = lower[start + open.len()..].chars().next();
        if next.is_some_and(|ch| ch.is_ascii_alphanumeric()) {
            out.push_str(&html[at..start + open.len()]);
            at = start + open.len();
            continue;
        }
        out.push_str(&html[at..start]);
        at = match lower[start..].find(&close) {
            Some(end) => start + end + close.len(),
            None => html.len(),
        };
    }
    out.push_str(&html[at..]);
    out
}

/// An earlier version of the selected scene that is not a snapshot: the
/// scene at a sync, by its commit, or a version changed outside the program
/// and kept beside the scene's file, by that file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Earlier {
    Sync(String),
    Kept(String),
}

/// One side of a snapshot comparison is always a snapshot. The other is the
/// text on screen, or a second snapshot of the same document.
#[derive(Clone, Debug)]
pub struct SnapshotComparison {
    pub older: String,
    pub newer: String,
    pub diff: DocumentDiff,
}

/// The open document as it was when tracking was turned on. Tracked changes
/// are measured from this copy.
#[derive(Clone, Debug)]
pub struct Tracking {
    pub baseline: Document,
    pub started: Timestamp,
}

impl Tracking {
    pub fn started_label(&self) -> String {
        self.started.inner().format("%Y-%m-%d %H:%M UTC").to_string()
    }
}

/// What diagnostics says about one scene.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneReport {
    pub facts: SceneFacts,
    pub findings: Vec<Finding>,
}

#[derive(Clone)]
pub struct StudioState {
    pub product_name: &'static str,
    pub store: Option<Rc<RefCell<ProjectStore>>>,
    pub meta: Option<ProjectMeta>,
    pub binder: BinderTree,
    pub selected: Option<Id>,
    pub session: Option<EditorSession>,
    pub editor_text: String,
    pub editor_epoch: u64,
    /// The Book tab's search, and the one search of the library in one list.
    pub search: String,
    /// The Notes tab's own search: what is typed there narrows only the notes.
    pub notes_search: String,
    pub manuscript_index: Rc<RefCell<ManuscriptIndex>>,
    /// The map laid out by its links, for the items and links it was
    /// worked out from, so it is worked out again only when they change.
    graph_cache: Rc<RefCell<Option<GraphCache>>>,
    /// For each item with text, the note titles its text links to with
    /// `[[…]]`, in lowercase: filled when the project opens, kept up as the
    /// open text changes, so backlinks never read every file.
    pub link_index: HashMap<Id, Vec<String>>,
    /// The links of each item's text alone, as written, for the connected
    /// list (Phase 15). `link_index` has these and its context's, in lowercase.
    text_links: HashMap<Id, Vec<String>>,
    /// Each text's words and characters, as it was last read or saved, for
    /// the binder's rings; the open scene's are its session's.
    text_sizes: HashMap<Id, (u32, u32)>,
    /// Each text's open tasks, as it was last read or saved, for a note's
    /// row; the open note's are its session's.
    open_tasks: HashMap<Id, u32>,
    /// Each text's headings, as it was last read or saved, for `[[Note#`.
    note_headings: HashMap<Id, Vec<String>>,
    /// The heading a note was just opened at, from a link to it, for the
    /// page to show when it is mounted.
    pub open_at_heading: Option<String>,
    /// The start of each item's text, its first lines, for a link's tip
    /// and its card.
    pub openings: HashMap<Id, String>,
    /// The mind map's text filter: what does not match is dimmed.
    pub map_query: String,
    /// Mind map branches folded, until the program closes.
    pub folded_map: Vec<Id>,
    /// The mind map's zoom: `None` fits the window, a number scales it.
    pub map_zoom: Option<f64>,
    /// The mind map's ideas, lines, and hand-placed nodes (`mindmap.json`).
    pub mindmap: MindMap,
    /// The idea chosen on the mind map; a binder node chosen
    /// there is `selected`, as anywhere.
    pub map_focus: Option<Id>,
    /// The node a line is being drawn from, until the next node clicked.
    pub map_join: Option<Id>,
    /// Where on screen a drag on the map began, to tell it from a click.
    pub map_drag_start: Option<(f64, f64)>,
    /// The book, part, chapter, folder, or trash chosen in the library,
    /// whose scenes the scene list shows.
    pub library_selection: Option<Id>,
    /// The library's tab. Opening a note shows the notes, and opening
    /// anything in the manuscript the book.
    pub library_tab: LibraryTab,
    /// The saved filter chosen in the library, whose matches the scene list
    /// shows in place of a container's scenes.
    pub filter_selection: Option<Id>,
    /// The saved filter the filter form is changing, or `None` for a new one.
    pub editing_filter: Option<Id>,
    /// The keyword the mind map and the outliner are narrowed to, chosen in
    /// their keyword menu.
    pub keyword_filter: Option<String>,
    /// The keyword the notes are narrowed to, chosen in the Notes tab's list
    /// of keywords. The book's list is not narrowed by it.
    pub notes_keyword: Option<String>,
    /// Entries the open scene's text names that it is not linked to, found
    /// when it is opened or saved (`refresh_named_here`).
    pub named_here: Vec<Id>,
    /// The open note's unlinked mentions, looked for when it is opened.
    pub open_note_mentions: Vec<UnlinkedMention>,
    /// The notes opened last, the latest first, until the program closes.
    recent_notes: Vec<Id>,
    /// A note just renamed, its old title, and the message that offers to
    /// keep that title as another name: the offer lasts while it is shown.
    keep_name: Option<(Id, String, String)>,
    /// When each note last changed: its file's time when the project
    /// opened, and the time of each save since.
    note_times: HashMap<Id, SystemTime>,
    /// Suggestions hidden, by scene and entry, until the program closes.
    hidden_named: Vec<(Id, Id)>,
    /// How the library's keyword list is ordered.
    pub keyword_sort: KeywordSort,
    /// Keywords folded in the library's list, whose children are hidden.
    pub folded_keywords: Vec<String>,
    /// The keyword being renamed in the library's list.
    pub renaming_keyword: Option<String>,
    /// A rename that would merge two keywords, waiting for a second Enter.
    confirm_keyword_merge: Option<(String, String)>,
    /// What the last keyword rename changed, for the status line's Undo.
    keyword_undo: Option<KeywordSnapshot>,
    pub mode: WorkspaceMode,
    pub focus_mode: bool,
    pub open_menu: Option<FrameMenu>,
    /// The menu a right-click opened on a library row or a scene card.
    pub item_menu: Option<ItemMenu>,
    /// The library row whose name is being edited.
    pub renaming: Option<Id>,
    /// The window that lists every shortcut.
    pub show_shortcuts: bool,
    /// The Go to box (Ctrl+P) is open.
    pub quick_open: bool,
    /// The box that finds a command (Ctrl+Shift+P) is open.
    pub command_list: bool,
    /// The Compile dialog is open.
    pub compile_open: bool,
    /// What the check before compiling found, shown in the Compile dialog
    /// until the book is compiled or the dialog is closed.
    pub compile_check: Option<compile::CompileCheck>,
    /// The book as one web page, shown in the Compile dialog in place of
    /// the profile while it is open.
    pub compile_preview: Option<String>,
    /// Scenes picked together with Ctrl or Shift in the scene list, for one
    /// action on all of them.
    pub picked: Vec<Id>,
    /// What the Undo button in the status line undoes, with the message it
    /// belongs to: it shows only while that message does.
    undo_offer: Option<(UndoOffer, String)>,
    /// A folded panel shown over the page until it is closed.
    pub overlay: Option<FoldedPanel>,
    /// The right panel's review tab, or `None` for Context.
    pub review_tab: Option<ReviewTab>,
    /// The page beside the main one, a note or another scene, when open.
    pub side: Option<SidePage>,
    /// The main page's tabs: the items opened, in order.
    pub tabs: Vec<Id>,
    /// The sessions of the tabs not shown, each saved, kept as left.
    pub(crate) parked: Vec<SidePage>,
    pub status: String,
    pub new_title: String,
    pub confirm_backup: Option<PathBuf>,
    pub compare_snapshot: Option<Id>,
    pub compare_against: Option<Id>,
    pub compare_changes_only: bool,
    /// An earlier version of the selected scene that is being compared.
    pub compare_revision: Option<Earlier>,
    /// A kept file waiting for a second click to be deleted.
    pub confirm_kept: Option<String>,
    pub show_resolved_notes: bool,
    pub tracking: Option<Tracking>,
    /// What undo puts back besides the text after a merge or a split.
    structure_step: Option<restructure::StructureStep>,
    /// The dictionary in use. `None` while spellcheck is off or before a project is open.
    pub speller: Option<Rc<Speller>>,
    /// The unknown word whose suggestions are on screen.
    pub spell_focus: Option<String>,
    pub show_project_words: bool,
    /// The address typed in to connect the project for sync.
    pub sync_address: String,
    /// A sync is running; the manuscript cannot be edited until it ends.
    pub syncing: bool,
    /// What the last sync could not combine, one line each.
    pub sync_conflicts: Vec<String>,
    /// Goal, conflict, and outcome by binder item.
    /// The outliner shows the diagnostics table instead of the outline.
    pub outliner_diagnostics: bool,
    /// Scene text by document, read when the diagnostics table opens.
    pub diagnostic_texts: Rc<HashMap<Id, String>>,
    pub binder_dirty: bool,
    pub last_edit: Option<Instant>,
    pub session_started: Option<Instant>,
    pub session_baseline: u32,
    pub session_shown_secs: u64,
    pub settings_dirty: bool,
    pub dragging: Option<Id>,
    pub drop_target: Option<Id>,
    /// Where on the binder row under the pointer the dragged item would go.
    pub drop_place: DropPlace,
    pub ignore_next_click: bool,
    pub confirm_empty_trash: bool,
    /// Which trash is chosen: the book's or the notes'. They are one trash
    /// root, so this says which of its two rows was picked.
    pub trash_side: TrashSide,
}

impl Default for StudioState {
    fn default() -> Self {
        Self {
            product_name: PRODUCT_NAME,
            store: None,
            meta: None,
            binder: BinderTree::new(Vec::new()),
            selected: None,
            session: None,
            editor_text: String::new(),
            editor_epoch: 0,
            search: String::new(),
            notes_search: String::new(),
            manuscript_index: Rc::new(RefCell::new(ManuscriptIndex::new())),
            graph_cache: Rc::new(RefCell::new(None)),
            link_index: HashMap::new(),
            text_links: HashMap::new(),
            text_sizes: HashMap::new(),
            open_tasks: HashMap::new(),
            note_headings: HashMap::new(),
            open_at_heading: None,
            openings: HashMap::new(),
            map_query: String::new(),
            folded_map: Vec::new(),
            map_zoom: None,
            mindmap: MindMap::default(),
            map_focus: None,
            map_join: None,
            map_drag_start: None,
            library_selection: None,
            library_tab: LibraryTab::Book,
            open_note_mentions: Vec::new(),
            recent_notes: Vec::new(),
            keep_name: None,
            note_times: HashMap::new(),
            filter_selection: None,
            editing_filter: None,
            keyword_filter: None,
            notes_keyword: None,
            named_here: Vec::new(),
            hidden_named: Vec::new(),
            keyword_sort: KeywordSort::Name,
            folded_keywords: Vec::new(),
            renaming_keyword: None,
            confirm_keyword_merge: None,
            keyword_undo: None,
            mode: WorkspaceMode::Writing,
            focus_mode: false,
            open_menu: None,
            item_menu: None,
            renaming: None,
            show_shortcuts: false,
            quick_open: false,
            command_list: false,
            compile_open: false,
            compile_check: None,
            compile_preview: None,
            picked: Vec::new(),
            undo_offer: None,
            overlay: None,
            review_tab: None,
            side: None,
            tabs: Vec::new(),
            parked: Vec::new(),
            status: "Offline · Local-first".into(),
            new_title: "Untitled Novel".into(),
            confirm_backup: None,
            compare_snapshot: None,
            compare_against: None,
            compare_changes_only: false,
            compare_revision: None,
            confirm_kept: None,
            show_resolved_notes: false,
            tracking: None,
            structure_step: None,
            speller: None,
            spell_focus: None,
            show_project_words: false,
            sync_address: String::new(),
            syncing: false,
            sync_conflicts: Vec::new(),
            outliner_diagnostics: false,
            diagnostic_texts: Rc::new(HashMap::new()),
            binder_dirty: false,
            last_edit: None,
            session_started: None,
            session_baseline: 0,
            session_shown_secs: 0,
            settings_dirty: false,
            dragging: None,
            drop_target: None,
            drop_place: DropPlace::After,
            ignore_next_click: false,
            confirm_empty_trash: false,
            trash_side: TrashSide::Book,
        }
    }
}

impl StudioState {
    pub fn is_open(&self) -> bool {
        self.store.is_some()
    }

    pub fn project_title(&self) -> String {
        self.meta
            .as_ref()
            .map(|meta| meta.title.clone())
            .unwrap_or_else(|| "No project".into())
    }

    pub fn word_count(&self) -> u32 {
        self.session.as_ref().map(EditorSession::word_count).unwrap_or(0)
    }

    pub fn goal(&self) -> u32 {
        let Some(book) = self.compile_book_id() else {
            return self
                .meta
                .as_ref()
                .map(|meta| meta.settings.project_word_goal)
                .unwrap_or(80_000);
        };
        let first = self
            .binder
            .manuscript_books()
            .first()
            .is_some_and(|node| node.id == book);
        self.meta
            .as_ref()
            .map(|meta| meta.settings.goal_for_book(book, first))
            .unwrap_or(80_000)
    }

    /// The book Markdown and DOCX export, and the book whose words and target are shown.
    pub fn compile_book_id(&self) -> Option<Id> {
        let books = self.binder.manuscript_books();
        if let Some(stored) = self
            .meta
            .as_ref()
            .and_then(|meta| meta.settings.compile_book_id)
        {
            if books.iter().any(|book| book.id == stored) {
                return Some(stored);
            }
        }
        books.first().map(|book| book.id)
    }

    pub fn compile_book_title(&self) -> String {
        self.compile_book_id()
            .and_then(|id| self.binder.get(id))
            .map(|node| node.title.clone())
            .unwrap_or_else(|| "Project".into())
    }

    pub fn compile_book_word_count(&self) -> u32 {
        let Some(book) = self.compile_book_id() else {
            return 0;
        };
        self.outline_words(book, true)
    }

    pub fn current_book_words_today(&self) -> u32 {
        let Some(book) = self.compile_book_id() else {
            return 0;
        };
        let words = self.outline_words(book, true);
        self.meta
            .as_ref()
            .map(|meta| meta.settings.writing.words_today_for_book(book, words))
            .unwrap_or(0)
    }

    pub fn current_book_words_this_session(&self) -> u32 {
        let Some(book) = self.compile_book_id() else {
            return 0;
        };
        let words = self.outline_words(book, true);
        self.meta
            .as_ref()
            .map(|meta| meta.settings.writing.session_words_for_book(book, words))
            .unwrap_or(0)
    }

    fn outline_words(&self, book: Id, include_open_edits: bool) -> u32 {
        // One query for the stored counts, not one for each scene.
        let stored = self.store.as_ref().map(|store| store.borrow().document_word_counts()).unwrap_or_default();
        let open = self
            .session
            .as_ref()
            .filter(|_| include_open_edits)
            .map(|session| (session.document_id(), session.word_count()));
        book_outline_words(&self.binder, book, |id| match open {
            Some((open_id, words)) if open_id == id => words,
            _ => stored.get(&id).copied().unwrap_or(0),
        })
    }

    fn book_outline_counts(&self, include_open_edits: bool) -> Vec<(Id, u32)> {
        self.binder
            .manuscript_books()
            .iter()
            .map(|book| (book.id, self.outline_words(book.id, include_open_edits)))
            .collect()
    }

    pub fn manuscript_book_choices(&self) -> Vec<(Id, String)> {
        self.binder
            .manuscript_books()
            .into_iter()
            .map(|node| (node.id, node.title.clone()))
            .collect()
    }

    /// The book the binder, mind map, outliner, and search are limited to.
    /// None means the whole series is on screen. Compile still uses [`Self::compile_book_id`].
    pub fn series_scope(&self) -> Option<Id> {
        let show_all = self
            .meta
            .as_ref()
            .map(|meta| meta.settings.show_whole_series)
            .unwrap_or(true);
        if show_all {
            None
        } else {
            self.compile_book_id()
        }
    }

    /// Whole series shows every book and leaves the compile book unchanged.
    /// Choosing a book focuses that book in the filter, the compile menu, and the status bar.
    pub fn set_series_scope(&mut self, book: Option<Id>) {
        match book {
            None => self.set_show_whole_series(true),
            Some(id) => self.set_compile_book(id),
        }
    }

    pub fn set_compile_book(&mut self, id: Id) {
        self.flush_editor();
        self.remember_compile_book(id);
        self.set_show_whole_series(false);
    }

    /// A scene in the current book, or the first scene in the manuscript.
    fn opening_scene(&self) -> Option<Id> {
        let in_current_book = self.compile_book_id().and_then(|book| {
            self.binder.nodes.iter().find(|node| {
                node.kind == NodeKind::Scene
                    && !self.binder.is_in_trash(node.id)
                    && self.binder.book_of(node.id) == Some(book)
            })
        });
        in_current_book
            .or_else(|| {
                self.binder.nodes.iter().find(|node| {
                    node.kind == NodeKind::Scene && !self.binder.is_in_trash(node.id)
                })
            })
            .map(|node| node.id)
    }

    /// Point compile and the status bar at the book that contains `id`, without changing the series view.
    fn adopt_book_of(&mut self, id: Id) {
        if let Some(book) = self.binder.book_of(id) {
            self.remember_compile_book(book);
        }
    }

    fn remember_compile_book(&mut self, id: Id) {
        if !self
            .binder
            .manuscript_books()
            .iter()
            .any(|book| book.id == id)
        {
            return;
        }
        let changed = self.meta.as_mut().is_some_and(|meta| {
            if meta.settings.compile_book_id == Some(id) {
                return false;
            }
            meta.settings.compile_book_id = Some(id);
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
        let needs_baseline = self.meta.as_ref().is_none_or(|meta| {
            meta.settings
                .writing
                .books
                .iter()
                .find(|book| book.book_id == id)
                .map(|book| book.day != local_day() || book.session_baseline.is_none())
                .unwrap_or(true)
        });
        if needs_baseline {
            self.track_compile_book(id);
        }
    }

    fn track_compile_book(&mut self, id: Id) {
        let words = self.outline_words(id, false);
        let today = local_day();
        let Some(meta) = &mut self.meta else {
            return;
        };
        let before = meta.settings.writing.clone();
        meta.settings.writing.track_book(id, &today, words);
        if meta.settings.writing != before {
            meta.touch();
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    fn set_show_whole_series(&mut self, show: bool) {
        let changed = self.meta.as_mut().is_some_and(|meta| {
            if meta.settings.show_whole_series == show {
                return false;
            }
            meta.settings.show_whole_series = show;
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    fn document_words(&self, id: Id, include_open_edits: bool) -> u32 {
        if include_open_edits {
            if let Some(session) = &self.session {
                if session.document_id() == id {
                    return session.word_count();
                }
            }
        }
        self.store
            .as_ref()
            .map(|store| store.borrow().document_word_count(id))
            .unwrap_or(0)
    }

    pub fn daily_goal(&self) -> u32 {
        self.meta
            .as_ref()
            .map(|meta| meta.settings.daily_word_goal)
            .unwrap_or(500)
    }

    pub fn session_elapsed_secs(&self) -> u64 {
        self.session_started
            .map(|start| start.elapsed().as_secs())
            .unwrap_or(0)
    }

    pub fn stored_sessions(&self) -> Vec<StoredSession> {
        let mut sessions = self
            .meta
            .as_ref()
            .map(|meta| meta.settings.writing.sessions.clone())
            .unwrap_or_default();
        sessions.reverse();
        sessions
    }

    pub fn set_daily_goal(&mut self, goal: u32) {
        let changed = self.meta.as_mut().is_some_and(|meta| {
            if meta.settings.daily_word_goal == goal {
                return false;
            }
            meta.settings.daily_word_goal = goal;
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    pub fn panel_layout(&self) -> PanelLayout {
        self.meta
            .as_ref()
            .map(|meta| meta.settings.layout.clamp())
            .unwrap_or_default()
    }

    pub fn store_layout(&mut self, layout: PanelLayout) {
        let layout = layout.clamp();
        let changed = self.meta.as_mut().is_some_and(|meta| {
            if meta.settings.layout == layout {
                return false;
            }
            meta.settings.layout = layout;
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    pub fn theme(&self) -> Theme {
        self.meta
            .as_ref()
            .map(|meta| meta.settings.theme)
            .unwrap_or_default()
    }

    pub fn prose_font(&self) -> ProseFont {
        self.meta
            .as_ref()
            .map(|meta| meta.settings.prose_font)
            .unwrap_or_default()
    }

    pub fn page_style(&self) -> PageStyle {
        self.meta
            .as_ref()
            .map(|meta| meta.settings.page)
            .unwrap_or_default()
    }

    /// Set how the page looks while writing, kept within its limits. It is
    /// this computer's choice, saved with the font and theme.
    pub fn set_page_style(&mut self, style: PageStyle) {
        let style = style.clamp();
        let changed = self.meta.as_mut().is_some_and(|meta| {
            if meta.settings.page == style {
                return false;
            }
            meta.settings.page = style;
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    pub fn keep_place(&self) -> KeepPlace {
        self.meta
            .as_ref()
            .map(|meta| meta.settings.keep_place)
            .unwrap_or_default()
    }

    pub fn markdown_options(&self) -> MarkdownOptions {
        self.meta
            .as_ref()
            .map(|meta| meta.settings.markdown)
            .unwrap_or_default()
    }

    /// Source mode, smart typography, and pairing, saved in the project.
    pub fn set_markdown_options(&mut self, options: MarkdownOptions) {
        let changed = self.meta.as_mut().is_some_and(|meta| {
            if meta.settings.markdown == options {
                return false;
            }
            meta.settings.markdown = options;
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    /// Show every Markdown mark, or only those where the caret is.
    pub fn toggle_source_mode(&mut self) {
        let mut options = self.markdown_options();
        options.source_mode = !options.source_mode;
        self.set_markdown_options(options);
        self.status = if options.source_mode {
            "Source mode: every Markdown mark shows.".into()
        } else {
            "Live preview: marks show where the caret is.".into()
        };
    }

    /// Fixed scrolling, the line marker, and fading: this computer's choice.
    /// Whether the page shows the review marks.
    pub fn review_marks(&self) -> bool {
        self.meta.as_ref().is_some_and(|meta| meta.settings.review_marks)
    }

    pub fn set_review_marks(&mut self, on: bool) {
        let changed = self.meta.as_mut().is_some_and(|meta| {
            if meta.settings.review_marks == on {
                return false;
            }
            meta.settings.review_marks = on;
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    /// The filler words review marks: the built-in ones as this project
    /// changed them.
    pub fn filler_words(&self) -> Vec<String> {
        self.meta.as_ref().map(|meta| meta.settings.review.filler()).unwrap_or_else(|| homestead_project::ReviewWords::default().filler())
    }

    /// Make the filler words `list`, one word or phrase to a line.
    pub fn set_filler_words(&mut self, list: &str) {
        let next = homestead_project::ReviewWords::from_list(list);
        let changed = self.meta.as_mut().is_some_and(|meta| {
            if meta.settings.review == next {
                return false;
            }
            meta.settings.review = next;
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    pub fn set_keep_place(&mut self, keep: KeepPlace) {
        let changed = self.meta.as_mut().is_some_and(|meta| {
            if meta.settings.keep_place == keep {
                return false;
            }
            meta.settings.keep_place = keep;
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    /// Whether the library shows the book and the notes in one list.
    pub fn library_one_list(&self) -> bool {
        self.meta.as_ref().is_some_and(|meta| meta.settings.library_one_list)
    }

    pub fn set_library_one_list(&mut self, one_list: bool) {
        let changed = self.meta.as_mut().is_some_and(|meta| {
            if meta.settings.library_one_list == one_list {
                return false;
            }
            meta.settings.library_one_list = one_list;
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    pub fn set_prose_font(&mut self, font: ProseFont) {
        let changed = self.meta.as_mut().is_some_and(|meta| {
            if meta.settings.prose_font == font {
                return false;
            }
            meta.settings.prose_font = font;
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    pub fn set_theme(&mut self, theme: Theme) {
        let changed = self.meta.as_mut().is_some_and(|meta| {
            if meta.settings.theme == theme {
                return false;
            }
            meta.settings.theme = theme;
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    pub fn set_project_goal(&mut self, goal: u32) {
        let changed = self.meta.as_mut().is_some_and(|meta| {
            if meta.settings.project_word_goal == goal {
                return false;
            }
            meta.settings.project_word_goal = goal;
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    /// The current book's deadline, as `YYYY-MM-DD`.
    pub fn compile_book_deadline(&self) -> Option<String> {
        let book = self.compile_book_id()?;
        self.meta
            .as_ref()?
            .settings
            .deadline_for_book(book)
            .map(str::to_string)
    }

    /// Set or clear the current book's deadline. It goes with the book's
    /// target in `project.json`, so every machine sees it.
    pub fn set_compile_book_deadline(&mut self, deadline: Option<String>) {
        let Some(book) = self.compile_book_id() else {
            self.status = "Add a book to give it a deadline.".into();
            return;
        };
        let deadline = deadline.filter(|day| homestead_core::days_between(day, day).is_some());
        let first = self
            .binder
            .manuscript_books()
            .first()
            .is_some_and(|node| node.id == book);
        let changed = self.meta.as_mut().is_some_and(|meta| {
            if meta.settings.deadline_for_book(book) == deadline.as_deref() {
                return false;
            }
            meta.settings.set_deadline_for_book(book, deadline, first);
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    /// Where the current book stands against its deadline, today.
    pub fn compile_book_pace(&self) -> Option<Pace> {
        let deadline = self.compile_book_deadline()?;
        pace(
            self.goal(),
            self.compile_book_word_count(),
            &homestead_core::local_day(),
            &deadline,
        )
    }

    pub fn set_compile_book_goal(&mut self, goal: u32) {
        let Some(book) = self.compile_book_id() else {
            self.set_project_goal(goal);
            return;
        };
        let first = self
            .binder
            .manuscript_books()
            .first()
            .is_some_and(|node| node.id == book);
        let changed = self.meta.as_mut().is_some_and(|meta| {
            let same_goal = meta.settings.goal_for_book(book, first) == goal;
            let same_project = !first || meta.settings.project_word_goal == goal;
            if same_goal && same_project {
                return false;
            }
            meta.settings.set_goal_for_book(book, goal, first);
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    pub fn selected_node(&self) -> Option<&BinderNode> {
        self.selected.and_then(|id| self.binder.get(id))
    }

    pub fn create_project_in(&mut self, folder: PathBuf) {
        let title = self.new_title.trim();
        let title = if title.is_empty() { "Untitled Novel" } else { title };
        let root = match ProjectStore::new_project_root(&folder, &format!("{}.{}", sanitize(title), homestead_storage::PROJECT_EXTENSION)) {
            Ok(root) => root,
            Err(err) => {
                self.status = format!("Could not create the project here: {err}.");
                return;
            }
        };
        match ProjectStore::create(&root, title) {
            Ok(store) => self.attach_store(store, &format!("Created the project in {}.", root.display())),
            Err(err) => self.status = format!("Could not create project: {err}"),
        }
    }

    pub fn open_project_at(&mut self, folder: PathBuf) {
        match ProjectStore::open(&folder) {
            Ok(store) => self.attach_store(store, "Opened local project."),
            Err(err) => self.status = format!("Could not open project: {err}"),
        }
    }

    fn attach_store(&mut self, store: ProjectStore, status: &str) {
        match (
            store.load_meta(),
            store.load_binder(),
        ) {
            (Ok(meta), Ok(binder)) => {
                // The last project's side page, saved to it, and closed.
                self.close_side();
                self.meta = Some(meta);
                // The tabs of items still there stay, read again.
                self.tabs.retain(|id| binder.get(*id).is_some());
                self.parked.clear();
                self.binder = binder;
                self.mindmap = match store.load_mindmap() {
                    Ok(map) => map,
                    Err(err) => {
                        self.status = format!("Could not read the mind map: {err}");
                        MindMap::default()
                    }
                };
                self.map_focus = None;
                self.map_join = None;
                // The window serves this project's pictures to the page.
                crate::pictures::set_root(Some(store.root.clone()));
                self.store = Some(Rc::new(RefCell::new(store)));
                self.status = status.into();
                self.open_saved_pages();
                // What was shown before belongs to the files as they were.
                self.parked.clear();
                self.reindex_manuscript();
                self.read_note_times();
                self.begin_writing_session();
                self.load_speller();
                self.diagnostic_texts = Rc::new(HashMap::new());
                self.note_open_problems();
            }
            (Err(err), _) | (_, Err(err)) => {
                self.status = format!("Project load failed: {err}");
            }
        }
    }

    pub fn select_node(&mut self, id: Id) {
        // The side page's item opens here instead: not twice.
        if self.side_node() == Some(id) {
            self.close_side();
        }
        self.flush_editor();
        // The text shown is kept aside, as its tab left it.
        let previous = self.selected;
        if previous != Some(id) {
            self.park_open_page();
        }
        // A new editor session has no undo for the last merge or split.
        self.structure_step = None;
        if self.selected != Some(id) {
            self.close_comparison();
        }
        self.selected = Some(id);
        if self.binder.is_in_notes(id) {
            self.library_tab = LibraryTab::Notes;
        } else if self.binder.in_manuscript(id) {
            self.library_tab = LibraryTab::Book;
        }
        self.adopt_book_of(id);
        let document_id = self.binder.get(id).and_then(|node| node.document_id);
        let kept = if previous != Some(id) { self.take_parked(id).and_then(|page| page.session) } else { None };
        if let Some(session) = kept.filter(|session| Some(session.document_id()) == document_id) {
            // Its tab's text as it was left, with its undo history.
            self.sync_editor_from_session(&session);
            self.session = Some(session);
            self.add_tab(id, previous);
        } else if let (Some(store), Some(doc_id)) = (&self.store, document_id) {
            let loaded = store.borrow().load_or_create_document(doc_id);
            match loaded {
                Ok(document) => {
                    let session = EditorSession::new(document);
                    self.sync_editor_from_session(&session);
                    self.session = Some(session);
                    self.add_tab(id, previous);
                }
                Err(err) => self.status = format!("Could not load document: {err}"),
            }
        } else {
            self.session = None;
            self.editor_text.clear();
            self.editor_epoch += 1;
        }
        self.load_tracking();
        self.refresh_named_here();
        self.refresh_note_mentions();
        if self.binder.get(id).is_some_and(|node| node.kind == NodeKind::Note) {
            self.recent_notes.retain(|recent| *recent != id);
            self.recent_notes.insert(0, id);
            self.recent_notes.truncate(RECENT_NOTES + 1);
        }
    }

    /// Keep a picture dropped or pasted on the page with the open item, and
    /// give its line back, `![name](../attachments/…)`, as the item's file
    /// sees it. `data` is its bytes in base64, as the page sends them.
    pub fn add_picture(&mut self, data: &str, name: &str) -> Option<String> {
        let (store, owner) = (self.store.clone()?, self.selected?);
        let Some(bytes) = crate::pictures::from_base64(data) else {
            self.status = format!("{name} could not be read.");
            return None;
        };
        let kept = store.borrow().attach_picture(owner, &bytes);
        match kept {
            Ok(path) => {
                // Its name without the kind, and without what a picture's words
                // would have to escape.
                let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
                let words: String = stem.chars().filter(|ch| !matches!(ch, '[' | ']' | '\\')).collect();
                self.status = format!("{name} copied into attachments/.");
                Some(format!("![{}](../{path})", words.trim()))
            }
            Err(err) => {
                self.status = format!("Could not keep {name}: {err}.");
                None
            }
        }
    }

    /// The folder the open item's file is in, `manuscript` or `notes`: its
    /// pictures' paths are relative to it, as its links are.
    pub fn open_item_folder(&self) -> String {
        self.item_folder(self.selected)
    }

    /// The folder the side page's item's file is in.
    pub fn side_item_folder(&self) -> String {
        self.item_folder(self.side_node())
    }

    fn item_folder(&self, item: Option<Id>) -> String {
        let (Some(store), Some(id)) = (&self.store, item) else {
            return String::new();
        };
        let file = store.borrow().file_of(id).unwrap_or_default();
        file.rsplit_once('/').map(|(folder, _)| folder.to_string()).unwrap_or_default()
    }

    /// When each note's file last changed, read once as the project opens.
    fn read_note_times(&mut self) {
        let Some(store) = &self.store else {
            return;
        };
        let store = store.borrow();
        self.note_times = self
            .binder
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Note)
            .filter_map(|node| store.changed_at(node.id).map(|time| (node.id, time)))
            .collect();
    }

    pub fn notes_order(&self) -> NotesOrder {
        self.meta.as_ref().map(|meta| meta.settings.notes_order).unwrap_or_default()
    }

    pub fn set_notes_order(&mut self, order: NotesOrder) {
        if self.notes_order() != order {
            self.edit_settings(|settings| settings.notes_order = order);
        }
    }

    pub fn is_pinned(&self, note: Id) -> bool {
        self.meta.as_ref().is_some_and(|meta| meta.settings.pinned_notes.contains(&note))
    }

    /// Pin a note at the top of the Notes tab, or take its pin away.
    pub fn toggle_pin(&mut self, note: Id) {
        self.edit_settings(|settings| {
            if let Some(at) = settings.pinned_notes.iter().position(|pinned| *pinned == note) {
                settings.pinned_notes.remove(at);
            } else {
                settings.pinned_notes.push(note);
            }
        });
    }

    /// A note that can be listed: there, outside the trash.
    fn listable_note(&self, id: Id) -> Option<&BinderNode> {
        self.binder
            .get(id)
            .filter(|node| node.kind == NodeKind::Note && node.deleted_at.is_none() && self.binder.is_in_notes(id))
    }

    /// The pinned notes, for the top of the Notes tab.
    pub fn pinned_note_rows(&self) -> Vec<BinderRow> {
        let pinned = self.meta.as_ref().map(|meta| meta.settings.pinned_notes.clone()).unwrap_or_default();
        pinned
            .into_iter()
            .filter_map(|id| self.listable_note(id))
            .map(|node| self.binder_row(node, 0, false, false))
            .collect()
    }

    /// The notes opened last, but the open one and the pinned ones.
    pub fn recent_note_rows(&self) -> Vec<BinderRow> {
        self.recent_notes
            .iter()
            .filter(|id| !self.is_pinned(**id))
            .filter_map(|id| self.listable_note(*id))
            .take(RECENT_NOTES)
            .map(|node| self.binder_row(node, 0, false, false))
            .collect()
    }

    /// Look for where the open note is named without a link, when it is
    /// opened: it reads those texts, so not as it is typed.
    fn refresh_note_mentions(&mut self) {
        let note = self.selected.filter(|id| self.binder.get(*id).is_some_and(|node| node.kind == NodeKind::Note));
        self.open_note_mentions = note.map(|note| self.unlinked_mentions(note)).unwrap_or_default();
    }

    /// Link the open note to an item that names it, from that item's
    /// Context, as Named here does from the scene's side.
    pub fn link_mention(&mut self, item: Id) {
        if let Some(note) = self.selected {
            self.set_note_link(note, item, true);
            self.open_note_mentions.retain(|mention| mention.id != item);
        }
    }

    /// Read the tracking baseline of the open document, if it has one.
    fn load_tracking(&mut self) {
        self.tracking = None;
        let (Some(store), Some(session)) = (&self.store, &self.session) else {
            return;
        };
        match store.borrow().load_tracking_baseline(session.document_id()) {
            Ok(found) => {
                self.tracking = found.map(|(baseline, started)| Tracking { baseline, started });
            }
            Err(err) => self.status = format!("Could not read tracked changes: {err}"),
        }
    }

    /// Read the dictionary the project asks for. A dictionary that is gone
    /// from disk falls back to the bundled one.
    fn load_speller(&mut self) {
        self.speller = None;
        self.spell_focus = None;
        let Some(meta) = &self.meta else {
            return;
        };
        if !meta.settings.spelling.enabled {
            return;
        }
        let wanted = meta.settings.spelling.language.clone();
        let choices = self.spelling_choices();
        let found = choices.iter().find(|item| item.id == wanted);
        let loaded = match found {
            Some(info) => Speller::load(info),
            None => Speller::bundled(),
        };
        match loaded {
            Ok(speller) => {
                if found.is_none() {
                    self.status =
                        format!("The {wanted} dictionary was not found. Checking spelling in English (US).");
                }
                self.speller = Some(Rc::new(speller));
            }
            Err(err) => self.status = format!("Spellcheck is off: {err}"),
        }
    }

    /// The bundled dictionary, then any found in the project's
    /// `dictionaries/` folder and on this computer.
    pub fn spelling_choices(&self) -> Vec<DictionaryInfo> {
        let root = self.store.as_ref().map(|store| store.borrow().root.clone());
        available_dictionaries(root.as_deref())
    }

    /// The dictionary name in use, or `None` when spellcheck is off.
    pub fn spelling_language(&self) -> Option<String> {
        self.speller.as_ref().map(|speller| speller.language().to_string())
    }

    /// Choose a dictionary by name, or `None` to turn spellcheck off.
    pub fn set_spelling(&mut self, language: Option<String>) {
        let changed = self.meta.as_mut().is_some_and(|meta| {
            let spelling = &mut meta.settings.spelling;
            let before = spelling.clone();
            spelling.enabled = language.is_some();
            if let Some(language) = language {
                spelling.language = language;
            }
            let changed = *spelling != before;
            if changed {
                meta.touch();
            }
            changed
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
            self.load_speller();
        }
    }

    pub fn project_words(&self) -> Vec<String> {
        self.meta
            .as_ref()
            .map(|meta| meta.settings.spelling.words.clone())
            .unwrap_or_default()
    }

    /// Every note's title, under Notes and not in the trash. The names a
    /// text is searched for, aliases among them, are `note_names`.
    pub fn note_titles(&self) -> Vec<String> {
        self.binder
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Note && node.deleted_at.is_none() && self.binder.is_in_notes(node.id))
            .map(|node| node.title.clone())
            .filter(|title| !title.trim().is_empty())
            .collect()
    }

    /// Every name a note goes by, its title and its other names, each with
    /// the note's title: what a text is searched for.
    pub fn note_names(&self) -> Vec<(String, String)> {
        self.binder
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Note && node.deleted_at.is_none() && self.binder.is_in_notes(node.id))
            .filter(|node| !node.title.trim().is_empty())
            .flat_map(|node| {
                std::iter::once(node.title.clone())
                    .chain(node.aliases.iter().cloned())
                    .map(move |name| (name, node.title.clone()))
            })
            .collect()
    }

    fn accepted_words(&self) -> HashSet<String> {
        let names = self.note_names();
        let mut words = name_words(names.iter().map(|(name, _)| name.as_str()));
        words.extend(self.project_words());
        words
    }

    /// Words in the open document that are not in the dictionary, in the
    /// order they first appear.
    pub fn unknown_words(&self) -> Vec<UnknownWord> {
        let (Some(speller), Some(session)) = (&self.speller, &self.session) else {
            return Vec::new();
        };
        speller.unknown_words(&session.plain_text(), &self.accepted_words())
    }

    pub fn spelling_suggestions(&self, word: &str) -> Vec<String> {
        self.speller
            .as_ref()
            .map(|speller| speller.suggest(word))
            .unwrap_or_default()
    }

    /// Accept a word everywhere in this project.
    pub fn add_project_word(&mut self, word: &str) {
        let Some(word) = normalize_word(word) else {
            return;
        };
        let added = self.meta.as_mut().is_some_and(|meta| {
            let words = &mut meta.settings.spelling.words;
            if words.contains(&word) {
                return false;
            }
            words.push(word.clone());
            words.sort();
            meta.touch();
            true
        });
        if added {
            self.settings_dirty = true;
            self.note_edit();
            self.spell_focus = None;
            self.status = format!("“{word}” is in this project's dictionary.");
        }
    }

    pub fn remove_project_word(&mut self, word: &str) {
        let removed = self.meta.as_mut().is_some_and(|meta| {
            let words = &mut meta.settings.spelling.words;
            let before = words.len();
            words.retain(|known| known != word);
            let removed = words.len() != before;
            if removed {
                meta.touch();
            }
            removed
        });
        if removed {
            self.settings_dirty = true;
            self.note_edit();
            self.status = format!("“{word}” was taken out of this project's dictionary.");
        }
    }

    /// Replace every whole-word `from` in the open document. One undo step.
    pub fn replace_misspelling(&mut self, from: &str, to: &str) {
        let mut count = 0;
        self.edit_text("", |doc| {
            count = replace_in_document(doc, from, to);
            count > 0
        });
        if count > 0 {
            self.spell_focus = None;
            self.status = format!("Replaced “{from}” with “{to}” {count} times in this document.");
        } else {
            self.status =
                format!("“{from}” was not replaced. A word that is partly formatted has to be fixed by hand.");
        }
    }

    /// Whether diagnostics covers this binder item: a scene in the
    /// manuscript, or a chapter written without scenes.
    pub fn has_scene_diagnostics(&self, node_id: Id) -> bool {
        outline_rows(&self.binder)
            .iter()
            .any(|row| row.document_id.is_some() && row.scene_id.unwrap_or(row.chapter_id) == node_id)
    }

    /// Read every scene's text for the diagnostics table. The table asks for
    /// this when it opens, so it shows the text as last written.
    pub fn load_diagnostic_texts(&mut self) {
        self.flush_editor();
        let Some(store) = &self.store else {
            return;
        };
        match store.borrow().load_all_documents() {
            Ok(documents) => {
                self.diagnostic_texts = Rc::new(
                    documents
                        .into_iter()
                        .map(|document| (document.id, document.to_plain_text()))
                        .collect(),
                );
            }
            Err(err) => self.status = format!("Could not read scenes for diagnostics: {err}"),
        }
    }

    fn document_text(&self, document_id: Id) -> String {
        if let Some(session) = self.session.as_ref().filter(|s| s.document_id() == document_id) {
            return session.plain_text();
        }
        if let Some(text) = self.diagnostic_texts.get(&document_id) {
            return text.clone();
        }
        self.store
            .as_ref()
            .and_then(|store| store.borrow().load_document(document_id).ok())
            .map(|document| document.to_plain_text())
            .unwrap_or_default()
    }

    /// What a scene is compared with: the usual scene length in its book,
    /// and whether there are notes whose titles to look for.
    pub fn book_context(&self, book_id: Id) -> BookContext {
        let counts = outline_rows(&self.binder)
            .into_iter()
            .filter(|row| row.book_id == book_id)
            .filter_map(|row| row.document_id)
            .map(|document_id| self.document_words(document_id, true));
        BookContext {
            typical_words: typical_words(counts),
            has_cast: !self.note_titles().is_empty(),
        }
    }

    /// Diagnostics for one scene, measured against its own book.
    pub fn scene_report(&self, node_id: Id) -> Option<SceneReport> {
        let book = self.binder.book_of(node_id)?;
        self.scene_report_in(node_id, &self.book_context(book))
    }

    /// The same, when the caller already has the book's context.
    pub fn scene_report_in(&self, node_id: Id, context: &BookContext) -> Option<SceneReport> {
        let document_id = self.binder.get(node_id)?.document_id?;
        let named = self.note_names();
        let names: Vec<String> = named.iter().map(|(name, _)| name.clone()).collect();
        let mut facts = scene_facts(&self.document_text(document_id), &names);
        let mut by_note: Vec<Mention> = Vec::new();
        for mention in facts.characters {
            let title = named.iter().find(|(name, _)| *name == mention.name).map_or(mention.name.clone(), |(_, title)| title.clone());
            match by_note.iter_mut().find(|found| found.name == title) {
                Some(found) => found.count += mention.count,
                None => by_note.push(Mention { name: title, count: mention.count }),
            }
        }
        facts.characters = by_note;
        let findings = findings(&facts, context);
        Some(SceneReport { facts, findings })
    }

    /// The baseline, when it belongs to the document in the editor.
    fn tracking_for_session(&self) -> Option<(&Tracking, &EditorSession)> {
        let session = self.session.as_ref()?;
        let tracking = self.tracking.as_ref()?;
        (tracking.baseline.id == session.document_id()).then_some((tracking, session))
    }

    pub fn is_tracking(&self) -> bool {
        self.tracking_for_session().is_some()
    }

    /// Paragraphs rewritten, added, or removed since tracking began.
    pub fn tracked_changes(&self) -> Vec<TrackedChange> {
        self.tracking_for_session()
            .map(|(tracking, session)| tracked_changes(&tracking.baseline, session.document()))
            .unwrap_or_default()
    }

    /// Start tracking the open document from the text it has now.
    pub fn start_tracking(&mut self) {
        if self.is_tracking() {
            return;
        }
        self.flush_editor();
        let (Some(store), Some(session)) = (&self.store, &self.session) else {
            return;
        };
        let baseline = session.document().clone();
        let saved = store.borrow().save_tracking_baseline(&baseline);
        match saved {
            Ok(()) => {
                self.load_tracking();
                self.status = "Tracking changes to this document from now.".into();
            }
            Err(err) => self.status = format!("Could not start tracking: {err}"),
        }
    }

    /// Stop tracking. The text stays as it is; the baseline is discarded.
    pub fn stop_tracking(&mut self) {
        let (Some(store), Some(session)) = (&self.store, &self.session) else {
            return;
        };
        let stopped = store.borrow().stop_tracking(session.document_id());
        match stopped {
            Ok(()) => {
                self.tracking = None;
                self.status = "Stopped tracking. The text was kept as it is.".into();
            }
            Err(err) => self.status = format!("Could not stop tracking: {err}"),
        }
    }

    /// Keep one change. It leaves the list; the text does not move.
    pub fn accept_tracked_change(&mut self, index: usize) {
        let Some((tracking, session)) = self.tracking_for_session() else {
            return;
        };
        let Some(change) = tracked_changes(&tracking.baseline, session.document()).get(index).cloned()
        else {
            return;
        };
        let mut baseline = tracking.baseline.clone();
        if accept_change(&mut baseline, session.document(), &change) {
            self.replace_baseline(baseline, "Change accepted.");
        }
    }

    /// Keep every change: the baseline becomes the text as it is now.
    pub fn accept_all_tracked_changes(&mut self) {
        let Some((_, session)) = self.tracking_for_session() else {
            return;
        };
        let baseline = session.document().clone();
        self.replace_baseline(baseline, "All changes accepted.");
    }

    fn replace_baseline(&mut self, baseline: Document, status: &str) {
        let Some(store) = &self.store else {
            return;
        };
        let saved = store.borrow().save_tracking_baseline(&baseline);
        match saved {
            Ok(()) => {
                if let Some(tracking) = &mut self.tracking {
                    tracking.baseline = baseline;
                }
                self.status = status.into();
            }
            Err(err) => self.status = format!("Could not accept the change: {err}"),
        }
    }

    /// Undo one change in the text. It is one undo step.
    pub fn reject_tracked_change(&mut self, index: usize) {
        let Some((tracking, session)) = self.tracking_for_session() else {
            return;
        };
        let Some(change) = tracked_changes(&tracking.baseline, session.document()).get(index).cloned()
        else {
            return;
        };
        let baseline = tracking.baseline.clone();
        self.edit_text("Change rejected. Undo brings it back.", |doc| {
            reject_change(&baseline, doc, &change)
        });
    }

    /// Put the text back as it was when tracking began. One undo step.
    pub fn reject_all_tracked_changes(&mut self) {
        let Some((tracking, session)) = self.tracking_for_session() else {
            return;
        };
        if tracked_changes(&tracking.baseline, session.document()).is_empty() {
            return;
        }
        let baseline = tracking.baseline.clone();
        self.edit_text("All changes rejected. Undo brings them back.", |doc| {
            doc.blocks = baseline.blocks.clone();
            doc.updated_at = Timestamp::now();
            true
        });
    }

    /// Change the words of the open document from outside the editor, as one
    /// undo step, and redraw the editor.
    fn edit_text(&mut self, status: &str, change: impl FnOnce(&mut Document) -> bool) {
        let Some(mut session) = self.session.take() else {
            return;
        };
        let changed = session.edit(change);
        if changed {
            self.sync_editor_from_session(&session);
        }
        self.session = Some(session);
        if changed {
            self.note_edit();
            self.note_session_for_search();
            self.status = status.into();
        }
    }

    fn sync_editor_from_session(&mut self, session: &EditorSession) {
        self.editor_text = session.plain_text();
        self.editor_epoch = self.editor_epoch.saturating_add(1);
    }

    /// Notes and highlights in the open document.
    /// The open scene's headings, links, and notes, from the document the
    /// editor holds, not from its file.
    pub fn navigation(&self) -> Vec<NavItem> {
        self.session
            .as_ref()
            .map(|session| session.document().navigation())
            .unwrap_or_default()
    }

    pub fn review_items(&self) -> Vec<ReviewItem> {
        self.session
            .as_ref()
            .map(|session| session.document().review_items())
            .unwrap_or_default()
    }

    pub fn resolve_note(&mut self, note: usize, resolved: bool) {
        let status = if resolved { "Note resolved." } else { "Note reopened." };
        self.edit_review(status, |doc| doc.set_note_resolved(note, resolved));
    }

    pub fn set_note_kind(&mut self, note: usize, kind: NoteKind) {
        self.edit_review("Note changed.", |doc| doc.set_note_kind(note, kind));
    }

    pub fn set_note_text(&mut self, note: usize, text: &str) {
        self.edit_review("Note changed.", |doc| doc.set_note_text(note, text));
    }

    pub fn remove_review(&mut self, target: ReviewTarget) {
        let status = match target {
            ReviewTarget::Note(_) => "Note removed. The text stays.",
            ReviewTarget::Highlight(_) => "Highlight removed. The text stays.",
        };
        self.edit_review(status, |doc| doc.remove_review(target));
    }

    /// Take every resolved note off the open document.
    pub fn remove_resolved_notes(&mut self) {
        self.edit_review("Resolved notes removed. The text stays.", |doc| {
            let mut changed = false;
            // Removing a note renumbers the ones after it, so look again each time.
            while let Some(target) = doc.review_items().into_iter().find_map(|item| {
                matches!(item.kind, ReviewKind::Note { resolved: true, .. }).then_some(item.target)
            }) {
                if !doc.remove_review(target) {
                    break;
                }
                changed = true;
            }
            changed
        });
    }

    /// A review edit changes marks, not text. It is one undo step, and the
    /// editor is redrawn from the document.
    fn edit_review(&mut self, status: &str, change: impl FnOnce(&mut Document) -> bool) {
        let Some(mut session) = self.session.take() else {
            return;
        };
        let changed = session.edit(change);
        if changed {
            self.sync_editor_from_session(&session);
        }
        self.session = Some(session);
        if changed {
            self.note_edit();
            self.status = status.into();
        }
    }

    /// The open scene as the Markdown page shows it: what the Markdown export
    /// writes, without its last line end, and nothing for an empty scene.
    pub fn editor_markdown(&self) -> String {
        self.session.as_ref().map(markdown_of).unwrap_or_default()
    }

    /// Take what the Markdown page holds as the open scene's text.
    pub fn apply_editor_markdown(&mut self, text: &str) {
        let Some(session) = &mut self.session else {
            return;
        };
        if session.apply_blocks(homestead_format::markdown_to_blocks(text)) {
            self.editor_text = session.plain_text();
            self.note_edit();
            self.note_session_for_search();
        }
    }

    pub fn flush_editor(&mut self) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let mut renamed = None;
        if let Some(session) = &mut self.session {
            if !session.is_dirty() {
                return;
            }
            match store.borrow().save_document(session.document()) {
                Ok(()) => {
                    let id = session.document_id();
                    let text = session.plain_text();
                    if let Some(note) = self.binder.nodes.iter().find(|node| node.kind == NodeKind::Note && node.document_id == Some(id)) {
                        self.note_times.insert(note.id, SystemTime::now());
                    }
                    self.text_sizes.insert(id, (session.word_count(), session.char_count()));
                    self.open_tasks.insert(id, session.document().open_tasks());
                    // A heading renamed: its links follow, once it is saved.
                    let headings = headings_of(session.document());
                    let before = self.note_headings.get(&id).cloned().unwrap_or_default();
                    renamed = renamed_heading(&before, &headings).map(|(old, new)| (id, old, new));
                    // An emptied heading keeps its old name until it has a new one.
                    let kept = if before.len() == headings.len() {
                        headings.into_iter().zip(before).map(|(now, was)| if now.is_empty() { was } else { now }).collect()
                    } else {
                        headings
                    };
                    self.note_headings.insert(id, kept);
                    session.mark_clean();
                    match self.manuscript_index.borrow_mut().upsert(id, &text) {
                        Ok(()) => self.status = "Saved".into(),
                        Err(err) => self.status = format!("Saved, but search index failed: {err}"),
                    }
                }
                Err(err) => self.status = format!("Save failed: {err}"),
            }
        }
        // Looked for when the text is saved, not on every key press.
        self.refresh_named_here();
        self.report_set_aside();
        if let Some((document, old, new)) = renamed {
            self.follow_renamed_heading(document, &old, &new);
        }
    }

    /// Point the links to a note's heading `old` at `new`, in every item that
    /// links to the note by its title or another name, the note too.
    fn follow_renamed_heading(&mut self, document: Id, old: &str, new: &str) {
        let Some(note) = self.binder.nodes.iter().find(|node| node.kind == NodeKind::Note && node.document_id == Some(document) && node.deleted_at.is_none()) else {
            return;
        };
        let names: Vec<String> = std::iter::once(note.title.clone()).chain(note.aliases.iter().cloned()).collect();
        let lower: Vec<String> = names.iter().map(|name| name.trim().to_lowercase()).collect();
        let items: Vec<Id> = self
            .binder
            .nodes
            .iter()
            .filter(|node| node.deleted_at.is_none())
            .filter(|node| self.link_index.get(&node.id).is_some_and(|titles| titles.iter().any(|seen| lower.contains(&seen.trim().to_string()))))
            .map(|node| node.id)
            .collect();
        let changed = self.rewrite_links_in(&items, |text| homestead_format::rename_heading_links(text, &names, old, new));
        if changed > 0 {
            self.status = match changed {
                1 => format!("Heading renamed to “{new}”, and the link to it in 1 place."),
                many => format!("Heading renamed to “{new}”, and the links to it in {many} places."),
            };
        }
    }

    /// The entries the open scene's text names that it is not linked to,
    /// directly or through what it is in, and not hidden for it: characters
    /// by any capitalized part of the name, as diagnostics find them; places,
    /// cultures, and lore by the whole name.
    pub fn named_in(&self, scene: Id, text: &str) -> Vec<Id> {
        let mentioned = self.link_index.get(&scene).cloned().unwrap_or_default();
        let notes: Vec<(Id, Vec<String>)> = self
            .binder
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Note && node.deleted_at.is_none() && self.binder.is_in_notes(node.id))
            .filter(|node| !node.title.trim().is_empty())
            .filter(|node| !self.hidden_named.contains(&(scene, node.id)))
            .filter(|node| !mentioned.iter().any(|seen| seen.trim() == node.title.trim().to_lowercase()))
            .filter(|node| {
                let mut at = Some(scene);
                while let Some(id) = at {
                    if node.links.contains(&id) {
                        return false;
                    }
                    at = self.binder.get(id).and_then(|item| item.parent_id);
                }
                true
            })
            .map(|node| (node.id, std::iter::once(node.title.clone()).chain(node.aliases.iter().cloned()).collect::<Vec<_>>()))
            .collect();
        let names: Vec<String> = notes.iter().flat_map(|(_, names)| names.iter().cloned()).collect();
        let found = mentions(text, &names);
        notes
            .iter()
            .filter(|(_, names)| found.iter().any(|mention| names.contains(&mention.name)))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Look again for what the open scene names, after it is opened or saved
    /// or a suggestion is taken.
    fn refresh_named_here(&mut self) {
        let scene = self.selected.filter(|id| self.binder.get(*id).is_some_and(|node| node.kind == NodeKind::Scene));
        self.named_here = match (scene, &self.session) {
            (Some(scene), Some(session)) => {
                let text = session.plain_text();
                self.named_in(scene, &text)
            }
            _ => Vec::new(),
        };
    }

    /// Link the open scene to an entry its text names.
    /// Link a note the open scene names to the scene.
    pub fn link_named(&mut self, note: Id) {
        if let Some(scene) = self.selected {
            self.set_note_link(note, scene, true);
            self.refresh_named_here();
        }
    }

    /// What links to a note, outside the trash, by where it is: from the
    /// link index and the note's own links, so no text is read.
    pub fn backlinks(&self, note: Id) -> Vec<Backlink> {
        let Some(node) = self.binder.get(note) else {
            return Vec::new();
        };
        let title = node.title.trim().to_lowercase();
        let shown = |id: Id| id != note && self.binder.get(id).is_some_and(|item| item.deleted_at.is_none()) && !self.binder.is_in_trash(id);
        let backlink = |id: Id, from_context: bool| Backlink { id, caption: self.binder.scene_caption(id), from_context };
        let mut links: Vec<Backlink> = self
            .link_index
            .iter()
            .filter(|(id, titles)| shown(**id) && titles.contains(&title))
            .map(|(id, _)| backlink(*id, false))
            .collect();
        for id in node.links.iter().copied().filter(|id| shown(*id)) {
            if !links.iter().any(|link| link.id == id) {
                links.push(backlink(id, true));
            }
        }
        links.sort_by(|a, b| a.caption.cmp(&b.caption));
        links
    }

    /// The texts outside the trash that name a note, as Named here finds a
    /// name, but do not link to it and are not linked to it. The search
    /// index narrows them first, so only those texts are read.
    pub fn unlinked_mentions(&self, note: Id) -> Vec<UnlinkedMention> {
        let Some(node) = self.binder.get(note) else {
            return Vec::new();
        };
        let title = node.title.trim().to_string();
        let aliases: Vec<String> = node.aliases.clone();
        let words: Vec<&str> = std::iter::once(title.as_str())
            .chain(aliases.iter().map(String::as_str))
            .flat_map(str::split_whitespace)
            .filter(|word| word.chars().count() > 1)
            .collect();
        let mut hits = HashSet::new();
        for word in &words {
            hits.extend(self.manuscript_index.borrow().search(word));
        }
        let Some(store) = &self.store else {
            return Vec::new();
        };
        let open = self.session.as_ref().map(|session| (session.document_id(), session.plain_text()));
        let mut found: Vec<UnlinkedMention> = self
            .binder
            .nodes
            .iter()
            .filter(|item| item.id != note && item.deleted_at.is_none() && !self.binder.is_in_trash(item.id))
            .filter_map(|item| {
                let document = item.document_id.filter(|id| hits.contains(id))?;
                let text = match &open {
                    Some((open_id, text)) if *open_id == document => text.clone(),
                    _ => store.borrow().load_document(document).ok()?.to_plain_text(),
                };
                if !self.named_in(item.id, &text).contains(&note) {
                    return None;
                }
                let mut names = words.clone();
                names.push(&title);
                names.extend(aliases.iter().map(String::as_str));
                let sentence = sentence_naming(&text, &names)?;
                Some(UnlinkedMention { id: item.id, caption: self.binder.scene_caption(item.id), sentence })
            })
            .collect();
        found.sort_by(|a, b| a.caption.cmp(&b.caption));
        found
    }

    /// The notes that reach an item: those linked to it from Context or
    /// mentioned in its text (with whether the link is one to take away), and
    /// apart, those linked to what it is in, with what that is.
    pub fn notes_reaching(&self, item: Id) -> (Vec<OwnLink>, Vec<InheritedLink>) {
        let mentioned = self.link_index.get(&item).cloned().unwrap_or_default();
        let mut own = Vec::new();
        let mut through = Vec::new();
        for node in &self.binder.nodes {
            if node.kind != NodeKind::Note || node.deleted_at.is_some() || !self.binder.is_in_notes(node.id) || node.id == item {
                continue;
            }
            let linked = node.links.contains(&item);
            if linked || mentioned.iter().any(|seen| seen.trim() == node.title.trim().to_lowercase()) {
                own.push((node.id, node.title.clone(), linked));
                continue;
            }
            let mut up = self.binder.get(item).and_then(|found| found.parent_id);
            while let Some(id) = up {
                if node.links.contains(&id) {
                    let from = self.binder.get(id).map(|found| found.title.clone()).unwrap_or_default();
                    through.push((node.id, node.title.clone(), from));
                    break;
                }
                up = self.binder.get(id).and_then(|found| found.parent_id);
            }
        }
        (own, through)
    }

    /// A note, by its id, while it is in Notes and not in the trash.
    pub fn note_of(&self, id: Id) -> Option<&BinderNode> {
        self.binder
            .get(id)
            .filter(|node| node.kind == NodeKind::Note && node.deleted_at.is_none() && self.binder.is_in_notes(node.id))
    }

    /// Whether a note reaches an item: mentioned in its text, or linked to
    /// it or to what it is in.
    pub fn note_reaches(&self, note: Id, item: Id) -> bool {
        let Some(node) = self.note_of(note) else {
            return false;
        };
        let title = node.title.trim().to_lowercase();
        if self.link_index.get(&item).is_some_and(|seen| seen.iter().any(|seen| seen.trim() == title)) {
            return true;
        }
        let mut at = Some(item);
        while let Some(id) = at {
            if node.links.contains(&id) {
                return true;
            }
            at = self.binder.get(id).and_then(|found| found.parent_id);
        }
        false
    }

    /// Link the note of this title to an item, from the item's Context.
    /// Stop suggesting an entry for the open scene, until the program closes.
    pub fn hide_named(&mut self, entry: Id) {
        if let Some(scene) = self.selected {
            self.hidden_named.push((scene, entry));
            self.refresh_named_here();
        }
    }

    fn project_root(&self) -> Option<PathBuf> {
        self.store.as_ref().map(|store| store.borrow().root.clone())
    }

    /// Where the project stands with its remote, or `None` when it is not
    /// connected for sync. Asks git, not the network.
    pub fn sync_status(&self) -> Option<SyncStatus> {
        let root = self.project_root()?;
        git::is_connected(&root).then(|| git::status(&root).ok()).flatten()
    }

    /// Whether the project is connected for sync. Cheap enough for every redraw.
    pub fn sync_connected(&self) -> bool {
        self.project_root().is_some_and(|root| git::is_connected(&root))
    }

    /// Connect the project to the repository at `sync_address`.
    pub fn connect_sync(&mut self) {
        let Some(root) = self.project_root() else {
            return;
        };
        self.save_all();
        self.status = match git::connect(&root, &self.sync_address) {
            Ok(()) => "Connected. Sync sends the project there.".into(),
            Err(err) => format!("Could not connect: {err}"),
        };
    }

    /// Save everything and start a sync. Returns the project folder for the
    /// sync to run on, or `None` when one is running or something is unsaved.
    pub fn begin_sync(&mut self) -> Option<PathBuf> {
        if self.syncing {
            return None;
        }
        let root = self.project_root()?;
        self.save_all();
        if self.has_unsaved() {
            self.status = "Not synced: something could not be saved first.".into();
            return None;
        }
        self.syncing = true;
        self.status = "Syncing…".into();
        Some(root)
    }

    /// Take in what a sync did. If changes came in, the project is opened
    /// again to show them, and each scene where both versions were kept gets
    /// the track-changes baseline that lists the other machine's paragraphs.
    pub fn finish_sync(&mut self, result: homestead_core::Result<SyncReport>) {
        self.syncing = false;
        let report = match result {
            Ok(report) => report,
            Err(err) => {
                self.status = format!("Sync stopped: {err}");
                return;
            }
        };
        if report.received {
            self.open_again(|state| {
                let Some(store) = &state.store else {
                    return;
                };
                for baseline in &report.baselines {
                    if let Err(err) = store.borrow().save_tracking_baseline(baseline) {
                        state.status = format!("Synced, but a merged scene could not be marked: {err}");
                    }
                }
            });
        }
        self.sync_conflicts = report.conflicts.iter().map(|conflict| conflict.what.clone()).collect();
        let what = match (report.sent, report.received) {
            (true, true) => "sent and received changes",
            (true, false) => "sent this machine's changes",
            (false, true) => "received changes",
            (false, false) => "nothing to send or receive",
        };
        self.status = match self.sync_conflicts.len() {
            0 => format!("Synced: {what}."),
            count => format!("Synced: {what}. {count} things were changed on both machines; History lists them."),
        };
    }

    /// When the window closes: save, and commit for the next sync. Nothing
    /// goes over the network.
    pub fn commit_on_close(&mut self) {
        self.save_all();
        if let Some(root) = self.project_root().filter(|root| git::is_connected(root)) {
            let _ = git::commit_all(&root);
        }
    }

    /// What was wrong with the project's files when it opened, one line each.
    pub fn open_problems(&self) -> Vec<String> {
        self.store
            .as_ref()
            .map(|store| store.borrow().problems().iter().map(ToString::to_string).collect())
            .unwrap_or_default()
    }

    /// Whether this item's file could not be read when the project opened.
    pub fn is_missing(&self, id: Id) -> bool {
        self.store.as_ref().is_some_and(|store| store.borrow().is_missing(id))
    }

    fn note_open_problems(&mut self) {
        let count = self.open_problems().len();
        if count > 0 {
            self.status = format!(
                "Opened, but {count} of the project's files needed attention. History lists what was found and done."
            );
        }
    }

    /// Tell the writer about files that were changed outside the program and
    /// kept under another name, so that a save did not write over them.
    fn report_set_aside(&mut self) {
        let Some(store) = &self.store else {
            return;
        };
        let set = store.borrow().take_set_aside();
        let Some(first) = set.first() else {
            return;
        };
        self.status = if set.len() == 1 {
            format!(
                "{} was changed outside the program. Your version was saved, and the other was kept as {}.",
                first.file, first.kept_as
            )
        } else {
            format!(
                "{} files were changed outside the program. Your versions were saved, and the others were kept beside them, the first as {}.",
                set.len(),
                first.kept_as
            )
        };
    }

    /// Open the project again from its files, keeping the mode and the
    /// selection. `before` runs once it is open, before the selection is
    /// shown again.
    fn open_again(&mut self, before: impl FnOnce(&mut Self)) {
        let (Some(root), selected, mode) = (self.project_root(), self.selected, self.mode) else {
            return;
        };
        self.open_project_at(root);
        before(self);
        self.mode = mode;
        if let Some(id) = selected.filter(|id| self.binder.get(*id).is_some()) {
            self.select_node(id);
        }
    }

    /// Take in files changed outside the program, by a text editor or by
    /// git. Called when the window comes back to the front, so the change is
    /// seen before the writer types over it. A list or another file changed
    /// opens the project again; otherwise only the open scene's file is read.
    /// With anything unsaved nothing is replaced: the next save keeps the
    /// writer's version and the other beside it.
    pub fn check_files_on_disk(&mut self) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let others = store.borrow().others_changed_outside();
        match others {
            Ok(false) => {}
            Ok(true) if self.has_unsaved() => {
                self.status = "The binder or a note was changed outside the program. When you save, your version stays and the other is kept beside it.".into();
                return;
            }
            Ok(true) => {
                self.open_again(|_| {});
                if !self.status.starts_with("Could not") {
                    self.status = "The project was changed outside the program, and has been read again.".into();
                }
                return;
            }
            Err(err) => {
                self.status = format!("Could not check the project's files: {err}");
                return;
            }
        }
        self.check_open_scene_on_disk();
    }

    fn check_open_scene_on_disk(&mut self) {
        let (Some(store), Some(session)) = (self.store.clone(), self.session.as_ref()) else {
            return;
        };
        let id = session.document_id();
        let dirty = session.is_dirty();
        let changed = store.borrow().changed_outside(id);
        match changed {
            Ok(true) => {}
            Ok(false) => return,
            Err(err) => {
                self.status = format!("Could not check this scene's file: {err}");
                return;
            }
        }
        if dirty {
            self.status = "This scene's file was changed outside the program. When you save, your version stays the scene and the other is kept beside it.".into();
            return;
        }
        let reread = store.borrow().reread_scene(id);
        match reread {
            Ok(Some((node, document))) => {
                if let Some(current) = self.binder.nodes.iter_mut().find(|item| item.id == node.id) {
                    current.title = node.title.clone();
                    current.context = node.context;
                    current.status = node.status;
                    current.label = node.label;
                    current.color = node.color;
                }
                let indexed = self
                    .manuscript_index
                    .borrow_mut()
                    .upsert(id, &document.to_plain_text());
                let session = EditorSession::new(document);
                self.sync_editor_from_session(&session);
                self.session = Some(session);
                self.status = match indexed {
                    Ok(()) => format!("“{}” was changed outside the program, and has been read again.", node.title),
                    Err(err) => format!("“{}” was read again, but search index failed: {err}", node.title),
                };
            }
            Ok(None) => {}
            Err(err) => self.status = format!("Could not read this scene again: {err}"),
        }
    }

    pub fn save_all(&mut self) {
        self.flush_editor();
        self.flush_side();
        self.note_open_pages();
        if self.binder_dirty && self.store.is_some() && !self.persist_binder() {
            return;
        }
        self.note_writing_activity();
        if let Some(meta) = &self.meta {
            if let Some(store) = &self.store {
                if let Err(err) = store.borrow().persist_meta(meta) {
                    self.status = format!("Could not save project: {err}");
                    return;
                }
            }
        }
        if self.session.as_ref().is_some_and(EditorSession::is_dirty) {
            return;
        }
        self.binder_dirty = false;
        self.settings_dirty = false;
        self.last_edit = None;
        self.status = "All changes saved locally.".into();
        self.report_set_aside();
    }

    pub fn autosave_ready(&self) -> bool {
        if !self.is_open() {
            return false;
        }
        let wait = autosave_wait(
            self.meta
                .as_ref()
                .map(|meta| meta.settings.autosave_seconds)
                .unwrap_or(2),
        );
        autosave_due(self.has_unsaved(), self.last_edit, Instant::now(), wait)
    }

    pub fn writing_day_needs_roll(&self) -> bool {
        if !self.is_open() {
            return false;
        }
        let today = local_day();
        self.meta.as_ref().is_some_and(|meta| {
            !meta.settings.writing.day.is_empty() && meta.settings.writing.day != today
        })
    }

    pub fn session_label_due(&self) -> bool {
        self.is_open()
            && format_elapsed(self.session_elapsed_secs()) != format_elapsed(self.session_shown_secs)
    }

    pub fn note_session_label(&mut self) {
        self.session_shown_secs = self.session_elapsed_secs();
    }

    pub fn autosave_tick(&mut self) {
        if !self.is_open() {
            return;
        }
        let wait = autosave_wait(
            self.meta
                .as_ref()
                .map(|meta| meta.settings.autosave_seconds)
                .unwrap_or(2),
        );
        if !autosave_due(self.has_unsaved(), self.last_edit, Instant::now(), wait) {
            return;
        }
        self.save_all();
        if self.has_unsaved() {
            return;
        }
        self.status = "Autosaved locally.".into();
    }

    pub fn writing_clock_tick(&mut self) {
        if self.writing_day_needs_roll() {
            self.begin_writing_session();
        }
    }

    /// Open a mode, leaving focus mode. Choosing the mode that is already
    /// open does nothing. Returns whether anything changed.
    pub fn choose_mode(&mut self, mode: WorkspaceMode) -> bool {
        if self.mode == mode && !self.focus_mode {
            return false;
        }
        self.mode = mode;
        self.focus_mode = false;
        self.open_menu = None;
        true
    }

    /// The container the scene list shows: the one chosen in the library
    /// while it is still a container in the manuscript or the trash, or
    /// else the chapter of the selected scene, or else the first book.
    pub fn shown_container(&self) -> Option<Id> {
        let trash = self.binder.trash_root().map(|node| node.id);
        let containers = self.binder.manuscript_containers();
        let is_container = |id: Id| Some(id) == trash || containers.iter().any(|(row, _)| *row == id);
        self.library_selection
            .filter(|id| is_container(*id))
            .or_else(|| {
                self.selected
                    .and_then(|id| self.binder.get(id))
                    .filter(|node| matches!(node.kind, NodeKind::Scene | NodeKind::Note))
                    .and_then(|node| node.parent_id)
                    .filter(|id| is_container(*id))
            })
            .or_else(|| containers.first().map(|(id, _)| *id))
    }

    pub fn is_collapsed(&self, id: Id) -> bool {
        self.meta
            .as_ref()
            .is_some_and(|meta| meta.settings.collapsed.contains(&id))
    }

    /// Fold an item shut, or open it again. It is this computer's choice,
    /// saved with the theme.
    pub fn toggle_collapsed(&mut self, id: Id) {
        let Some(meta) = self.meta.as_mut() else {
            return;
        };
        let collapsed = &mut meta.settings.collapsed;
        match collapsed.iter().position(|item| *item == id) {
            Some(at) => {
                collapsed.remove(at);
            }
            None => collapsed.push(id),
        }
        meta.touch();
        self.settings_dirty = true;
        self.note_edit();
    }

    /// The binder's rows: the manuscript's books, parts, chapters, folders,
    /// and the scenes in them, each at its depth, leaving out what is inside
    /// a folded one. Narrowed by the Book tab's search or a saved filter, it
    /// holds the scenes that match and what they are in, unfolded.
    pub fn binder_rows(&self) -> Vec<BinderRow> {
        let mut rows = Vec::new();
        if let Some(draft) = self.binder.draft_root() {
            let shown = self.shown_scenes();
            self.push_rows(draft.id, 0, shown.as_ref(), &mut rows);
        }
        rows
    }

    /// The Notes' rows: its folders and notes, each at its depth, leaving out
    /// what is inside a folded folder. Their own search, and a keyword
    /// chosen in their tab, narrow them: to the notes that match and the
    /// folders they are in.
    pub fn note_rows(&self) -> Vec<BinderRow> {
        let Some(root) = self.binder.notes_root() else {
            return Vec::new();
        };
        let query = self.notes_query().trim().to_string();
        let hits = if query.is_empty() { HashSet::new() } else { self.manuscript_index.borrow().search(&query) };
        let mut rows = Vec::new();
        self.push_note_rows(root.id, 0, &query, &hits, &mut rows);
        rows
    }

    fn push_note_rows(&self, parent: Id, depth: u32, query: &str, hits: &HashSet<Id>, rows: &mut Vec<BinderRow>) {
        let in_notes = |node: &&BinderNode| matches!(node.kind, NodeKind::Folder | NodeKind::Note);
        let keyword = self.notes_keyword.as_deref();
        let narrowed = !query.is_empty() || keyword.is_some();
        let matches = |id: Id| {
            keyword.is_none_or(|wanted| self.binder.keywords_through(id).iter().any(|word| keyword_covers(wanted, word)))
                && binder_matches(&self.binder, id, query, hits)
        };
        let mut children: Vec<&BinderNode> = self.binder.children(Some(parent)).into_iter().filter(in_notes).collect();
        // Folders stay first, as arranged; the notes follow in the order chosen.
        match self.notes_order() {
            NotesOrder::Arranged => {}
            NotesOrder::Name => children.sort_by_key(|node| (node.kind == NodeKind::Note, node.title.to_lowercase())),
            NotesOrder::Changed => children.sort_by_key(|node| {
                (node.kind == NodeKind::Note, std::cmp::Reverse(self.note_times.get(&node.id).copied().unwrap_or(SystemTime::UNIX_EPOCH)))
            }),
        }
        for node in children {
            if depth > 64 {
                continue;
            }
            let inside = self.items_inside(node.id);
            let visible = !narrowed || matches(node.id) || inside.iter().any(|id| matches(*id));
            if !visible {
                continue;
            }
            let has_children = self.binder.children(Some(node.id)).into_iter().any(|child| in_notes(&child));
            let collapsed = has_children && !narrowed && self.is_collapsed(node.id);
            rows.push(self.binder_row(node, depth, has_children, collapsed));
            if has_children && !collapsed {
                self.push_note_rows(node.id, depth + 1, query, hits, rows);
            }
        }
    }

    /// Everything inside an item, at any depth.
    fn items_inside(&self, id: Id) -> Vec<Id> {
        let mut found = Vec::new();
        let mut open = vec![id];
        while let Some(at) = open.pop() {
            for child in self.binder.children(Some(at)) {
                found.push(child.id);
                open.push(child.id);
            }
        }
        found
    }

    /// A note or a folder of notes, in the chosen folder of notes or at the
    /// top of Notes. It is chosen and opened in the page.
    pub fn add_in_notes(&mut self, kind: NodeKind) -> Option<Id> {
        let root = self.binder.notes_root()?.id;
        let parent = self
            .selected
            .filter(|id| self.binder.get(*id).is_some_and(|node| node.kind == NodeKind::Folder) && self.binder.is_in_notes(*id))
            .unwrap_or(root);
        self.flush_editor();
        let id = self.create_node(kind, Some(parent))?;
        self.select_node(id);
        self.mode = WorkspaceMode::Writing;
        Some(id)
    }

    /// What is in `side`'s trash, under its row when it is open.
    pub fn trash_rows(&self, side: TrashSide) -> Vec<BinderRow> {
        self.binder.trashed(side).into_iter().map(|node| self.binder_row(node, 1, false, false)).collect()
    }

    /// Choose the book's trash or the notes': the trash root, shown as that
    /// side's.
    pub fn choose_trash(&mut self, side: TrashSide) {
        self.trash_side = side;
        self.confirm_empty_trash = false;
        if let Some(trash) = self.binder.trash_root().map(|node| node.id) {
            self.choose_library(trash);
            self.select_node(trash);
        }
    }

    fn push_rows(&self, parent: Id, depth: u32, shown: Option<&HashSet<Id>>, rows: &mut Vec<BinderRow>) {
        let in_binder = |node: &&BinderNode| {
            matches!(node.kind, NodeKind::Book | NodeKind::Part | NodeKind::Chapter | NodeKind::Folder | NodeKind::Scene)
        };
        let visible = |node: &BinderNode| match shown {
            None => true,
            Some(set) if node.kind == NodeKind::Scene => set.contains(&node.id),
            Some(set) => self.binder.scenes_under(node.id).iter().any(|(_, scene)| set.contains(scene)),
        };
        for node in self.binder.children(Some(parent)).into_iter().filter(in_binder) {
            if !visible(node) || depth > 64 {
                continue;
            }
            let has_children = self.binder.children(Some(node.id)).into_iter().filter(in_binder).any(&visible);
            let collapsed = has_children && shown.is_none() && self.is_collapsed(node.id);
            rows.push(self.binder_row(node, depth, has_children, collapsed));
            if has_children && !collapsed {
                self.push_rows(node.id, depth + 1, shown, rows);
            }
        }
    }

    fn binder_row(&self, node: &BinderNode, depth: u32, has_children: bool, collapsed: bool) -> BinderRow {
        let scene = node.kind == NodeKind::Scene;
        // The open scene's size as it is now; another's as last saved.
        let size = match (scene, node.document_id, &self.session) {
            (true, Some(document), Some(session)) if session.document_id() == document => (session.word_count(), session.char_count()),
            (true, Some(document), _) => self.text_sizes.get(&document).copied().unwrap_or_default(),
            _ => (0, 0),
        };
        let open_tasks = match (node.kind == NodeKind::Note, node.document_id, &self.session) {
            (true, Some(document), Some(session)) if session.document_id() == document => session.document().open_tasks(),
            (true, Some(document), _) => self.open_tasks.get(&document).copied().unwrap_or_default(),
            _ => 0,
        };
        let held: Vec<Id> = if scene {
            Vec::new()
        } else {
            self.binder.scenes_under(node.id).into_iter().map(|(_, id)| id).collect()
        };
        let finished = held
            .iter()
            .filter_map(|id| self.binder.get(*id))
            .filter(|held| ["done", "final"].contains(&held.status.trim().to_lowercase().as_str()))
            .count();
        BinderRow {
            id: node.id,
            depth,
            kind: node.kind,
            title: node.title.clone(),
            has_children,
            collapsed,
            status: if scene { node.status.clone() } else { String::new() },
            keywords: self.keyword_colors_of(node),
            left_out: self.binder.is_left_out(node.id),
            scenes: held.len(),
            finished,
            words: size.0,
            characters: size.1,
            open_tasks,
            compiles: (!node.kind.is_root() && self.binder.is_in_notes(node.id)).then_some(node.footnotes),
            color: binder_color_hex(&node.color).to_string(),
        }
    }

    /// The scenes the binder shows while it is narrowed, or `None` when it
    /// shows them all: a saved filter's matches from every book, and those
    /// the Book tab's search finds (`#plot`
    /// and `-#plot` are keywords; a chapter whose name matches keeps its
    /// scenes).
    pub fn shown_scenes(&self) -> Option<HashSet<Id>> {
        let filter = self.shown_filter();
        let searching = !self.search.trim().is_empty();
        if filter.is_none() && !searching {
            return None;
        }
        let scenes: Vec<Id> = match &filter {
            Some(filter) => self.filter_matches(filter).into_iter().map(|(_, scene)| scene).collect(),
            None => self
                .binder
                .draft_root()
                .map(|draft| self.binder.scenes_under(draft.id).into_iter().map(|(_, scene)| scene).collect())
                .unwrap_or_default(),
        };
        let query = KeywordQuery::parse(&self.search);
        let hits = self.manuscript_index.borrow().search(&query.text);
        let titled = |scene: Id| {
            !query.text.is_empty()
                && {
                    let mut at = self.binder.get(scene).and_then(|node| node.parent_id);
                    let mut found = false;
                    while let Some(node) = at.and_then(|id| self.binder.get(id)) {
                        if node.kind.is_root() {
                            break;
                        }
                        found |= homestead_search::matches_query(&node.title, &query.text);
                        at = node.parent_id;
                    }
                    found
                }
        };
        Some(
            scenes
                .into_iter()
                .filter(|scene| self.binder.keywords_match(*scene, &query.with, false, &query.without))
                .filter(|scene| titled(*scene) || binder_matches(&self.binder, *scene, &query.text, &hits))
                .collect(),
        )
    }

    /// Show a library row's scenes. A row of the manuscript or the trash
    /// opens Writing when another mode is open.
    pub fn choose_library(&mut self, id: Id) {
        self.library_selection = Some(id);
        self.filter_selection = None;
        self.open_menu = None;
        self.focus_mode = false;
        // A book chosen here is the current book: its words and target are
        // the ones shown, and it is the one exported.
        if self.binder.get(id).is_some_and(|node| node.kind == NodeKind::Book)
            && self.compile_book_id() != Some(id)
        {
            self.set_compile_book(id);
        }
        if !matches!(self.mode, WorkspaceMode::Writing | WorkspaceMode::MindMap | WorkspaceMode::Outliner) {
            self.mode = WorkspaceMode::Writing;
        }
    }

    /// An item's keywords with each one's color as a hex value.
    pub fn keyword_colors_of(&self, node: &BinderNode) -> Vec<(String, String)> {
        node.keywords
            .iter()
            .map(|word| (word.clone(), binder_color_hex(self.binder.keyword_color(word)).to_string()))
            .collect()
    }

    /// The saved filter chosen in the library, while it still exists.
    pub fn shown_filter(&self) -> Option<SavedFilter> {
        let id = self.filter_selection?;
        self.binder.filters.iter().find(|filter| filter.id == id).cloned()
    }

    /// A filter's matching scenes, each with what holds it. The text is
    /// looked up in the search index, which every save keeps current.
    fn filter_matches(&self, filter: &SavedFilter) -> Vec<(Id, Id)> {
        let with_text = (!filter.text.trim().is_empty())
            .then(|| self.manuscript_index.borrow().search(&filter.text));
        // A note no longer there matches nothing, so the filter shows that
        // rather than everything.
        self.binder
            .scenes_matching(filter)
            .into_iter()
            .filter(|scene| filter.entries.iter().all(|note| self.note_reaches(*note, *scene)))
            .filter(|scene| {
                with_text.as_ref().is_none_or(|hits| {
                    self.binder
                        .get(*scene)
                        .and_then(|node| node.document_id)
                        .is_some_and(|document| hits.contains(&document))
                })
            })
            .filter_map(|scene| Some((self.binder.get(scene)?.parent_id?, scene)))
            .collect()
    }

    /// What a saved filter looks for, a phrase each: "plot or harbor",
    /// "not draft", "with Mara", "Revise", "“dawn”". Its default name and
    /// its row's tooltip.
    pub fn filter_parts(&self, filter: &SavedFilter) -> Vec<String> {
        let mut parts = Vec::new();
        if !filter.keywords.is_empty() {
            parts.push(filter.keywords.join(if filter.any { " or " } else { " and " }));
        }
        parts.extend(filter.without.iter().map(|word| format!("not {word}")));
        parts.extend(
            filter.entries.iter().filter_map(|id| self.note_of(*id)).map(|note| format!("with {}", note.title)),
        );
        if !filter.status.trim().is_empty() {
            parts.push(filter.status.trim().to_string());
        }
        if !filter.text.trim().is_empty() {
            parts.push(format!("“{}”", filter.text.trim()));
        }
        parts
    }

    /// Show a saved filter's matches in the scene list.
    pub fn choose_filter(&mut self, id: Id) {
        self.filter_selection = Some(id);
        self.open_menu = None;
        self.focus_mode = false;
        if !matches!(self.mode, WorkspaceMode::Writing | WorkspaceMode::History) {
            self.mode = WorkspaceMode::Writing;
        }
    }

    /// Keep a new saved filter, and show it. A filter with no name is named
    /// for what it looks for.
    pub fn add_filter(&mut self, mut filter: SavedFilter) {
        if filter.name.trim().is_empty() {
            let parts = self.filter_parts(&filter);
            filter.name = if parts.is_empty() { "All scenes".into() } else { parts.join(", ") };
        }
        let id = filter.id;
        let status = match self.binder.filters.iter_mut().find(|kept| kept.id == id) {
            Some(kept) => {
                *kept = filter;
                "Filter changed."
            }
            None => {
                self.binder.filters.push(filter);
                "Filter saved."
            }
        };
        self.editing_filter = None;
        self.open_menu = None;
        if self.persist_binder() {
            self.status = status.into();
        }
        self.choose_filter(id);
    }

    /// Open the filter form on a saved filter, to change it.
    pub fn edit_filter(&mut self, id: Id) {
        self.editing_filter = Some(id);
        self.open_menu = Some(FrameMenu::Filter);
    }

    /// Open the filter form for a new filter, or close it.
    pub fn toggle_new_filter(&mut self) {
        let open = self.open_menu == Some(FrameMenu::Filter) && self.editing_filter.is_none();
        self.editing_filter = None;
        self.open_menu = if open { None } else { Some(FrameMenu::Filter) };
    }

    pub fn remove_filter(&mut self, id: Id) {
        self.binder.filters.retain(|filter| filter.id != id);
        if self.filter_selection == Some(id) {
            self.filter_selection = None;
        }
        if self.persist_binder() {
            self.status = "Filter removed. The scenes stay as they are.".into();
        }
    }

    pub fn add_keyword(&mut self, id: Id, name: &str) {
        if !name.trim().is_empty() && tidy_keyword(name).is_none() {
            self.status = format!("“{}” is not a keyword: each part around / needs a name.", name.trim());
            return;
        }
        if self.binder.add_keyword(id, name) {
            self.persist_binder();
        }
    }

    pub fn remove_keyword(&mut self, id: Id, name: &str) {
        if self.binder.remove_keyword(id, name) {
            self.persist_binder();
        }
    }

    pub fn cycle_keyword_color(&mut self, name: &str) {
        if self.binder.cycle_keyword_color(name) {
            self.persist_binder();
        }
    }

    /// The library's keyword list, without the children of a folded one.
    pub fn keyword_list(&self) -> Vec<KeywordRow> {
        let folded = |row: &KeywordRow| {
            self.folded_keywords
                .iter()
                .any(|parent| row.name.to_lowercase().starts_with(&format!("{}/", parent.to_lowercase())))
        };
        self.binder.keyword_tree(self.keyword_sort).into_iter().filter(|row| !folded(row)).collect()
    }

    /// Fold or unfold a keyword's children in the library's list.
    pub fn toggle_keyword_fold(&mut self, name: &str) {
        let before = self.folded_keywords.len();
        self.folded_keywords.retain(|kept| !same_keyword(kept, name));
        if self.folded_keywords.len() == before {
            self.folded_keywords.push(name.to_string());
        }
    }

    /// Narrow the notes to a keyword and what is nested under it, as their
    /// search narrows them; choosing it again lets it go. The book's list
    /// keeps its own filters. The Notes tab comes forward, so that what it
    /// narrows is in sight.
    pub fn choose_keyword(&mut self, name: &str) {
        if self.notes_keyword.as_deref().is_some_and(|kept| same_keyword(kept, name)) {
            self.notes_keyword = None;
            return;
        }
        self.notes_keyword = Some(name.to_string());
        self.library_tab = LibraryTab::Notes;
        self.open_menu = None;
    }

    /// Narrow the book to a keyword, as `#keyword` in the Book tab's search,
    /// and bring the Book tab forward; the same keyword again clears the
    /// search. The notes keep their own filters.
    pub fn show_keyword_in_book(&mut self, name: &str) {
        let asked = KeywordQuery::quoted(name);
        self.search = if self.search.trim() == asked { String::new() } else { asked };
        self.library_tab = LibraryTab::Book;
        self.open_menu = None;
    }

    /// Rename a keyword on every item that carries it, its children and
    /// saved filters with it. A name already in use merges the two, after a
    /// second Enter. The status line offers Undo.
    pub fn rename_keyword(&mut self, old: &str, typed: &str) {
        let Some(new) = tidy_keyword(typed) else {
            self.status = format!("“{}” is not a keyword: each part around / needs a name.", typed.trim());
            return;
        };
        if new == old.trim() {
            self.renaming_keyword = None;
            return;
        }
        let count = self.binder.items_with_keyword(old);
        let items = if count == 1 { "1 item".to_string() } else { format!("{count} items") };
        let merges = self.binder.keyword_merges(old, &new);
        let waiting = self.confirm_keyword_merge.as_ref().is_some_and(|(from, to)| from == old && *to == new);
        if merges && !waiting {
            self.confirm_keyword_merge = Some((old.to_string(), new.clone()));
            self.status = format!("“{new}” is in use: “{old}” joins it on {items}. Press Enter again to merge them.");
            return;
        }
        self.confirm_keyword_merge = None;
        let snapshot = KeywordSnapshot {
            items: self
                .binder
                .nodes
                .iter()
                .filter(|node| !node.keywords.is_empty())
                .map(|node| (node.id, node.keywords.clone()))
                .collect(),
            keywords: self.binder.keywords.clone(),
            filters: self.binder.filters.clone(),
            chosen: self.keyword_filter.clone(),
            notes_chosen: self.notes_keyword.clone(),
        };
        match self.binder.rename_keyword(old, &new) {
            Err(why) => self.status = why,
            Ok(_) => {
                if !self.persist_binder() {
                    return;
                }
                self.renaming_keyword = None;
                for chosen in [&mut self.keyword_filter, &mut self.notes_keyword] {
                    if chosen.as_deref().is_some_and(|kept| keyword_covers(old, kept)) {
                        *chosen = Some(new.clone());
                    }
                }
                self.status = if merges {
                    format!("Merged “{old}” into “{new}” on {items}.")
                } else {
                    format!("Renamed “{old}” to “{new}” on {items}.")
                };
                self.keyword_undo = Some(snapshot);
                self.offer_undo(UndoOffer::Keywords);
            }
        }
    }

    /// What the mind map has in its middle: the book the series menu
    /// chose, the only book, or the whole manuscript when it holds several.
    pub fn map_root(&self) -> Option<Id> {
        if let Some(book) = self.series_scope() {
            return Some(book);
        }
        match self.binder.manuscript_books().as_slice() {
            [book] => Some(book.id),
            _ => self.binder.draft_root().map(|draft| draft.id),
        }
    }

    /// Fold or unfold a branch of the mind map.
    pub fn toggle_map_fold(&mut self, id: Id) {
        if let Some(at) = self.folded_map.iter().position(|kept| *kept == id) {
            self.folded_map.remove(at);
        } else {
            self.folded_map.push(id);
        }
    }

    /// Zoom the mind map in or out from where it is, a fitted map from
    /// its natural size; `None` fits it to the window again.
    pub fn zoom_map(&mut self, by: Option<f64>) {
        self.map_zoom = by.map(|by| (self.map_zoom.unwrap_or(1.0) * by).clamp(0.25, 3.0));
    }

    /// The ideas the mind map shows besides the binder, each with the node
    /// it hangs from.
    pub fn map_extras(&self) -> Vec<crate::mindmap::Extra> {
        use crate::mindmap::{Extra, MapKind};
        self.mindmap
            .ideas
            .iter()
            .map(|idea| Extra { id: idea.id, kind: MapKind::Idea, joined: idea.attached.into_iter().collect() })
            .collect()
    }

    /// The whole mind map as it is drawn: the binder from `root`, ideas,
    /// and the nodes placed by hand.
    pub fn map_layout(&self, root: Id) -> crate::mindmap::MapLayout {
        let extras = self.map_extras();
        let placed: Vec<(Id, f64, f64)> = self.mindmap.positions.iter().map(|kept| (kept.id, kept.x, kept.y)).collect();
        crate::mindmap::layout_all_beside(&self.binder, root, self.map_beside(), &self.folded_map, &extras, &placed)
    }

    fn persist_mindmap(&mut self) -> bool {
        let Some(store) = &self.store else {
            return false;
        };
        match store.borrow().persist_mindmap(&self.mindmap) {
            Ok(()) => true,
            Err(err) => {
                self.status = format!("Could not save the mind map: {err}");
                false
            }
        }
    }

    /// Change the mind map's own things and save them.
    fn edit_map(&mut self, change: impl FnOnce(&mut MindMap) -> bool) -> bool {
        let changed = change(&mut self.mindmap);
        changed && self.persist_mindmap()
    }

    /// Choose a node on the map: a binder node is opened in the inspector
    /// as anywhere; an idea is the map's own choice. While a
    /// line is being drawn, the node is where it ends.
    pub fn choose_on_map(&mut self, id: Id) {
        if let Some(from) = self.map_join.take() {
            if from != id && self.edit_map(|map| map.add_line(from, id).is_some()) {
                self.status = "Joined. Write a word on the line under the map if it needs one.".into();
            }
            return;
        }
        if self.binder.get(id).is_some() {
            self.map_focus = None;
            self.select_node(id);
        } else {
            self.map_focus = Some(id);
        }
    }

    /// The node chosen on the map, idea or entry first.
    pub fn map_chosen(&self) -> Option<Id> {
        self.map_focus.or(self.selected)
    }

    /// Start drawing a line from a node; the next node clicked ends it.
    pub fn start_join(&mut self, from: Id) {
        self.map_join = Some(from);
        self.status = "Click the node to join it to. Escape lets it go.".into();
    }

    /// A new idea, hanging from the chosen node (or loose), chosen and
    /// named next.
    pub fn add_idea(&mut self, attached: Option<Id>) -> Id {
        let id = self.mindmap.add_idea(attached);
        self.persist_mindmap();
        self.map_focus = Some(id);
        self.status = "Added an idea. Name it under the map.".into();
        id
    }

    pub fn set_idea_title(&mut self, id: Id, title: String) {
        self.edit_map(|map| match map.ideas.iter_mut().find(|idea| idea.id == id) {
            Some(idea) if idea.title != title => {
                idea.title = title;
                true
            }
            _ => false,
        });
    }

    pub fn set_idea_note(&mut self, id: Id, note: String) {
        self.edit_map(|map| match map.ideas.iter_mut().find(|idea| idea.id == id) {
            Some(idea) if idea.note != note => {
                idea.note = note;
                true
            }
            _ => false,
        });
    }

    pub fn remove_idea(&mut self, id: Id) {
        if self.edit_map(|map| map.remove_idea(id)) {
            self.map_focus = None;
            self.status = "Idea removed.".into();
        }
    }

    pub fn set_line_label(&mut self, id: Id, label: String) {
        self.edit_map(|map| match map.lines.iter_mut().find(|line| line.id == id) {
            Some(line) if line.label != label => {
                line.label = label;
                true
            }
            _ => false,
        });
    }

    pub fn remove_line(&mut self, id: Id) {
        self.edit_map(|map| {
            let before = map.lines.len();
            map.lines.retain(|line| line.id != id);
            map.lines.len() != before
        });
    }

    /// Keep a node where the writer dropped it, in map units.
    pub fn place_on_map(&mut self, id: Id, x: f64, y: f64) {
        self.edit_map(|map| {
            map.place(id, x, y);
            true
        });
    }

    /// Put every node back where the map lays it out.
    pub fn tidy_map(&mut self) {
        if self.edit_map(|map| {
            let had = !map.positions.is_empty();
            map.positions.clear();
            had
        }) {
            self.status = "The map is laid out again.".into();
        }
    }

    /// Make an idea a scene: in the chapter or folder it hangs from (or the
    /// one it is dropped on), after the scene it hangs from, or where a new
    /// scene would go. Its title is the scene's, its note the context, and
    /// its lines go with it.
    pub fn idea_to_scene(&mut self, idea: Id, into: Option<Id>) -> Option<Id> {
        let found = self.mindmap.idea(idea)?.clone();
        let anchor = into.or(found.attached).and_then(|id| self.binder.get(id)).cloned();
        let (parent, after) = match anchor {
            Some(node) if self.binder.accepts(node.id, NodeKind::Scene) => {
                (Some(node.id), self.binder.children(Some(node.id)).last().map(|last| last.id))
            }
            Some(node) if node.kind == NodeKind::Scene => (node.parent_id, Some(node.id)),
            _ => (self.infer_parent(NodeKind::Scene), None),
        };
        self.flush_editor();
        let id = self.create_node(NodeKind::Scene, parent)?;
        if let Some(parent) = parent {
            let _ = self.binder.put_after(id, parent, after);
        }
        if let Some(node) = self.binder.get_mut(id) {
            if !found.title.trim().is_empty() {
                node.title = found.title.trim().to_string();
            }
            node.context = found.note.trim().to_string();
        }
        self.persist_binder();
        self.mindmap.idea_became(idea, id);
        self.persist_mindmap();
        self.map_focus = None;
        self.select_node(id);
        self.status = format!("“{}” is a scene now.", found.title.trim());
        self.offer_undo(UndoOffer::Added { id });
        Some(id)
    }

    /// Whether what is dragged on the map can be let go on `target`: a
    /// binder node where the binder allows it, an idea on any node (onto a
    /// chapter or folder it becomes a scene there).
    pub fn map_drop_allowed(&self, dragged: Id, target: Id) -> bool {
        if dragged == target {
            return false;
        }
        if self.binder.get(dragged).is_some() {
            return self.binder.drop_allowed_at(dragged, target, self.drop_place);
        }
        if self.mindmap.idea(dragged).is_some() {
            return true;
        }
        false
    }

    /// Let go of what is dragged on the map over `target`: a binder node
    /// moves there; an idea becomes a scene in a chapter or folder, or hangs
    /// from anything else.
    pub fn drop_on_map(&mut self, target: Id) {
        let Some(dragged) = self.dragging else {
            return;
        };
        if !self.map_drop_allowed(dragged, target) {
            self.end_drag();
            return;
        }
        if self.binder.get(dragged).is_some() {
            self.drop_in_binder(target);
            return;
        }
        self.end_drag();
        if self.mindmap.idea(dragged).is_some() {
            if self.binder.accepts(target, NodeKind::Scene) {
                self.idea_to_scene(dragged, Some(target));
            } else if self.edit_map(|map| match map.ideas.iter_mut().find(|idea| idea.id == dragged) {
                Some(idea) => {
                    idea.attached = Some(target);
                    true
                }
                None => false,
            }) {
                self.status = "The idea hangs from there now.".into();
            }
        }
    }

    /// The mind map as drawn now, the book's, the notes', or both, with
    /// its middle: the book's when it is shown. Laid out by its links, the
    /// middle is not on it.
    pub fn current_map(&self) -> Option<(Id, crate::mindmap::MapLayout)> {
        if self.map_show().by_links {
            return self.current_graph().map(|(root, graph)| (root, graph.map));
        }
        let root = self.map_middle()?;
        Some((root, self.map_layout(root)))
    }

    /// The middle of the map: the Notes root when the notes are alone.
    fn map_middle(&self) -> Option<Id> {
        let show = self.map_show();
        if show.notes && !show.book {
            return self.binder.notes_root().map(|node| node.id);
        }
        self.map_root()
    }

    /// The links the map draws, among the binder nodes on `map`, as Show
    /// says: between notes, and from the book to notes.
    pub fn map_links_drawn(&self, map: &crate::mindmap::MapLayout) -> Vec<crate::mindmap::MapLink> {
        let show = self.map_show();
        let book_links = show.book && show.book_links;
        if !show.notes || !(show.links || book_links) {
            return Vec::new();
        }
        let shown: Vec<Id> = map.nodes.iter().filter(|node| node.kind == crate::mindmap::MapKind::Binder).map(|node| node.id).collect();
        self.links_among(&shown)
            .into_iter()
            .filter(|link| if self.binder.is_in_notes(link.from) { show.links } else { book_links })
            .collect()
    }

    /// The map laid out by its links: what the trees shown hold, folded or
    /// not, but their folders and middles, by the links drawn.
    pub fn current_graph(&self) -> Option<(Id, crate::mindmap::graph::GraphLayout)> {
        use crate::mindmap::graph::{layout_graph, GraphItem};
        let root = self.map_middle()?;
        let tree = crate::mindmap::layout_all_beside(&self.binder, root, self.map_beside(), &[], &[], &[]);
        let items: Vec<GraphItem> = tree
            .nodes
            .iter()
            .filter(|node| node.parent.is_some())
            .filter_map(|node| self.binder.get(node.id))
            .filter(|node| node.kind != NodeKind::Folder)
            .map(|node| GraphItem { id: node.id, note: node.kind == NodeKind::Note })
            .collect();
        let links = self.map_links_drawn(&tree);
        let mut cache = self.graph_cache.borrow_mut();
        if let Some((_, _, graph)) = cache.as_ref().filter(|(kept_items, kept_links, _)| *kept_items == items && *kept_links == links) {
            return Some((root, graph.clone()));
        }
        let graph = layout_graph(&items, &links);
        *cache = Some((items, links, graph.clone()));
        Some((root, graph))
    }

    /// The Notes root, when the notes are shown beside the book.
    fn map_beside(&self) -> Option<Id> {
        let show = self.map_show();
        (show.book && show.notes).then(|| self.binder.notes_root().map(|node| node.id)).flatten()
    }

    /// What the mind map shows, as kept on this computer.
    pub fn map_show(&self) -> homestead_project::MapShow {
        self.meta.as_ref().map(|meta| meta.settings.map_show).unwrap_or_default()
    }

    /// Change what the map shows; never neither tree, and a depth of one
    /// to three.
    pub fn change_map_show(&mut self, change: impl FnOnce(&mut homestead_project::MapShow)) {
        let changed = self.meta.as_mut().is_some_and(|meta| {
            let before = meta.settings.map_show;
            let mut show = before;
            change(&mut show);
            show.depth = show.depth.clamp(1, 3);
            if show == before || !(show.book || show.notes) {
                return false;
            }
            meta.settings.map_show = show;
            meta.touch();
            true
        });
        if changed {
            self.settings_dirty = true;
            self.note_edit();
        }
    }

    /// Show the book or the notes on the map, or stop showing it; one of
    /// the two always stays.
    pub fn show_on_map(&mut self, notes: bool, shown: bool) {
        let before = self.map_show();
        self.change_map_show(|show| if notes { show.notes = shown } else { show.book = shown });
        if self.map_show() != before {
            self.map_focus = None;
        }
    }

    /// Let go of the chosen keywords, the notes' and the mind map's.
    /// Returns whether one was chosen.
    pub fn clear_keyword_filter(&mut self) -> bool {
        let notes = self.notes_keyword.take().is_some();
        self.keyword_filter.take().is_some() || notes
    }

    /// The search of the tab the library shows: the Notes tab has its own,
    /// and one list has one search.
    pub fn library_search(&self) -> &str {
        if self.library_tab == LibraryTab::Notes && !self.library_one_list() {
            &self.notes_search
        } else {
            &self.search
        }
    }

    pub fn library_search_mut(&mut self) -> &mut String {
        if self.library_tab == LibraryTab::Notes && !self.library_one_list() {
            &mut self.notes_search
        } else {
            &mut self.search
        }
    }

    /// What narrows the notes: their tab's search, or in one list the one
    /// search.
    pub fn notes_query(&self) -> &str {
        if self.library_one_list() { &self.search } else { &self.notes_search }
    }

    /// Whether the notes are narrowed, by their search or a keyword.
    pub fn notes_narrowed(&self) -> bool {
        !self.notes_query().trim().is_empty() || self.notes_keyword.is_some()
    }

    /// Whether the scene list, the mind map, and the outliner are narrowed
    /// to a keyword chosen in the library.
    pub fn narrowed(&self) -> bool {
        self.keyword_filter.is_some()
    }

    /// Whether a scene shows while they are narrowed: it carries the chosen
    /// keyword, or one nested under it, itself or through the chapter, part,
    /// or book it is in, as a saved filter matches; and the chosen story
    /// entry reaches it.
    pub fn chosen_allows(&self, id: Id) -> bool {
        self.keyword_filter
            .as_deref()
            .is_none_or(|wanted| self.binder.keywords_through(id).iter().any(|word| keyword_covers(wanted, word)))
    }

    /// The open scene's context: the scene, where it sits, and the entries
    /// that reach it.
    pub fn scene_context(&self, scene: Id) -> Option<homestead_context::SceneContext> {
        let sources = homestead_context::Sources {
            binder: &self.binder,
            note_text: &|id| self.item_text(id),
            mentions: &|id| self.link_index.get(&id).cloned().unwrap_or_default(),
        };
        homestead_context::scene_context(&sources, scene)
    }

    /// A chapter's, part's, book's, or folder's context: its own details,
    /// the synopses of what it holds, and the entries in it.
    pub fn level_context(&self, id: Id) -> Option<homestead_context::LevelContext> {
        let sources = homestead_context::Sources {
            binder: &self.binder,
            note_text: &|id| self.item_text(id),
            mentions: &|id| self.link_index.get(&id).cloned().unwrap_or_default(),
        };
        let mut context = homestead_context::level_context(&sources, id)?;
        // A folder's own text is its first context.
        if context.kind == NodeKind::Folder {
            context.about = self.item_text(id).trim().to_string();
        }
        Some(context)
    }

    /// The plain text of an item with text: the open one as it is on the page,
    /// any other as saved.
    fn item_text(&self, id: Id) -> String {
        let Some(document_id) = self.binder.get(id).and_then(|node| node.document_id) else {
            return String::new();
        };
        if let Some(session) = self.session.as_ref().filter(|session| session.document_id() == document_id) {
            return session.plain_text();
        }
        self.store
            .as_ref()
            .and_then(|store| store.borrow().load_document(document_id).ok())
            .map(|document| document.to_plain_text())
            .unwrap_or_default()
    }

    /// The note templates in the project's `templates/`: each file's name and
    /// the title a note made from it starts with.
    pub fn note_templates(&self) -> Vec<(String, String)> {
        self.store
            .as_ref()
            .map(|store| store.borrow().note_templates())
            .unwrap_or_default()
            .into_iter()
            .map(|(name, file)| (name, file.header.title))
            .collect()
    }

    /// A new note in `folder`, a copy of the template in `templates/<name>`:
    /// its title, keywords, and text. It is chosen and opened in the page.
    pub fn new_note_from_template(&mut self, folder: Id, name: &str) -> Option<Id> {
        let store = self.store.clone()?;
        let template = store.borrow().note_templates().into_iter().find(|(file, _)| file == name).map(|(_, file)| file);
        let Some(template) = template else {
            self.status = format!("The template {name} is no longer in templates/.");
            return None;
        };
        self.flush_editor();
        let id = self.create_node(NodeKind::Note, Some(folder))?;
        let title = if template.header.title.trim().is_empty() { "New note".to_string() } else { template.header.title.clone() };
        self.edit_node(id, |node| node.title = title.clone());
        // A template's keyword new to the project comes without a color, so
        // a note's color is only what the writer gives it.
        for word in template.header.other.list("tags").map(<[String]>::to_vec).unwrap_or_default() {
            let known = self.binder.keywords.iter().any(|kept| same_keyword(&kept.name, &word));
            if self.binder.add_keyword(id, &word) && !known {
                if let Some(added) = self.binder.keywords.iter_mut().find(|kept| same_keyword(&kept.name, &word)) {
                    added.color.clear();
                }
            }
        }
        self.persist_binder();
        self.select_node(id);
        let text = homestead_format::blocks_to_markdown(&template.blocks);
        self.apply_editor_markdown(&text);
        self.flush_editor();
        self.status = format!("Made “{title}” from a template. Rename it, then write.");
        Some(id)
    }

    /// Keep a note as a template in `templates/`: its title, keywords, and
    /// text, for new notes to start from.
    pub fn save_note_as_template(&mut self, id: Id) {
        self.flush_editor();
        let (Some(store), Some(node)) = (self.store.clone(), self.binder.get(id).cloned()) else {
            return;
        };
        let blocks = node
            .document_id
            .and_then(|document_id| store.borrow().load_document(document_id).ok())
            .map(|document| document.blocks)
            .unwrap_or_default();
        let mut other = homestead_format::Header::default();
        other.set_list("tags", &node.keywords);
        let file = homestead_format::SceneFile {
            header: homestead_format::SceneHeader { title: node.title.clone(), other, ..Default::default() },
            blocks,
        };
        let saved = store.borrow().save_note_template(&file);
        self.status = match saved {
            Ok(name) => format!("“{}” is a template now, in templates/{name}.", node.title),
            Err(err) => format!("Could not keep it as a template: {err}"),
        };
    }

    /// Copy a file into the project for the open note, and give the Markdown
    /// that links to it from the note's file in `notes/`.
    pub fn attach_file_to_note(&mut self, id: Id, source: PathBuf) -> Option<String> {
        let store = self.store.clone()?;
        let name = source.file_name().and_then(|name| name.to_str()).unwrap_or("file").to_string();
        let copied = store.borrow().attach_file(id, &source);
        match copied {
            Ok(path) => {
                self.status = format!("{name} copied into attachments/.");
                let label: String = name.chars().filter(|ch| !matches!(ch, '[' | ']' | '\\')).collect();
                Some(format!("[{label}](../{path})"))
            }
            Err(err) => {
                self.status = format!("Could not attach {name}: {err}");
                None
            }
        }
    }

    /// Open a menu, or close it when it is the one already open.
    pub fn toggle_menu(&mut self, menu: FrameMenu) {
        self.open_menu = if self.open_menu == Some(menu) { None } else { Some(menu) };
    }

    /// Show a folded panel over the page, or close it when it is showing.
    pub fn toggle_overlay(&mut self, panel: FoldedPanel) {
        self.open_menu = None;
        self.overlay = if self.overlay == Some(panel) { None } else { Some(panel) };
    }

    /// Close the shortcuts window, or else the open menu, or else the panel
    /// shown over the page. Escape does this before anything else. Returns
    /// whether one was open.
    pub fn close_popup(&mut self) -> bool {
        std::mem::take(&mut self.show_shortcuts)
            || std::mem::take(&mut self.quick_open)
            || std::mem::take(&mut self.command_list)
            || std::mem::take(&mut self.compile_open)
            || self.item_menu.take().is_some()
            || self.open_menu.take().is_some()
            || self.overlay.take().is_some()
    }

    /// Cancel a delete or restore that is waiting for its second click.
    /// Returns whether one was waiting.
    pub fn cancel_confirmation(&mut self) -> bool {
        let waiting = self.confirm_backup.take().is_some()
            | self.confirm_kept.take().is_some()
            | std::mem::take(&mut self.confirm_empty_trash)
            | self.confirm_keyword_merge.take().is_some()
            | self.map_join.take().is_some();
        if waiting {
            self.status = "Cancelled.".into();
        }
        waiting
    }

    pub fn has_unsaved(&self) -> bool {
        self.settings_dirty
            || self.binder_dirty
            || self.session.as_ref().is_some_and(EditorSession::is_dirty)
            || self.side.as_ref().and_then(|page| page.session.as_ref()).is_some_and(EditorSession::is_dirty)
    }

    fn note_edit(&mut self) {
        self.last_edit = Some(Instant::now());
    }

    fn begin_writing_session(&mut self) {
        if self.session.as_ref().is_some_and(EditorSession::is_dirty) {
            self.flush_editor();
        }
        let counts = self.book_outline_counts(false);
        let now = Timestamp::now().to_rfc3339();
        let today = local_day();
        let Some(meta) = &mut self.meta else {
            return;
        };
        meta.settings.writing.open_books(&today, &now, &counts);
        meta.touch();
        let meta = meta.clone();
        self.session_baseline = self
            .compile_book_id()
            .and_then(|book| counts.iter().find(|(id, _)| *id == book).map(|(_, words)| *words))
            .unwrap_or(0);
        self.session_started = Some(Instant::now());
        self.session_shown_secs = 0;
        let Some(store) = &self.store else {
            return;
        };
        if let Err(err) = store.borrow().persist_meta(&meta) {
            self.status = format!("Could not save writing statistics: {err}");
        }
    }

    fn note_writing_activity(&mut self) {
        let Some(meta) = &mut self.meta else {
            return;
        };
        if meta.settings.writing.session_started_at.is_empty() {
            return;
        }
        meta.settings.writing.note_activity(&Timestamp::now().to_rfc3339());
    }

    fn reindex_manuscript(&mut self) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let Ok(documents) = store.borrow().load_all_documents() else {
            return;
        };
        let owned: Vec<(Id, String)> = documents
            .iter()
            .map(|document| (document.id, document.to_plain_text()))
            .collect();
        self.text_sizes = documents.iter().map(|document| (document.id, (document.word_count(), document.char_count()))).collect();
        self.open_tasks = documents.iter().map(|document| (document.id, document.open_tasks())).collect();
        self.note_headings = documents.iter().map(|document| (document.id, headings_of(document))).collect();
        let pairs: Vec<(Id, &str)> = owned.iter().map(|(id, text)| (*id, text.as_str())).collect();
        if let Err(err) = self.manuscript_index.borrow_mut().replace_all(&pairs) {
            self.status = format!("Search index failed: {err}");
        }
        self.link_index.clear();
        self.text_links.clear();
        self.openings.clear();
        for (id, text) in &owned {
            self.index_links(*id, text);
        }
        // A book or a part has a context and no text.
        let with_context: Vec<Id> = self.binder.nodes.iter().filter(|node| !node.context.is_empty()).map(|node| node.id).collect();
        for id in with_context {
            self.relink(id);
        }
    }

    /// Note what `text`, the text of item `id`, links to, and its first line.
    fn index_links(&mut self, id: Id, text: &str) {
        let written = homestead_storage::links_in(text);
        if written.is_empty() {
            self.text_links.remove(&id);
        } else {
            self.text_links.insert(id, written);
        }
        self.relink(id);
        self.openings.insert(id, opening_of(text));
    }

    /// What item `id` links to, its text and its context together: a
    /// `[[link]]` in a context counts wherever a link counts.
    fn relink(&mut self, id: Id) {
        let mut titles: Vec<String> = self.text_links.get(&id).cloned().unwrap_or_default();
        if let Some(node) = self.binder.get(id) {
            titles.extend(homestead_storage::links_in(&node.context));
        }
        if titles.is_empty() {
            self.link_index.remove(&id);
        } else {
            self.link_index.insert(id, titles.iter().map(|title| title.to_lowercase()).collect());
        }
    }

    fn note_session_for_search(&mut self) {
        let Some(session) = &self.session else {
            return;
        };
        if !session.is_dirty() {
            return;
        }
        let id = session.document_id();
        let text = session.plain_text();
        self.index_links(id, &text);
        self.manuscript_index.borrow_mut().set_pending(id, text);
    }

    /// The note with this title, under Notes and not in the trash.
    pub fn note_titled(&self, title: &str) -> Option<Id> {
        self.binder
            .nodes
            .iter()
            .find(|node| {
                node.kind == NodeKind::Note
                    && node.deleted_at.is_none()
                    && self.binder.is_in_notes(node.id)
                    && homestead_format::same_title(&node.title, title)
            })
            .map(|node| node.id)
    }

    /// What the open text's embeds of this note show, read from its file:
    /// by the heading in lowercase, "" for the whole note.
    fn embeds_of(&self, node: &BinderNode, embedded: &[homestead_format::WikiLink], open: Option<Id>) -> Vec<(String, String)> {
        let wanted: Vec<&homestead_format::WikiLink> = embedded.iter().filter(|link| homestead_format::same_title(&link.title, &node.title)).collect();
        let (Some(document), Some(store)) = (node.document_id.filter(|id| Some(*id) != open), self.store.as_ref()) else {
            return Vec::new();
        };
        if wanted.is_empty() {
            return Vec::new();
        }
        let Ok(document) = store.borrow().load_document(document) else {
            return Vec::new();
        };
        let mut out: Vec<(String, String)> = Vec::new();
        for link in wanted {
            let key = link.heading.as_deref().unwrap_or("").to_lowercase();
            if out.iter().any(|(seen, _)| *seen == key) {
                continue;
            }
            let blocks = homestead_format::embedded_blocks(&document.blocks, link.heading.as_deref());
            // A heading the note has not is not sent; the page says so.
            if link.heading.is_some() && blocks.is_empty() && !document.blocks.iter().any(|block| matches!(block.kind, BlockKind::Heading { .. }) && link.heading.as_deref().is_some_and(|heading| homestead_format::same_title(&block.plain_text(), heading))) {
                continue;
            }
            out.push((key, homestead_format::blocks_to_markdown(&blocks)));
        }
        out
    }

    /// Every note a `[[link]]` can point at, with what a link to it shows
    /// as its tip: where it is, and its first line.
    pub fn note_link_targets(&self) -> Vec<LinkTarget> {
        self.link_targets_for(self.session.as_ref())
    }

    /// The notes a link on the side page can point at, as the main page's.
    pub fn side_link_targets(&self) -> Vec<LinkTarget> {
        self.link_targets_for(self.side.as_ref().and_then(|page| page.session.as_ref()))
    }

    /// The notes a link can point at, for the page that holds `open`.
    fn link_targets_for(&self, open: Option<&EditorSession>) -> Vec<LinkTarget> {
        // The embeds in the open text, each a line of its own.
        let embedded: Vec<homestead_format::WikiLink> = open
            .map(|session| {
                session
                    .document()
                    .blocks
                    .iter()
                    .filter(|block| matches!(block.kind, BlockKind::Paragraph { .. }))
                    .filter_map(|block| homestead_format::embed(&block.plain_text()))
                    .collect()
            })
            .unwrap_or_default();
        let mut targets: Vec<LinkTarget> = self
            .binder
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Note && node.deleted_at.is_none() && self.binder.is_in_notes(node.id))
            .map(|node| {
                let folder = node.parent_id.and_then(|id| self.binder.get(id)).map(|up| up.title.clone()).unwrap_or_default();
                let start = self.openings.get(&node.id).cloned().unwrap_or_default();
                let first: String = start.lines().next().unwrap_or_default().chars().take(160).collect();
                let tip = if first.is_empty() { folder.clone() } else { format!("{folder}: {first}") };
                // The open note's headings as they are now; another's as saved.
                let headings = match (node.document_id, open) {
                    (Some(document), Some(session)) if session.document_id() == document => headings_of(session.document()),
                    (Some(document), _) => self.note_headings.get(&document).cloned().unwrap_or_default(),
                    _ => Vec::new(),
                };
                let headings = headings.into_iter().filter(|heading| !heading.is_empty()).collect();
                let embeds = self.embeds_of(node, &embedded, open.map(|session| session.document_id()));
                LinkTarget { title: node.title.clone(), tip, folder, start, aliases: node.aliases.clone(), headings, embeds }
            })
            .collect();
        targets.sort_by_key(|target| target.title.to_lowercase());
        targets
    }

    /// Open the note a `[[link]]` names, or say there is none.
    pub fn open_note_titled(&mut self, title: &str) {
        // `Note#Heading` opens the note at that heading.
        let (title, heading) = homestead_format::split_heading(title);
        match self.note_titled(&title) {
            Some(id) => {
                self.flush_editor();
                self.select_node(id);
                self.mode = WorkspaceMode::Writing;
                self.open_at_heading = heading;
            }
            None => self.status = format!("No note is called “{}”. Make one under Notes, or check the spelling.", title.trim()),
        }
    }

    /// The scenes, chapters, and notes whose text links to `note` with
    /// `[[…]]`, in binder order.
    pub fn mentions_of(&self, note: Id) -> Vec<Id> {
        let Some(title) = self.binder.get(note).map(|node| node.title.to_lowercase()) else {
            return Vec::new();
        };
        self.binder
            .nodes
            .iter()
            .filter(|node| node.id != note && node.deleted_at.is_none())
            .filter(|node| self.link_index.get(&node.id).is_some_and(|titles| titles.iter().any(|seen| seen.trim() == title.trim())))
            .map(|node| node.id)
            .collect()
    }

    /// Link a note to a binder item from Context, or take the link away.
    pub fn set_note_link(&mut self, note: Id, item: Id, linked: bool) {
        self.edit_node(note, |node| {
            node.links.retain(|id| *id != item);
            if linked {
                node.links.push(item);
            }
        });
        self.save_all();
        self.refresh_named_here();
    }

    pub fn backup(&mut self) {
        self.save_all();
        if let Some(store) = &self.store {
            match store.borrow().backup() {
                Ok(path) => self.status = format!("Backup written to {}", path.display()),
                Err(err) => self.status = format!("Backup failed: {err}"),
            }
        }
    }

    pub fn snapshot(&mut self) {
        self.flush_editor();
        if let (Some(store), Some(session)) = (&self.store, &self.session) {
            match store.borrow().snapshot_document(session.document(), "manual") {
                Ok(_) => self.status = "Snapshot saved locally.".into(),
                Err(err) => self.status = format!("Snapshot failed: {err}"),
            }
        }
    }

    pub fn snapshots_for_selected(&self) -> Vec<SnapshotInfo> {
        let Some(doc_id) = self.selected_node().and_then(|node| node.document_id) else {
            return Vec::new();
        };
        self.store
            .as_ref()
            .and_then(|store| store.borrow().list_snapshots(doc_id).ok())
            .unwrap_or_default()
    }

    /// Show what changed between a snapshot and the current text. Asking for
    /// the snapshot that is already open closes the comparison.
    pub fn compare_snapshot(&mut self, snapshot_id: Id) {
        if self.compare_snapshot == Some(snapshot_id) {
            self.close_comparison();
            return;
        }
        self.compare_snapshot = Some(snapshot_id);
        self.compare_against = None;
        self.compare_revision = None;
    }

    /// The earlier synced versions of the selected scene, newest first.
    /// Empty when the project is not synced.
    pub fn scene_revisions(&self) -> Vec<Revision> {
        let (Some(root), Some(path)) = (self.project_root(), self.selected_file()) else {
            return Vec::new();
        };
        if !git::is_connected(&root) {
            return Vec::new();
        }
        git::revisions(&root, &path).unwrap_or_default()
    }

    fn selected_file(&self) -> Option<String> {
        let id = self.selected_node()?.document_id?;
        self.store.as_ref()?.borrow().file_of(id)
    }

    /// The selected scene as it was in an earlier version.
    fn revision_document(&self, earlier: &Earlier) -> homestead_core::Result<Document> {
        let missing = || homestead_core::Error::message("no scene is selected");
        let (Some(root), Some(store)) = (self.project_root(), self.store.as_ref()) else {
            return Err(missing());
        };
        let path = self.selected_file().ok_or_else(missing)?;
        let id = self.selected_node().and_then(|node| node.document_id).ok_or_else(missing)?;
        let html = match earlier {
            Earlier::Sync(commit) => git::file_at(&root, commit, &path)?,
            Earlier::Kept(kept_as) => store.borrow().read_kept_file(kept_as)?,
        };
        Ok(scene_document(&html, id))
    }

    /// Compare the selected scene with an earlier version. Asking for the
    /// one already open closes the comparison.
    pub fn compare_with_revision(&mut self, earlier: Earlier) {
        if self.compare_revision.as_ref() == Some(&earlier) {
            self.close_comparison();
            return;
        }
        self.compare_snapshot = None;
        self.compare_against = None;
        self.compare_revision = Some(earlier);
    }

    /// Put the selected scene's text back as it was in an earlier version.
    /// One undo step, so Ctrl+Z brings the current text back.
    pub fn restore_revision(&mut self, earlier: &Earlier) {
        let status = match earlier {
            Earlier::Sync(_) => "Restored the scene as it was at that sync. Undo brings the current text back.",
            Earlier::Kept(_) => "Restored the version changed outside the program. Undo brings the current text back.",
        };
        match self.revision_document(earlier) {
            Ok(found) => self.edit_text(status, |document| {
                document.blocks = found.blocks;
                true
            }),
            Err(err) => self.status = format!("Could not restore that version: {err}"),
        }
    }

    /// Files kept beside a project file because it was changed outside the
    /// program, newest first, each with whether it is the selected scene's.
    pub fn kept_files(&self) -> Vec<(SetAside, bool)> {
        let Some(store) = &self.store else {
            return Vec::new();
        };
        let selected = self.selected_file();
        let kept = store.borrow().kept_files().unwrap_or_default();
        kept.into_iter()
            .map(|item| {
                let mine = selected.as_ref() == Some(&item.file);
                (item, mine)
            })
            .collect()
    }

    /// Delete a kept file. The first click asks; the second deletes.
    pub fn request_kept_removal(&mut self, kept_as: String) {
        if self.confirm_kept.as_ref() != Some(&kept_as) {
            self.confirm_kept = Some(kept_as);
            self.status = "Click delete again to delete the kept file.".into();
            return;
        }
        self.confirm_kept = None;
        if self.compare_revision == Some(Earlier::Kept(kept_as.clone())) {
            self.close_comparison();
        }
        let Some(store) = &self.store else {
            return;
        };
        let removed = store.borrow().remove_kept_file(&kept_as);
        self.status = match removed {
            Ok(()) => format!("Deleted {kept_as}."),
            Err(err) => format!("Could not delete {kept_as}: {err}"),
        };
    }

    /// Compare the open snapshot with another snapshot of the same document.
    /// `None` compares it with the current text.
    pub fn set_compare_against(&mut self, other: Option<Id>) {
        self.compare_against = other.filter(|id| Some(*id) != self.compare_snapshot);
    }

    pub fn close_comparison(&mut self) {
        self.compare_snapshot = None;
        self.compare_against = None;
        self.compare_revision = None;
    }

    /// Nothing is written: both sides are read, and the live document and the
    /// snapshots stay as they are.
    pub fn snapshot_comparison(&self) -> Option<Result<SnapshotComparison, String>> {
        if let Some(earlier) = &self.compare_revision {
            let doc_id = self.selected_node().and_then(|node| node.document_id)?;
            let label = match earlier {
                Earlier::Sync(commit) => self
                    .scene_revisions()
                    .into_iter()
                    .find(|revision| &revision.commit == commit)
                    .map(|revision| format!("Synced {}", revision.date))
                    .unwrap_or_else(|| "An earlier sync".into()),
                Earlier::Kept(_) => "Changed outside".into(),
            };
            let result = self.revision_document(earlier).and_then(|old| {
                self.current_document(doc_id).map(|new| SnapshotComparison {
                    older: label,
                    newer: "Current text".into(),
                    diff: compare_documents(&old, &new),
                })
            });
            return Some(result.map_err(|err| err.to_string()));
        }
        let chosen = self.compare_snapshot?;
        let store = self.store.as_ref()?;
        let doc_id = self.selected_node().and_then(|node| node.document_id)?;
        let snapshots = store.borrow().list_snapshots(doc_id).ok()?;
        // The list is newest first.
        let chosen_at = snapshots.iter().position(|item| item.id == chosen)?;
        let other_at = self
            .compare_against
            .and_then(|id| snapshots.iter().position(|item| item.id == id));
        let name = |index: usize| {
            let item = &snapshots[index];
            format!("{} · {}", item.label, item.created_label())
        };
        let load = |index: usize| store.borrow().load_snapshot(snapshots[index].id);

        let result = match other_at {
            Some(other_at) => {
                let (old_at, new_at) = (chosen_at.max(other_at), chosen_at.min(other_at));
                load(old_at).and_then(|old| {
                    load(new_at).map(|new| SnapshotComparison {
                        older: name(old_at),
                        newer: name(new_at),
                        diff: compare_documents(&old, &new),
                    })
                })
            }
            None => load(chosen_at).and_then(|old| {
                self.current_document(doc_id).map(|new| SnapshotComparison {
                    older: name(chosen_at),
                    newer: "Current text".into(),
                    diff: compare_documents(&old, &new),
                })
            }),
        };
        Some(result.map_err(|err| err.to_string()))
    }

    /// The open editing session when it holds this document, so text that is
    /// not saved yet is still compared. Otherwise the saved document.
    fn current_document(&self, doc_id: Id) -> homestead_core::Result<Document> {
        if let Some(session) = self.session.as_ref().filter(|s| s.document_id() == doc_id) {
            return Ok(session.document().clone());
        }
        match &self.store {
            Some(store) => store.borrow().load_document(doc_id),
            None => Err(homestead_core::Error::message("no project is open")),
        }
    }

    pub fn backups(&self) -> Vec<BackupInfo> {
        self.store
            .as_ref()
            .and_then(|store| store.borrow().list_backups().ok())
            .unwrap_or_default()
    }

    pub fn restore_snapshot(&mut self, snapshot_id: Id) {
        self.flush_editor();
        let Some(store) = &self.store else {
            return;
        };
        let restored = store.borrow().restore_snapshot(snapshot_id);
        self.show_restored(restored, "Snapshot");
    }

    /// Put back the selected scene's text from a backup; the rest of the
    /// project stays as it is.
    pub fn restore_scene_from_backup(&mut self, path: PathBuf) {
        self.flush_editor();
        let (Some(store), Some(id)) = (&self.store, self.selected_node().and_then(|node| node.document_id)) else {
            return;
        };
        let restored = store.borrow().restore_scene_from_backup(&path, id);
        self.show_restored(restored, "Scene");
    }

    fn show_restored(&mut self, restored: homestead_core::Result<Document>, what: &str) {
        match restored {
            Ok(document) => {
                let id = document.id;
                let text = document.to_plain_text();
                let indexed = self.manuscript_index.borrow_mut().upsert(id, &text);
                let session = EditorSession::new(document);
                self.sync_editor_from_session(&session);
                self.session = Some(session);
                self.status = match indexed {
                    Ok(()) => format!("{what} restored locally. Previous text was saved as a pre-restore snapshot."),
                    Err(err) => format!("{what} restored, but search index failed: {err}"),
                };
            }
            Err(err) => self.status = format!("Could not restore {}: {err}", what.to_lowercase()),
        }
    }

    pub fn request_backup_restore(&mut self, path: PathBuf) {
        if self.confirm_backup.as_ref() == Some(&path) {
            self.restore_backup_file(path);
        } else {
            self.confirm_backup = Some(path);
            self.status =
                "Click restore again to replace the live project with this local backup. A safety copy is written first."
                    .into();
        }
    }

    fn restore_backup_file(&mut self, path: PathBuf) {
        self.confirm_backup = None;
        self.flush_editor();
        let Some(store) = self.store.clone() else {
            return;
        };
        let restored = store.borrow_mut().restore_backup(&path);
        match restored {
            Ok(()) => self.reload_after_backup(
                "Restored local backup. A safety copy of the previous live project was saved first.",
            ),
            Err(err) => self.status = format!("Could not restore backup: {err}"),
        }
    }

    fn reload_after_backup(&mut self, status: &str) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let (meta, binder) = {
            let store = store.borrow();
            (store.load_meta(), store.load_binder())
        };
        match (meta, binder) {
            (Ok(meta), Ok(binder)) => {
                let previous = self.selected;
                // The texts open were the backup's; read them again.
                self.side = None;
                self.parked.clear();
                self.tabs.retain(|id| binder.get(*id).is_some());
                self.meta = Some(meta);
                self.binder = binder;
                self.session = None;
                self.editor_text.clear();
                    self.editor_epoch += 1;
                self.status = status.into();
                if let Some(id) = previous.filter(|id| self.binder.get(*id).is_some()) {
                    self.select_node(id);
                } else if let Some(id) = self.opening_scene() {
                    self.select_node(id);
                }
                self.reindex_manuscript();
                self.read_note_times();
                self.begin_writing_session();
                self.load_speller();
                self.diagnostic_texts = Rc::new(HashMap::new());
                self.note_open_problems();
            }
            (Err(err), _) | (_, Err(err)) => {
                self.status = format!("Backup restored, but reload failed: {err}");
            }
        }
    }

    pub fn undo(&mut self) {
        let structure = self.undo_is_structure_step();
        if let Some(session) = &mut self.session {
            if session.undo() {
                self.editor_text = session.plain_text();
                self.editor_epoch = self.editor_epoch.saturating_add(1);
                self.note_edit();
                self.note_session_for_search();
                if structure {
                    self.undo_structure_step();
                }
            }
        }
    }

    pub fn redo(&mut self) {
        if let Some(session) = &mut self.session {
            if session.redo() {
                self.editor_text = session.plain_text();
                self.editor_epoch = self.editor_epoch.saturating_add(1);
                self.note_edit();
                self.note_session_for_search();
            }
        }
    }

    pub fn add_node(&mut self, kind: NodeKind) {
        self.flush_editor();
        let parent_id = self.infer_parent(kind);
        self.create_node(kind, parent_id);
    }

    /// Add a node from the mind map: a child of `from` with Tab (a chapter
    /// in a book or part, a scene in a chapter or folder), or the next one
    /// beside it with Enter, of its kind. It is chosen and its name opened
    /// to type; the status line offers to take it away again.
    pub fn add_from_map(&mut self, from: Id, child: bool) -> Option<Id> {
        let node = self.binder.get(from)?.clone();
        let (kind, parent, after) = if child {
            let kind = match node.kind {
                NodeKind::DraftRoot => NodeKind::Book,
                NodeKind::Book | NodeKind::Part => NodeKind::Chapter,
                // Under Notes, a folder or the root holds notes.
                NodeKind::NotesRoot => NodeKind::Note,
                NodeKind::Folder if self.binder.is_in_notes(from) => NodeKind::Note,
                NodeKind::Chapter | NodeKind::Folder => NodeKind::Scene,
                _ => return None,
            };
            (kind, Some(from), self.binder.children(Some(from)).last().map(|last| last.id))
        } else {
            if node.kind.is_root() {
                return None;
            }
            (node.kind, node.parent_id, Some(from))
        };
        self.flush_editor();
        let id = self.create_node(kind, parent)?;
        if let Some(parent) = parent {
            if self.binder.put_after(id, parent, after).is_ok() {
                self.persist_binder();
            }
        }
        self.folded_map.retain(|folded| Some(*folded) != parent);
        let title = self.binder.get(id).map(|node| node.title.clone()).unwrap_or_default();
        self.status = format!("Added “{title}”. Type its name, then Enter.");
        self.offer_undo(UndoOffer::Added { id });
        self.renaming = Some(id);
        Some(id)
    }

    /// Make a binder item at the end of `parent`, with its document, and
    /// choose it.
    fn create_node(&mut self, kind: NodeKind, parent_id: Option<Id>) -> Option<Id> {
        let sort = self.binder.next_sort_index(parent_id);
        let title = match kind {
            NodeKind::Chapter => format!(
                "Chapter {}",
                self.binder
                    .nodes
                    .iter()
                    .filter(|node| node.kind == NodeKind::Chapter)
                    .count()
                    + 1
            ),
            NodeKind::Scene => format!(
                "Scene {}",
                self.binder
                    .nodes
                    .iter()
                    .filter(|node| node.kind == NodeKind::Scene)
                    .count()
                    + 1
            ),
            NodeKind::Note => "New note".into(),
            NodeKind::Folder => "New folder".into(),
            NodeKind::Part => "New part".into(),
            NodeKind::Book => format!("Book {}", self.binder.manuscript_books().len() + 1),
            other => other.icon_label().to_string(),
        };
        let mut node = BinderNode::new(kind, title, parent_id, sort);
        // Under Notes, a new item is compiled as footnotes when its folder is.
        node.footnotes = parent_id.and_then(|parent| self.binder.get(parent)).is_some_and(|parent| parent.footnotes);
        let new_id = node.id;
        if let Some(store) = &self.store {
            if let Err(err) = store.borrow().upsert_node(&node) {
                self.status = format!("Could not add item: {err}");
                return None;
            }
            if let Some(doc_id) = node.document_id {
                let document = homestead_document::Document::new(doc_id);
                if let Err(err) = store.borrow().save_document(&document) {
                    self.status = format!("Could not create document: {err}");
                    return None;
                }
            }
        }
        self.binder.nodes.push(node);
        self.select_node(new_id);
        self.status = "Added to binder.".into();
        Some(new_id)
    }

    /// Write the whole project as a folder of Markdown files inside `parent`,
    /// for reading it or for another writing program.
    pub fn export_markdown_folder(&mut self, parent: PathBuf) {
        self.save_all();
        let (Some(store), Some(meta)) = (&self.store, &self.meta) else {
            return;
        };
        let target = parent.join(format!("{} (Markdown)", sanitize(&meta.title)));
        let exported = store.borrow().export_markdown(&target);
        self.status = match exported {
            Ok(count) => format!("Exported {count} files as Markdown to {}.", target.display()),
            Err(err) => format!("Could not export as Markdown: {err}"),
        };
    }

    /// Bring Markdown files in as new scenes, in the order given, where a new
    /// scene would go. A file that cannot be read is named in the status
    /// line, and the others are still brought in.
    pub fn import_markdown_files(&mut self, paths: Vec<PathBuf>) {
        self.flush_editor();
        let Some(store) = self.store.clone() else {
            return;
        };
        let parent = self.infer_parent(NodeKind::Scene);
        let (mut last, mut failed, mut tagged) = (None, Vec::new(), false);
        for path in &paths {
            let name = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            let sort = self.binder.next_sort_index(parent);
            let imported = std::fs::read_to_string(path)
                .map_err(|err| err.to_string())
                .and_then(|text| {
                    store
                        .borrow()
                        .import_markdown_scene(&text, &name, parent, sort)
                        .map_err(|err| err.to_string())
                });
            match imported {
                Ok((mut node, document)) => {
                    let _ = self.manuscript_index.borrow_mut().upsert(node.id, &document.to_plain_text());
                    let id = node.id;
                    last = Some(id);
                    // Its `tags:` join the project's keywords, a new one
                    // with the next color, one in use as it is spelled.
                    let keywords = std::mem::take(&mut node.keywords);
                    self.binder.nodes.push(node);
                    for word in &keywords {
                        tagged |= self.binder.add_keyword(id, word);
                    }
                }
                Err(err) => failed.push(format!("{name}: {err}")),
            }
        }
        // A label in a file's front matter comes in as a keyword too.
        if self.binder.fold_labels_into_keywords() || tagged {
            self.persist_binder();
        }
        if let Some(id) = last {
            self.select_node(id);
        }
        let count = paths.len() - failed.len();
        self.status = match failed.as_slice() {
            [] => format!("Imported {count} scenes from Markdown."),
            _ => format!("Imported {count} scenes. Not imported: {}", failed.join("; ")),
        };
    }

    pub fn open_linked_scene(&mut self, scene_id: Id) {
        if self.binder.get(scene_id).is_none() {
            self.status = "That is no longer in the binder.".into();
            return;
        }
        self.select_node(scene_id);
        self.mode = WorkspaceMode::Writing;
    }

    fn persist_binder(&mut self) -> bool {
        let Some(store) = &self.store else {
            return false;
        };
        if let Err(err) = store.borrow().persist_binder(&self.binder) {
            self.status = format!("Could not save binder: {err}");
            false
        } else {
            true
        }
    }

    pub fn begin_drag(&mut self, id: Id) {
        if self.binder.get(id).is_some_and(|node| node.kind.is_root()) {
            self.dragging = None;
            return;
        }
        self.dragging = Some(id);
        self.drop_target = None;
    }

    /// The binder row under the pointer, and where on it the drop would go.
    pub fn set_binder_drop(&mut self, id: Id, place: DropPlace) {
        if self.dragging.is_some_and(|dragged| dragged != id)
            && (self.drop_target != Some(id) || self.drop_place != place)
        {
            self.drop_target = Some(id);
            self.drop_place = place;
        }
    }

    /// Whether the row under the pointer can take the dragged item in its
    /// middle, which decides what the middle of the row means.
    pub fn drag_fits_inside(&self, id: Id) -> bool {
        self.dragging
            .and_then(|dragged| self.binder.get(dragged))
            .is_some_and(|node| self.binder.accepts(id, node.kind))
    }

    /// Drop the dragged item on a binder row, at the place the pointer chose.
    pub fn drop_in_binder(&mut self, target: Id) {
        let Some(dragged) = self.dragging.take() else {
            self.drop_target = None;
            return;
        };
        let place = self.drop_place;
        self.drop_target = None;
        self.flush_editor();
        let parent = self.binder.get(dragged).and_then(|node| node.parent_id);
        let after = self.binder.previous_sibling(dragged);
        match self.binder.drop_at(dragged, target, place) {
            Ok(()) => {
                if self.persist_binder() {
                    let title = self.binder.get(dragged).map(|node| node.title.clone()).unwrap_or_default();
                    self.status = format!("Moved “{title}”.");
                    if let Some(parent) = parent {
                        self.offer_undo(UndoOffer::PutBack { id: dragged, parent, after, reopen: false });
                    }
                    if self.selected == Some(dragged) {
                        self.select_node(dragged);
                    }
                }
            }
            Err(err) => self.status = err.to_string(),
        }
    }

    pub fn end_drag(&mut self) {
        self.dragging = None;
        self.drop_target = None;
    }

    pub fn trash_selected(&mut self) {
        let Some(id) = self.selected else {
            return;
        };
        self.trash_item(id);
    }

    /// Move any binder item to the trash, with what it holds. The selection
    /// moves to the trash only when it went there too, so trashing another
    /// item from the list leaves the open scene open.
    pub fn trash_item(&mut self, id: Id) {
        self.flush_editor();
        self.flush_side();
        let title = self.binder.get(id).map(|node| node.title.clone()).unwrap_or_default();
        let parent = self.binder.get(id).and_then(|node| node.parent_id);
        let after = self.binder.previous_sibling(id);
        match self.binder.trash(id) {
            Ok(()) => {
                if self.persist_binder() {
                    self.close_side_if_trashed();
                    let selected_gone = self.selected.is_some_and(|selected| self.binder.is_in_trash(selected));
                    if selected_gone {
                        self.choose_trash(self.binder.trash_side(id));
                    }
                    self.status = format!("Moved “{title}” to the trash. Restore it from Trash in the library.");
                    if let Some(parent) = parent {
                        self.offer_undo(UndoOffer::PutBack { id, parent, after, reopen: selected_gone });
                    }
                }
            }
            Err(err) => self.status = err.to_string(),
        }
    }

    /// Show an Undo button beside the message just set in the status line.
    pub(crate) fn offer_undo(&mut self, offer: UndoOffer) {
        self.undo_offer = Some((offer, self.status.clone()));
    }

    /// Whether the status line shows an Undo button: only beside the message
    /// it came with, and for a merge or split only while Ctrl+Z would undo it.
    pub fn undo_offered(&self) -> bool {
        match &self.undo_offer {
            Some((UndoOffer::Structure, status)) => *status == self.status && self.undo_is_structure_step(),
            Some((UndoOffer::PutBack { .. } | UndoOffer::Added { .. }, status)) => *status == self.status,
            Some((UndoOffer::Keywords, status)) => *status == self.status && self.keyword_undo.is_some(),
            None => false,
        }
    }

    /// Undo what the status line's Undo button offers.
    pub fn take_undo_offer(&mut self) {
        if !self.undo_offered() {
            return;
        }
        let Some((offer, _)) = self.undo_offer.take() else {
            return;
        };
        match offer {
            UndoOffer::Structure => self.undo(),
            UndoOffer::Added { id } => {
                let title = self.binder.get(id).map(|node| node.title.clone()).unwrap_or_default();
                if self.binder.trash(id).is_ok() && self.persist_binder() {
                    if self.selected == Some(id) {
                        self.selected = None;
                        self.session = None;
                    }
                    self.status = format!("Took “{title}” away again. It is in the trash.");
                }
            }
            UndoOffer::Keywords => {
                let Some(snapshot) = self.keyword_undo.take() else {
                    return;
                };
                for node in &mut self.binder.nodes {
                    node.keywords = snapshot
                        .items
                        .iter()
                        .find(|(id, _)| *id == node.id)
                        .map(|(_, words)| words.clone())
                        .unwrap_or_default();
                }
                self.binder.keywords = snapshot.keywords;
                self.binder.filters = snapshot.filters;
                self.keyword_filter = snapshot.chosen;
                self.notes_keyword = snapshot.notes_chosen;
                if self.persist_binder() {
                    self.status = "Put the keywords back.".into();
                }
            }
            UndoOffer::PutBack { id, parent, after, reopen } => {
                let title = self.binder.get(id).map(|node| node.title.clone()).unwrap_or_default();
                match self.binder.put_after(id, parent, after) {
                    Ok(()) => {
                        if self.persist_binder() {
                            if reopen {
                                self.select_node(id);
                            }
                            self.status = format!("Put “{title}” back.");
                        }
                    }
                    Err(err) => self.status = err.to_string(),
                }
            }
        }
    }

    /// Open the Go to box, or close it.
    pub fn toggle_quick_open(&mut self) {
        self.open_menu = None;
        self.item_menu = None;
        self.command_list = false;
        self.quick_open = !self.quick_open;
    }

    /// Open the box that finds a command, or close it. One box at a time.
    pub fn toggle_command_list(&mut self) {
        self.open_menu = None;
        self.item_menu = None;
        self.quick_open = false;
        self.command_list = !self.command_list;
    }

    /// The manuscript's books, parts, chapters, folders, and scenes whose
    /// name, or the names of what they are in, have every word typed. Those
    /// whose own name starts with what was typed come first, then those whose
    /// name has every word, then the rest, each in reading order.
    pub fn quick_matches(&self, query: &str) -> Vec<QuickMatch> {
        let Some(draft) = self.binder.draft_root() else {
            return Vec::new();
        };
        let mut items = Vec::new();
        self.collect_quick(draft.id, "", &mut items);
        // The notes after the book, each in "Notes › its folder".
        if let Some(notes) = self.binder.notes_root() {
            self.collect_quick(notes.id, "Notes", &mut items);
        }
        let query = query.trim().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let mut scored: Vec<(u8, QuickMatch)> = items
            .into_iter()
            .filter_map(|item| {
                let title = item.title.to_lowercase();
                let both = format!("{title} {}", item.place.to_lowercase());
                if !words.iter().all(|word| both.contains(word)) {
                    return None;
                }
                let score = if title.starts_with(&query) {
                    0
                } else if words.iter().all(|word| title.contains(word)) {
                    1
                } else {
                    2
                };
                Some((score, item))
            })
            .collect();
        scored.sort_by_key(|(score, _)| *score);
        scored.into_iter().map(|(_, item)| item).collect()
    }

    fn collect_quick(&self, parent: Id, place: &str, items: &mut Vec<QuickMatch>) {
        for child in self.binder.children(Some(parent)) {
            if !matches!(
                child.kind,
                NodeKind::Book | NodeKind::Part | NodeKind::Chapter | NodeKind::Folder | NodeKind::Scene | NodeKind::Note
            ) {
                continue;
            }
            let title = if child.title.trim().is_empty() { "Untitled".to_string() } else { child.title.clone() };
            items.push(QuickMatch { id: child.id, kind: child.kind, title: title.clone(), place: place.to_string() });
            let inner = if place.is_empty() { title } else { format!("{place} › {title}") };
            self.collect_quick(child.id, &inner, items);
        }
    }

    /// Open what the Go to box found: a scene on the page, anything else in
    /// the scene list.
    pub fn go_to(&mut self, id: Id) {
        self.quick_open = false;
        match self.binder.get(id).map(|node| node.kind) {
            // A scene, a note, or a folder of notes opens in the page.
            Some(kind) if kind == NodeKind::Scene || self.binder.is_in_notes(id) => {
                self.select_node(id);
                self.mode = WorkspaceMode::Writing;
            }
            // Anything else is chosen, as a click on its library row
            // chooses it: Context shows it.
            Some(_) => {
                self.choose_library(id);
                self.select_node(id);
            }
            None => {}
        }
    }

    /// Open the menu of a binder item where it was right-clicked. The roots
    /// have none.
    pub fn open_item_menu(&mut self, id: Id, x: f64, y: f64) {
        if self.binder.get(id).is_some_and(|node| !node.kind.is_root()) {
            self.open_menu = None;
            self.item_menu = Some(ItemMenu { id, x, y });
        }
    }

    /// Edit the name of a library row in place. The roots keep theirs.
    pub fn start_rename(&mut self, id: Id) {
        self.item_menu = None;
        if self.binder.get(id).is_some_and(|node| !node.kind.is_root()) {
            self.renaming = Some(id);
        }
    }

    /// Open a scene and join the next one onto it, from the scene's menu.
    pub fn merge_item_with_next(&mut self, id: Id) {
        self.item_menu = None;
        if self.selected != Some(id) {
            self.select_node(id);
        }
        self.mode = WorkspaceMode::Writing;
        self.merge_with_next();
    }

    /// Give a scene a status from its menu.
    pub fn set_item_status(&mut self, id: Id, status: String) {
        self.item_menu = None;
        self.update_node_status(id, status);
        self.save_all();
    }

    /// Take an item out of the trash from its menu.
    pub fn restore_item(&mut self, id: Id) {
        self.item_menu = None;
        self.select_node(id);
        self.restore_selected();
    }

    /// Rename a binder item from the library. An empty name is refused, so
    /// a row never goes blank.
    pub fn rename_item(&mut self, id: Id, title: &str) {
        let title = title.trim();
        if title.is_empty() {
            self.status = "A name cannot be empty.".into();
            return;
        }
        let Some(old) = self.binder.get(id).filter(|node| node.title != title).map(|node| node.title.clone()) else {
            return;
        };
        let is_note = self.binder.get(id).is_some_and(|node| node.kind == NodeKind::Note);
        let mentioning = if is_note { self.mentions_of(id) } else { Vec::new() };
        self.update_node_title(id, title.to_string());
        self.save_all();
        if !mentioning.is_empty() {
            let changed = self.rename_links_in(&mentioning, &old, title);
            self.status = match changed {
                1 => "Renamed, and the link to it in 1 place.".to_string(),
                many => format!("Renamed, and the links to it in {many} places."),
            };
        }
        // A text may still call the note by its old title.
        if is_note {
            if mentioning.is_empty() {
                self.status = format!("Renamed “{old}” to “{title}”.");
            }
            self.keep_name = Some((id, old, self.status.clone()));
        }
    }

    /// The old title of a note just renamed, while the message about it is
    /// shown: the notice offers to keep it as another name.
    pub fn keep_name_offered(&self) -> Option<String> {
        self.keep_name
            .as_ref()
            .filter(|(id, _, said)| *said == self.status && self.binder.get(*id).is_some())
            .map(|(_, old, _)| old.clone())
    }

    /// Keep the renamed note's old title as another name.
    pub fn keep_old_name(&mut self) {
        if self.keep_name_offered().is_none() {
            return;
        }
        if let Some((id, old, _)) = self.keep_name.take() {
            self.add_alias(id, &old);
            self.status = format!("“{old}” is kept as another name.");
        }
    }

    /// Point every `[[old]]` in these items' text and context at `new`. The
    /// open one changes on the page; the others are saved. Returns how many
    /// items changed.
    fn rename_links_in(&mut self, items: &[Id], old: &str, new: &str) -> usize {
        self.rewrite_links_in(items, |text| homestead_format::rename_wikilinks(text, old, new))
    }

    /// Rewrite the links in these items' text and context with `rewrite`,
    /// which says what a text becomes, or `None` to leave it. The open one
    /// changes on the page; the others are saved. Returns how many changed.
    fn rewrite_links_in(&mut self, items: &[Id], rewrite: impl Fn(&str) -> Option<String>) -> usize {
        let Some(store) = self.store.clone() else {
            return 0;
        };
        let open = self.session.as_ref().map(|session| session.document_id());
        let beside = self.side.as_ref().and_then(|page| page.session.as_ref()).map(|session| session.document_id());
        let mut changed = 0;
        let mut contexts = false;
        for item in items {
            // Its context first: a book has one and no text.
            let in_context = self.binder.get(*item).and_then(|node| rewrite(&node.context));
            let mut here = false;
            if let Some(renamed) = in_context {
                self.edit_node(*item, |node| node.context = renamed);
                contexts = true;
                here = true;
            }
            if let Some(document_id) = self.binder.get(*item).and_then(|node| node.document_id) {
                if Some(document_id) == open || Some(document_id) == beside {
                    let on_page = |state: &mut Self| match rewrite(&state.editor_markdown()) {
                        Some(renamed) => {
                            state.edit_text("Links renamed.", |document| {
                                document.replace_blocks(homestead_format::markdown_to_blocks(&renamed));
                                true
                            });
                            true
                        }
                        None => false,
                    };
                    here |= if Some(document_id) == open { on_page(self) } else { self.with_side(on_page).unwrap_or(false) };
                } else if let Ok(mut document) = store.borrow().load_document(document_id) {
                    let text = homestead_format::blocks_to_markdown(&document.blocks);
                    if let Some(renamed) = rewrite(&text) {
                        document.replace_blocks(homestead_format::markdown_to_blocks(&renamed));
                        if store.borrow().save_document(&document).is_ok() {
                            self.forget_parked_document(document_id);
                            self.index_links(document_id, &document.to_plain_text());
                            here = true;
                        }
                    }
                }
            }
            if here {
                changed += 1;
            }
        }
        self.flush_editor();
        self.flush_side();
        if let Some(session) = &self.session {
            let text = session.plain_text();
            self.index_links(session.document_id(), &text);
        }
        // The contexts are the binder's, saved with it.
        if contexts {
            self.save_all();
        }
        changed
    }

    pub fn restore_selected(&mut self) {
        let Some(id) = self.selected else {
            return;
        };
        self.flush_editor();
        match self.binder.restore(id) {
            Ok(()) => {
                if self.persist_binder() {
                    self.status = "Restored from trash.".into();
                    self.select_node(id);
                }
            }
            Err(err) => self.status = err.to_string(),
        }
    }

    pub fn empty_trash(&mut self) {
        if !self.confirm_empty_trash {
            self.confirm_empty_trash = true;
            self.status = "Click Empty trash again to permanently delete trashed items on disk.".into();
            return;
        }
        self.confirm_empty_trash = false;
        self.flush_editor();
        let books_in_trash: Vec<Id> = self
            .binder
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Book && self.binder.is_in_trash(node.id))
            .map(|node| node.id)
            .collect();
        let (nodes, documents) = self.binder.purge_trash_side(self.trash_side);
        let deleted_books: Vec<Id> = books_in_trash.into_iter().filter(|id| nodes.contains(id)).collect();
        let selected_in_trash = self.selected.is_some_and(|id| nodes.contains(&id));
        if nodes.is_empty() {
            self.status = "Trash is already empty.".into();
            return;
        }
        if let Some(store) = &self.store {
            let store = store.borrow();
            for id in &documents {
                if let Err(err) = store.delete_document(*id) {
                    self.status = format!("Could not delete document: {err}");
                    return;
                }
                let _ = self.manuscript_index.borrow_mut().remove(*id);
            }
            for id in &nodes {
                if let Err(err) = store.delete_node(*id) {
                    self.status = format!("Could not delete binder item: {err}");
                    return;
                }
            }
        }
        // A note's links to what is gone go with it.
        for node in self.binder.nodes.iter_mut().filter(|node| node.links.iter().any(|id| nodes.contains(id))) {
            node.links.retain(|id| !nodes.contains(id));
        }
        if !self.persist_binder() {
            return;
        }
        if self.mindmap.forget(&nodes) {
            self.persist_mindmap();
        }
        if !self.forget_deleted_books(&deleted_books) {
            return;
        }
        if selected_in_trash {
            self.choose_trash(self.trash_side);
        }
        self.status = format!("Permanently deleted {} item(s) from local trash.", nodes.len());
    }

    fn forget_deleted_books(&mut self, book_ids: &[Id]) -> bool {
        if book_ids.is_empty() {
            return true;
        }
        let next = self.binder.manuscript_books().first().map(|book| book.id);
        let compile_changed = {
            let Some(meta) = &mut self.meta else {
                return true;
            };
            let mut changed = false;
            let mut compile_changed = false;
            for id in book_ids {
                let was_compile = meta.settings.compile_book_id == Some(*id);
                if meta.settings.drop_book(*id, next) {
                    changed = true;
                    compile_changed |= was_compile;
                }
            }
            if !changed {
                return true;
            }
            meta.touch();
            compile_changed
        };
        if compile_changed {
            if let Some(book) = next {
                self.track_compile_book(book);
            }
        }
        let Some(meta) = self.meta.clone() else {
            return true;
        };
        if let Some(store) = &self.store {
            if let Err(err) = store.borrow().persist_meta(&meta) {
                self.status = format!("Could not update the book target: {err}");
                return false;
            }
        }
        true
    }

    /// Where a new item goes: next to the selection while it is inside the
    /// container chosen in the library, or else in that container, so a
    /// scene added with a chapter chosen lands in that chapter and shows in
    /// its list.
    fn infer_parent(&self, kind: NodeKind) -> Option<Id> {
        let chosen = self
            .library_selection
            .filter(|_| self.mode.shows_binder())
            .and_then(|_| self.shown_container())
            .filter(|id| self.binder.get(*id).is_some_and(|node| node.kind != NodeKind::TrashRoot));
        let anchor = match (chosen, self.selected) {
            (Some(container), Some(selected)) if !self.is_inside(selected, container) => Some(container),
            (Some(container), None) => Some(container),
            _ => self.selected,
        };
        self.binder.parent_for_new_item(kind, anchor, self.series_scope())
    }

    /// Whether `id` is `container` or somewhere below it.
    fn is_inside(&self, id: Id, container: Id) -> bool {
        let mut current = Some(id);
        let mut guard = 0;
        while let Some(at) = current {
            if at == container {
                return true;
            }
            current = self.binder.get(at).and_then(|node| node.parent_id);
            guard += 1;
            if guard > 10_000 {
                return false;
            }
        }
        false
    }

    pub fn update_selected_context(&mut self, context: String) {
        if let Some(id) = self.selected {
            self.update_node_context(id, context);
        }
    }

    pub fn update_selected_status(&mut self, status: String) {
        if let Some(id) = self.selected {
            self.update_node_status(id, status);
        }
    }

    pub fn update_node_title(&mut self, id: Id, title: String) {
        self.edit_node(id, |node| node.title = title);
    }

    /// What an item is connected to, as the top of its file lists it: its
    /// keywords, the notes its context and text link to, and the notes
    /// linked to it from Context. Read from what is already indexed, so
    /// showing it reads no text.
    pub fn connected_of(&self, id: Id) -> Vec<homestead_storage::Tie> {
        let Some(node) = self.binder.get(id) else {
            return Vec::new();
        };
        let text_links = self.text_links.get(&id).map(Vec::as_slice).unwrap_or_default();
        homestead_storage::connected(&self.binder, node, text_links)
    }

    /// Write again every file whose connected list is out of date, so an AI
    /// reading the project sees every connection: what is unsaved is saved
    /// first, and a file changed outside is read in first, as when the
    /// window comes back to the front.
    pub fn update_connections(&mut self) {
        self.save_all();
        if self.has_unsaved() {
            return;
        }
        self.check_files_on_disk();
        let Some(store) = self.store.clone() else {
            return;
        };
        let result = store.borrow().update_connections();
        self.status = match result {
            Ok(0) => "Every file's connections are up to date.".into(),
            Ok(1) => "Updated the connections in 1 file.".into(),
            Ok(many) => format!("Updated the connections in {many} files."),
            Err(err) => format!("Could not update every file's connections: {err}"),
        };
    }

    /// What the writer says about an item: kept in its file, never compiled.
    pub fn update_node_context(&mut self, id: Id, context: String) {
        self.edit_node(id, |node| node.context = context);
    }

    /// The first paragraph of an item's context, from the outliner; the rest
    /// stays as it is.
    pub fn update_node_summary(&mut self, id: Id, summary: String) {
        self.edit_node(id, |node| node.context = homestead_project::with_summary(&node.context, &summary));
    }

    /// Whether a note, or a folder of notes and everything in it, is
    /// compiled as footnotes. Saved at once.
    pub fn set_footnotes(&mut self, id: Id, on: bool) {
        if !self.binder.is_in_notes(id) {
            return;
        }
        let mut ids = vec![id];
        ids.extend(self.items_inside(id));
        for item in ids {
            self.edit_node(item, |node| node.footnotes = on);
        }
        self.save_all();
    }

    /// Whether the right panel is beside the page: for a note too, for its
    /// review tabs, but not for a folder of notes or the notes' root.
    pub fn context_shown(&self) -> bool {
        let notes_but_no_note = self.selected.is_some_and(|id| {
            self.binder.is_in_notes(id) && self.binder.get(id).is_some_and(|node| node.kind != NodeKind::Note)
        });
        self.mode.shows_inspector() && !notes_but_no_note
    }

    /// Whether the right panel has a Context tab: not for a note, whose
    /// details are on its page, unless it is in the trash, where Context
    /// has its Restore.
    pub fn has_context_tab(&self) -> bool {
        !self.selected.is_some_and(|id| {
            self.binder.get(id).is_some_and(|node| node.kind == NodeKind::Note) && !self.binder.is_in_trash(id)
        })
    }

    /// The review tabs the right panel shows after Context, each with how
    /// many things are in it: only those with something, and only beside
    /// the page.
    pub fn review_tabs(&self) -> Vec<(ReviewTab, usize)> {
        if self.mode != WorkspaceMode::Writing {
            return Vec::new();
        }
        let mut tabs = Vec::new();
        let items = self.review_items();
        if !items.is_empty() {
            let open = items.iter().filter(|item| !matches!(item.kind, ReviewKind::Note { resolved: true, .. })).count();
            tabs.push((ReviewTab::Notes, open));
        }
        if self.tracking.is_some() && self.is_tracking() {
            tabs.push((ReviewTab::Changes, self.tracked_changes().len()));
        }
        if self.speller.is_some() && self.session.is_some() {
            let unknown = self.unknown_words().len();
            if unknown > 0 || !self.project_words().is_empty() {
                tabs.push((ReviewTab::Spelling, unknown));
            }
        }
        let navigation = self.navigation().len();
        if navigation > 0 {
            tabs.push((ReviewTab::Navigate, navigation));
        }
        if let Some(note) = self.selected.filter(|id| self.binder.is_in_notes(*id)) {
            let links = self.backlinks(note).len() + self.open_note_mentions.len();
            if links > 0 {
                tabs.push((ReviewTab::LinkedHere, links));
            }
        }
        tabs
    }

    pub fn update_node_status(&mut self, id: Id, status: String) {
        self.edit_node(id, |node| node.status = status);
    }

    pub fn update_selected_color(&mut self, color: String) {
        let color = normalize_binder_color(&color);
        if let Some(id) = self.selected {
            self.edit_node(id, |node| node.color = color);
        }
    }

    /// An item's color, from its right-click menu, saved at once.
    pub fn set_item_color(&mut self, id: Id, color: &str) {
        let color = normalize_binder_color(color);
        self.edit_node(id, |node| node.color = color);
        self.save_all();
    }

    /// Give a note another name, tidied: once in any case, and never its
    /// own title or nothing.
    pub fn add_alias(&mut self, id: Id, name: &str) {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let Some(node) = self.binder.get(id) else {
            return;
        };
        if name.is_empty() || same_keyword(&name, &node.title) || node.aliases.iter().any(|alias| same_keyword(alias, &name)) {
            return;
        }
        self.edit_node(id, |node| node.aliases.push(name));
        self.save_all();
    }

    pub fn remove_alias(&mut self, id: Id, name: &str) {
        if self.binder.get(id).is_some_and(|node| node.aliases.iter().any(|alias| same_keyword(alias, name))) {
            self.edit_node(id, |node| node.aliases.retain(|alias| !same_keyword(alias, name)));
            self.save_all();
        }
    }

    fn edit_node(&mut self, id: Id, apply: impl FnOnce(&mut BinderNode)) {
        let Some(node) = self.binder.get_mut(id) else {
            return;
        };
        let context = node.context.clone();
        apply(node);
        node.updated_at = homestead_core::Timestamp::now();
        let relink = node.context != context;
        self.binder_dirty = true;
        self.note_edit();
        if relink {
            self.relink(id);
        }
    }
}

pub struct ExportFile {
    pub bytes: Vec<u8>,
    pub file_name: String,
    pub filter_name: &'static str,
    pub extension: &'static str,
    pub kind_label: &'static str,
    /// What was compiled, in a few words: "12 chapters, 84210 words".
    pub summary: String,
}

fn sanitize(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|ch| if ch.is_alphanumeric() { ch } else { '-' })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        "untitled".into()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use homestead_document::ParagraphChange;

    /// The middle of the window has no view switch: the page opens from a
    /// scene or a note, History from the Project menu, and every other
    /// mode from one row under Views, so none is unreachable or listed
    /// twice.
    #[test]
    fn every_mode_but_the_page_has_one_library_row() {
        let mut rows: Vec<WorkspaceMode> = WorkspaceMode::LIBRARY_VIEWS.to_vec();
        rows.extend([WorkspaceMode::Writing, WorkspaceMode::History]);
        for mode in WorkspaceMode::ALL {
            assert_eq!(rows.iter().filter(|row| **row == mode).count(), 1, "{mode:?}");
        }
        assert_eq!(rows.len(), WorkspaceMode::ALL.len());
    }

    /// The Book tab lists the manuscript, its filters, and its own trash;
    /// the views, keywords, and the notes' trash are on the Notes tab; one
    /// list has all of them, the book's first.
    #[test]
    fn the_book_tab_lists_only_the_manuscript() {
        use LibrarySection::*;
        assert_eq!(LibraryTab::Book.sections(false), [Manuscript, Filters, BookTrash]);
        assert_eq!(LibraryTab::Notes.sections(false), [Notes, Views, Keywords, Trash]);
        for tab in [LibraryTab::Book, LibraryTab::Notes] {
            assert_eq!(tab.sections(true), [Manuscript, Filters, BookTrash, Notes, Views, Keywords, Trash]);
        }
    }

    /// A keyword chosen in the Notes tab's list narrows the notes to what
    /// carries it or one nested under it, and leaves the scene list as it
    /// is; choosing it again, or Escape's `clear_keyword_filter`, lets it go.
    #[test]
    fn a_keyword_from_the_library_narrows_the_notes_not_the_scenes() {
        let (mut state, dir) = open_state("keyword-list");
        let tagged = state.selected.unwrap();
        state.add_node(NodeKind::Scene);
        let other = state.selected.unwrap();
        state.add_keyword(tagged, "plot/subplot");
        state.add_keyword(other, "flashback");
        let marked = state.add_in_notes(NodeKind::Note).unwrap();
        let plain = state.add_in_notes(NodeKind::Note).unwrap();
        state.add_keyword(marked, "plot/subplot");
        let scenes = |state: &StudioState| -> Vec<Id> {
            state.binder_rows().into_iter().filter(|row| row.kind == NodeKind::Scene).map(|row| row.id).collect()
        };
        let notes = |state: &StudioState| -> Vec<Id> {
            state.note_rows().into_iter().filter(|row| row.kind == NodeKind::Note).map(|row| row.id).collect()
        };
        assert_eq!(scenes(&state), [tagged, other]);
        assert!(notes(&state).contains(&marked) && notes(&state).contains(&plain));

        state.library_tab = LibraryTab::Book;
        state.choose_keyword("Plot");
        assert_eq!(state.library_tab, LibraryTab::Notes, "the narrowed notes are in sight");
        assert_eq!(notes(&state), [marked], "plot brings plot/subplot");
        assert_eq!(scenes(&state), [tagged, other], "the book's list is not narrowed");
        assert_eq!(state.shown_scenes(), None);
        state.choose_keyword("plot");
        assert!(notes(&state).contains(&plain), "the same keyword again lets it go");
        state.choose_keyword("flashback");
        assert!(state.clear_keyword_filter() && !state.clear_keyword_filter());

        // The mind map's and the outliner's own keyword leaves the book's
        // list and the notes as they are.
        state.keyword_filter = Some("flashback".into());
        assert_eq!(scenes(&state), [tagged, other]);
        assert!(notes(&state).contains(&plain));
        state.keyword_filter = None;

        let names = |state: &StudioState| -> Vec<String> { state.keyword_list().into_iter().map(|row| row.name).collect() };
        assert_eq!(names(&state), ["flashback", "plot", "plot/subplot"]);
        state.toggle_keyword_fold("PLOT");
        assert_eq!(names(&state), ["flashback", "plot"], "a folded keyword hides what is under it");
        state.toggle_keyword_fold("plot");
        state.add_keyword(other, "plot/twist");
        state.keyword_sort = KeywordSort::Count;
        assert_eq!(names(&state), ["plot", "plot/subplot", "plot/twist", "flashback"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The Book tab and the Notes tab each keep their own search: what is
    /// typed on one narrows only its own list. In one list, one search
    /// narrows both.
    #[test]
    fn a_connected_keyword_narrows_the_book() {
        let (mut state, dir) = open_state("connected-keyword");
        let tagged = state.selected.unwrap();
        state.add_node(NodeKind::Scene);
        let other = state.selected.unwrap();
        state.add_keyword(tagged, "act two");
        let scenes = |state: &StudioState| -> Vec<Id> {
            state.binder_rows().into_iter().filter(|row| row.kind == NodeKind::Scene).map(|row| row.id).collect()
        };

        state.library_tab = LibraryTab::Notes;
        state.show_keyword_in_book("act two");
        assert_eq!(state.library_tab, LibraryTab::Book, "the narrowed book is in sight");
        assert_eq!(state.search, r#"#"act two""#, "the search says what narrows it");
        assert_eq!(scenes(&state), [tagged]);
        assert_eq!(state.notes_keyword, None, "the notes are left alone");

        state.show_keyword_in_book("act two");
        assert!(state.search.is_empty(), "the same keyword again lets it go");
        assert_eq!(scenes(&state), [tagged, other]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn each_library_tab_keeps_its_own_search() {
        let (mut state, dir) = open_state("tab-search");
        let scene = state.selected.unwrap();
        state.rename_item(scene, "Harbor at dawn");
        let note = state.add_in_notes(NodeKind::Note).unwrap();
        state.rename_item(note, "Lighthouse keeper");
        let has = |rows: Vec<BinderRow>, id: Id| rows.iter().any(|row| row.id == id);

        state.library_tab = LibraryTab::Notes;
        *state.library_search_mut() = "lighthouse".into();
        assert!(has(state.note_rows(), note));
        assert!(has(state.binder_rows(), scene), "the Notes tab's search leaves the book's list alone");
        assert_eq!(state.shown_scenes(), None);

        state.library_tab = LibraryTab::Book;
        assert_eq!(state.library_search(), "", "the Book tab has its own search");
        *state.library_search_mut() = "nothing like it".into();
        assert!(!has(state.binder_rows(), scene));
        assert!(has(state.note_rows(), note), "the Book tab's search leaves the notes alone");
        state.library_tab = LibraryTab::Notes;
        assert_eq!(state.library_search(), "lighthouse");

        state.set_library_one_list(true);
        assert_eq!(state.library_search(), "nothing like it", "one list, one search");
        assert!(!has(state.note_rows(), note), "and it narrows the notes too");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A rename is saved and offers Undo; one that would merge two
    /// keywords waits for a second Enter, and Escape lets it go.
    #[test]
    fn a_keyword_is_renamed_merged_and_put_back() {
        let (mut state, dir) = open_state("keyword-rename");
        let tagged = state.selected.unwrap();
        state.add_node(NodeKind::Scene);
        let other = state.selected.unwrap();
        state.add_keyword(tagged, "plot/subplot");
        state.add_keyword(other, "story");
        state.choose_keyword("plot");
        state.renaming_keyword = Some("plot".into());

        state.rename_keyword("plot", "thread");
        assert_eq!(state.binder.get(tagged).unwrap().keywords, ["thread/subplot"]);
        assert!(state.status.contains("on 1 item"), "{}", state.status);
        assert_eq!(state.renaming_keyword, None);
        assert_eq!(state.notes_keyword.as_deref(), Some("thread"), "the chosen keyword follows");
        let binder = state.project_root().unwrap().join("binder.json");
        let saved = std::fs::read_to_string(&binder).unwrap();
        assert!(saved.contains("thread/subplot") && !saved.contains("plot/subplot"));

        assert!(state.undo_offered());
        state.take_undo_offer();
        assert_eq!(state.binder.get(tagged).unwrap().keywords, ["plot/subplot"]);
        assert_eq!(state.notes_keyword.as_deref(), Some("plot"));
        assert!(std::fs::read_to_string(&binder).unwrap().contains("plot/subplot"));

        state.rename_keyword("plot", "Story");
        assert!(state.status.contains("Enter again"), "{}", state.status);
        assert_eq!(state.binder.get(tagged).unwrap().keywords, ["plot/subplot"], "nothing yet");
        assert!(state.cancel_confirmation(), "Escape lets the merge go");
        state.rename_keyword("plot", "Story");
        state.rename_keyword("plot", "Story");
        assert_eq!(state.binder.get(tagged).unwrap().keywords, ["story/subplot"], "spelled as the one in use");
        assert!(state.status.starts_with("Merged"), "{}", state.status);

        state.rename_keyword("story", "a//b");
        assert!(state.status.contains("not a keyword"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A note linked to a chapter reaches every scene in it: a saved filter
    /// "with" the note lists them, and emptying the trash of the chapter
    /// takes the link away.
    #[test]
    fn a_note_linked_to_a_chapter_reaches_its_scenes() {
        let (mut state, dir) = open_state("note-reach");
        let first = state.selected.unwrap();
        let chapter = state.binder.get(first).unwrap().parent_id.unwrap();
        state.add_node(NodeKind::Scene);
        let second = state.selected.unwrap();
        state.add_node(NodeKind::Chapter);
        state.add_node(NodeKind::Scene);
        let elsewhere = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara", "");
        state.set_note_link(mara, chapter, true);
        assert!(state.note_reaches(mara, first) && state.note_reaches(mara, second));
        assert!(!state.note_reaches(mara, elsewhere), "another chapter's scene is not reached");

        let shown = |state: &StudioState| -> Vec<Id> {
            state.binder_rows().into_iter().filter(|row| row.kind == NodeKind::Scene).map(|row| row.id).collect()
        };
        state.choose_library(state.binder.book_of(first).unwrap());
        state.add_filter(SavedFilter {
            id: Id::new(),
            name: String::new(),
            keywords: Vec::new(),
            any: false,
            without: Vec::new(),
            entries: vec![mara],
            status: String::new(),
            text: String::new(),
        });
        assert_eq!(state.binder.filters[0].name, "with Mara");
        assert_eq!(shown(&state), [first, second]);
        state.remove_filter(state.binder.filters[0].id);

        state.select_node(chapter);
        state.trash_selected();
        state.empty_trash();
        state.empty_trash();
        assert!(state.binder.get(mara).unwrap().links.is_empty(), "a link to what is gone goes");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Entries the open scene names are offered as links once it is saved,
    /// never linked by themselves; one click links, another hides it.
    #[test]
    fn names_in_a_saved_scene_are_offered_as_links() {
        let (mut state, dir) = open_state("named-here");
        let scene = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara Vance", "");
        add_note(&mut state, "Rose", "");
        let port = add_note(&mut state, "Port Ely", "");
        add_note(&mut state, "The Old War", "");
        state.select_node(scene);

        state.apply_editor_markdown("Vance ran down to port Ely as the sun rose.");
        assert!(state.named_here.is_empty(), "nothing is looked for before the save");
        state.flush_editor();
        assert_eq!(state.named_here, [mara, port], "Rose is not in “rose”; the war is not named");
        assert!(state.binder.get(mara).unwrap().links.is_empty(), "nothing is linked by itself");

        state.link_named(mara);
        assert_eq!(state.binder.get(mara).unwrap().links, [scene]);
        assert_eq!(state.named_here, [port]);
        state.hide_named(port);
        assert!(state.named_here.is_empty());
        state.set_note_link(mara, scene, false);
        state.flush_editor();
        assert_eq!(state.named_here, [mara], "unlinked, it is offered again");

        // Linked through its chapter, it is not offered.
        let chapter = state.binder.get(scene).unwrap().parent_id.unwrap();
        state.set_note_link(mara, chapter, true);
        state.flush_editor();
        assert!(state.named_here.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The open scene's context, from the context crate, holds what its
    /// chapter's links bring; "Copy context" writes it as Markdown.
    #[test]
    fn the_scene_context_holds_what_reaches_the_scene() {
        let (mut state, dir) = open_state("scene-context");
        let scene = state.selected.unwrap();
        let chapter = state.binder.get(scene).unwrap().parent_id.unwrap();
        let mara = add_note(&mut state, "Mara", "Always late.");
        let port = add_note(&mut state, "Port Ely", "A harbor town.");
        state.set_note_link(mara, chapter, true);
        state.select_node(scene);
        state.apply_editor_markdown("They sailed from [[Port Ely]].");
        state.flush_editor();
        let context = state.scene_context(scene).unwrap();
        let entries: Vec<(&str, Option<&str>)> = context.entries.iter().map(|entry| (entry.name.as_str(), entry.through.as_deref())).collect();
        assert_eq!(entries, [("Mara", Some("Chapter 1")), ("Port Ely", None)]);
        let markdown = context.to_markdown(16_000);
        assert!(markdown.contains("## Research") && markdown.contains("### Mara") && markdown.contains("Always late."), "{markdown}");
        assert!(state.scene_context(chapter).is_none());

        // The chapter has its own: both notes are in its scene.
        let level = state.level_context(chapter).unwrap();
        assert_eq!(level.entries.len(), 2);
        assert!(level.entries.iter().all(|entry| entry.scenes == 1));
        assert!(level.outline.iter().any(|item| item.depth == 0 && Some(item.title.as_str()) == state.binder.get(scene).map(|node| node.title.as_str())));
        assert!(state.level_context(scene).is_none());

        // Context on the scene lists them, and links one by its title.
        let (own, through) = state.notes_reaching(scene);
        assert_eq!(own.iter().map(|(id, _, linked)| (*id, *linked)).collect::<Vec<_>>(), [(port, false)]);
        assert_eq!(through.iter().map(|(id, _, from)| (*id, from.as_str())).collect::<Vec<_>>(), [(mara, "Chapter 1")]);
        let found = state.note_titled("port ely").unwrap();
        state.set_note_link(found, scene, true);
        assert_eq!(state.binder.get(port).unwrap().links, [scene]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The mind map has the only book in its middle, or the whole
    /// manuscript once there are two; it folds, zooms, and fits again, and
    /// a node chosen on it shows in the inspector.
    #[test]
    fn the_mind_map_has_its_book_in_the_middle_and_folds_and_zooms() {
        let (mut state, dir) = open_state("mind-map");
        let scene = state.selected.unwrap();
        let book = state.binder.book_of(scene).unwrap();
        assert_eq!(state.map_root(), Some(book));
        assert!(WorkspaceMode::MindMap.shows_inspector());
        let map = crate::mindmap::layout(&state.binder, book, &state.folded_map);
        assert!(map.get(scene).is_some());

        let chapter = state.binder.get(scene).unwrap().parent_id.unwrap();
        state.toggle_map_fold(chapter);
        assert!(crate::mindmap::layout(&state.binder, book, &state.folded_map).get(scene).is_none());
        state.toggle_map_fold(chapter);
        assert!(state.folded_map.is_empty());

        state.zoom_map(Some(1.25));
        assert_eq!(state.map_zoom, Some(1.25), "from fitted, a zoom starts at natural size");
        state.zoom_map(Some(100.0));
        assert_eq!(state.map_zoom, Some(3.0));
        state.zoom_map(None);
        assert_eq!(state.map_zoom, None);

        state.choose_library(book);
        state.add_node(NodeKind::Book);
        assert_eq!(state.map_root(), state.binder.draft_root().map(|draft| draft.id), "two books: the manuscript");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// From a chosen node, Tab adds a child of the next kind down and Enter
    /// one of its own kind right after it, named as it comes; a move by
    /// dragging, and an addition, are each undone from the status line.
    #[test]
    fn the_mind_map_adds_children_and_siblings_and_moves_with_undo() {
        let (mut state, dir) = open_state("map-edit");
        let first = state.selected.unwrap();
        let chapter = state.binder.get(first).unwrap().parent_id.unwrap();
        let book = state.binder.get(chapter).unwrap().parent_id.unwrap();

        let added = state.add_from_map(chapter, false).unwrap();
        let node = state.binder.get(added).unwrap().clone();
        assert_eq!((node.kind, node.parent_id), (NodeKind::Chapter, Some(book)));
        assert_eq!(state.binder.previous_sibling(added), Some(chapter), "right after the chosen one");
        assert_eq!((state.selected, state.renaming), (Some(added), Some(added)), "chosen, with its name open");
        let scene = state.add_from_map(added, true).unwrap();
        assert_eq!(state.binder.get(scene).unwrap().kind, NodeKind::Scene);
        assert_eq!(state.binder.get(scene).unwrap().parent_id, Some(added));
        assert_eq!(state.add_from_map(scene, true), None, "a scene holds no node");
        assert!(state.add_from_map(book, false).is_some(), "a book beside the book");

        // Undo takes the last addition away again, into the trash.
        let other_book = state.selected.unwrap();
        assert!(state.undo_offered());
        state.take_undo_offer();
        assert!(state.binder.is_in_trash(other_book));

        // Dragged into the new chapter, the first scene moves; Undo puts it back.
        state.begin_drag(first);
        state.set_binder_drop(added, DropPlace::Inside);
        state.drop_in_binder(added);
        assert_eq!(state.binder.get(first).unwrap().parent_id, Some(added));
        assert!(state.status.starts_with("Moved"), "{}", state.status);
        state.take_undo_offer();
        assert_eq!(state.binder.get(first).unwrap().parent_id, Some(chapter));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Ideas, lines, and hand-placed nodes on the mind map, saved in
    /// `mindmap.json`: an idea becomes a scene with its lines, and emptying the trash
    /// takes away the lines of what it deleted.
    #[test]
    fn ideas_lines_and_places_on_the_mind_map() {
        let (mut state, dir) = open_state("map-ideas");
        let scene = state.selected.unwrap();
        let chapter = state.binder.get(scene).unwrap().parent_id.unwrap();
        let book = state.map_root().unwrap();

        let idea = state.add_idea(Some(chapter));
        state.set_idea_title(idea, "Storm at sea".into());
        state.set_idea_note(idea, "The ship nearly goes down.".into());
        assert_eq!(state.map_chosen(), Some(idea));
        state.start_join(idea);
        state.choose_on_map(scene);
        assert_eq!(state.mindmap.lines.len(), 1, "a line from the idea to the scene");
        let line = state.mindmap.lines[0].id;
        state.set_line_label(line, "foreshadows".into());
        let map_file = state.project_root().unwrap().join("mindmap.json");
        assert!(std::fs::read_to_string(&map_file).unwrap().contains("foreshadows"));
        let map = state.map_layout(book);
        assert_eq!(map.get(idea).unwrap().kind, crate::mindmap::MapKind::Idea);

        // Placed by hand, then laid out again.
        state.place_on_map(idea, 500.0, 600.0);
        assert_eq!((state.map_layout(book).get(idea).unwrap().x, state.map_layout(book).get(idea).unwrap().y), (500.0, 600.0));
        state.tidy_map();
        assert!(state.mindmap.positions.is_empty());

        // Dropped on the chapter, the idea becomes a scene there; its line goes with it.
        state.begin_drag(idea);
        state.set_binder_drop(chapter, DropPlace::Inside);
        state.drop_on_map(chapter);
        let made = state.selected.unwrap();
        let node = state.binder.get(made).unwrap().clone();
        assert_eq!((node.title.as_str(), node.context.as_str()), ("Storm at sea", "The ship nearly goes down."));
        assert_eq!(node.parent_id, Some(chapter));
        assert!(state.mindmap.ideas.is_empty());
        assert_eq!((state.mindmap.lines[0].from, state.mindmap.lines[0].to), (made, scene));

        // Emptied from the trash, the scene's line goes.
        state.select_node(made);
        state.trash_selected();
        state.empty_trash();
        state.empty_trash();
        assert!(state.mindmap.lines.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A note lists what links to it: a `[[link]]` in a text or a context,
    /// in any case and with other words shown, and the items linked to it
    /// from their Context. Clicking one opens it, a note in the page.
    #[test]
    fn a_note_lists_what_links_to_it() {
        let (mut state, dir) = open_state("backlinks");
        let scene = state.selected.unwrap();
        let chapter = state.binder.get(scene).unwrap().parent_id.unwrap();
        let mara = add_note(&mut state, "Mara", "A pilot.");
        let tobin = add_note(&mut state, "Tobin", "Knows [[Mara]].");
        let alone = add_note(&mut state, "Gull", "Nothing links here.");
        state.select_node(scene);
        state.apply_editor_markdown("She saw [[mara|her]] at the quay.");
        state.flush_editor();
        state.set_note_link(mara, chapter, true);

        let links = state.backlinks(mara);
        let mut found: Vec<(Id, bool)> = links.iter().map(|link| (link.id, link.from_context)).collect();
        found.sort_by_key(|(id, _)| id.to_string());
        let mut wanted = vec![(scene, false), (tobin, false), (chapter, true)];
        wanted.sort_by_key(|(id, _)| id.to_string());
        assert_eq!(found, wanted);
        assert!(links.iter().any(|link| link.id == tobin && link.caption.ends_with("Tobin")), "{links:?}");
        assert!(state.backlinks(alone).is_empty());

        // In the trash, an item no longer links.
        state.trash_item(tobin);
        assert!(state.backlinks(mara).iter().all(|link| link.id != tobin));

        // Going to a linking note opens it in the page, and a chapter is chosen.
        state.go_to(mara);
        assert_eq!(state.selected, Some(mara));
        assert_eq!(state.mode, WorkspaceMode::Writing);
        state.go_to(chapter);
        assert_eq!(state.selected, Some(chapter), "a chapter is chosen, as a click in the library chooses it");
        assert_eq!(state.library_tab, LibraryTab::Book);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A note lists the texts that name it without a link, each with the
    /// sentence that names it. Linking one from there moves it to what links
    /// to the note.
    #[test]
    fn a_note_lists_where_it_is_named_without_a_link() {
        let (mut state, dir) = open_state("mentions");
        let scene = state.selected.unwrap();
        let tobin = add_note(&mut state, "Old Tobin", "Mends nets.");
        let mara = add_note(&mut state, "Mara", "She visits Tobin at the loft. Then she leaves.");
        let linked = add_note(&mut state, "Gull", "It cried over [[Old Tobin]].");
        state.select_node(scene);
        state.apply_editor_markdown("The ferry came in. Tobin was waiting on the quay!\n\nNothing else.");
        state.flush_editor();

        let found = state.unlinked_mentions(tobin);
        let mut sentences: Vec<(Id, &str)> = found.iter().map(|mention| (mention.id, mention.sentence.as_str())).collect();
        sentences.sort_by_key(|(id, _)| id.to_string());
        let mut wanted = vec![(scene, "Tobin was waiting on the quay!"), (mara, "She visits Tobin at the loft.")];
        wanted.sort_by_key(|(id, _)| id.to_string());
        assert_eq!(sentences, wanted, "a [[link]] is not an unlinked mention, nor the note itself");
        assert!(found.iter().all(|mention| mention.id != linked));
        // The sentence is the one with the name, not one with its article.
        assert_eq!(sentence_naming("The door was open. She climbed the Lighthouse stairs.", &["The Lighthouse", "The", "Lighthouse"]).as_deref(), Some("She climbed the Lighthouse stairs."));

        // Opening the note finds them; linking one moves it to Linked here.
        state.select_node(tobin);
        assert_eq!(state.open_note_mentions.len(), 2);
        state.link_mention(scene);
        assert!(state.backlinks(tobin).iter().any(|link| link.id == scene && link.from_context));
        assert_eq!(state.open_note_mentions.iter().map(|mention| mention.id).collect::<Vec<_>>(), [mara]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Go to finds a note by its title or its folder's, says where it is,
    /// and opens it in the page, with the library on its tab.
    #[test]
    fn go_to_finds_notes_by_title_and_folder() {
        let (mut state, dir) = open_state("go-to-notes");
        let mara = add_note(&mut state, "Mara Venn", "A pilot.");
        let found = state.quick_matches("mara");
        let note = found.iter().find(|item| item.id == mara).expect("the note is found");
        assert_eq!(note.place, "Notes › Research");
        assert_eq!(note.kind, NodeKind::Note);
        assert!(state.quick_matches("research venn").iter().any(|item| item.id == mara), "its folder's name counts");
        assert!(state.quick_matches("research").iter().any(|item| item.place == "Notes"), "and a folder of notes is found");

        state.select_node(state.binder.draft_root().map(|root| state.binder.scenes_under(root.id)[0].1).unwrap());
        state.toggle_quick_open();
        state.go_to(mara);
        assert_eq!(state.selected, Some(mara));
        assert_eq!(state.mode, WorkspaceMode::Writing);
        assert_eq!(state.library_tab, LibraryTab::Notes);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The Notes tab keeps pinned notes and the last ones opened above the
    /// folders, and orders each folder as arranged, by name, or by when its
    /// notes last changed. Pins and the order are kept with the project.
    #[test]
    fn notes_are_pinned_kept_as_recent_and_ordered() {
        let (mut state, dir) = open_state("notes-order");
        let zed = add_note(&mut state, "Zed", "One.");
        let amy = add_note(&mut state, "Amy", "Two.");
        let mid = add_note(&mut state, "Mid", "Three.");
        let names = |state: &StudioState| {
            state.note_rows().iter().filter(|row| [zed, amy, mid].contains(&row.id)).map(|row| row.title.clone()).collect::<Vec<_>>()
        };
        assert_eq!(state.notes_order(), NotesOrder::Arranged);
        state.set_notes_order(NotesOrder::Name);
        assert_eq!(names(&state), ["Amy", "Mid", "Zed"]);
        state.select_node(zed);
        state.apply_editor_markdown("One, changed.");
        state.flush_editor();
        state.set_notes_order(NotesOrder::Changed);
        assert_eq!(names(&state)[0], "Zed", "the note changed last comes first");

        // Recent: the notes opened, the latest first.
        state.select_node(amy);
        state.select_node(zed);
        let recent: Vec<Id> = state.recent_note_rows().iter().map(|row| row.id).collect();
        assert_eq!(recent[..2], [zed, amy]);

        // Pinned: kept with the project, and not in Recent.
        state.toggle_pin(mid);
        assert!(state.is_pinned(mid));
        assert_eq!(state.pinned_note_rows().iter().map(|row| row.id).collect::<Vec<_>>(), [mid]);
        state.select_node(mid);
        assert!(state.recent_note_rows().iter().all(|row| row.id != mid), "a pinned note is not listed twice");
        state.save_all();
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        let mut reopened = StudioState::default();
        reopened.open_project_at(root);
        assert!(reopened.is_pinned(mid));
        assert_eq!(reopened.notes_order(), NotesOrder::Changed);
        state.toggle_pin(mid);
        assert!(!state.is_pinned(mid));
        assert!(state.pinned_note_rows().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A note keeps its other names, as `aliases:` in its file: each once in
    /// any case, never empty, and never its own title.
    #[test]
    fn a_note_keeps_its_other_names() {
        let (mut state, dir) = open_state("aliases");
        let tobin = add_note(&mut state, "Old Tobin", "Mends nets.");
        state.add_alias(tobin, " Tobs ");
        state.add_alias(tobin, "tobs");
        state.add_alias(tobin, "old tobin");
        state.add_alias(tobin, "  ");
        state.add_alias(tobin, "the Netman");
        assert_eq!(state.binder.get(tobin).unwrap().aliases, ["Tobs", "the Netman"]);
        state.remove_alias(tobin, "THE NETMAN");
        assert_eq!(state.binder.get(tobin).unwrap().aliases, ["Tobs"]);
        // The page is sent them, for the [[ suggestions.
        let target = state.note_link_targets().into_iter().find(|target| target.title == "Old Tobin").unwrap();
        assert_eq!(target.aliases, ["Tobs"]);

        state.save_all();
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        let file = state.store.as_ref().unwrap().borrow().file_of(tobin).unwrap();
        let written = std::fs::read_to_string(root.join(&file)).unwrap();
        assert!(written.contains("aliases:\n  - Tobs\n"), "{written}");
        let mut reopened = StudioState::default();
        reopened.open_project_at(root);
        assert_eq!(reopened.binder.get(tobin).unwrap().aliases, ["Tobs"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A note is found by its other names as by its title: Named here offers
    /// it, it lists the text under Named without a link with the sentence
    /// that names it, the diagnostics count it under its title, and the
    /// spelling accepts the name.
    #[test]
    fn a_note_is_found_by_its_other_names() {
        let (mut state, dir) = open_state("alias-found");
        let scene = state.selected.unwrap();
        let tobin = add_note(&mut state, "Old Tobin", "Mends nets.");
        state.add_alias(tobin, "Netmaker");
        state.select_node(scene);
        state.apply_editor_markdown("The quay was empty. The Netmaker waited there. Nobody else came.");
        state.flush_editor();

        assert!(state.named_here.contains(&tobin), "Named here offers it");
        let found = state.unlinked_mentions(tobin);
        assert_eq!(found.iter().map(|mention| (mention.id, mention.sentence.as_str())).collect::<Vec<_>>(), [(scene, "The Netmaker waited there.")]);
        let report = state.scene_report(scene).unwrap();
        assert!(
            report.facts.characters.iter().any(|mention| mention.name == "Old Tobin" && mention.count == 1),
            "counted under the note's title: {:?}",
            report.facts.characters
        );
        let unknown: Vec<String> = state.unknown_words().into_iter().map(|item| item.word).collect();
        assert!(!unknown.contains(&"Netmaker".to_string()), "{unknown:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Renaming a note offers, in the notice, to keep its old title as
    /// another name, while that message is shown. A scene's rename does not.
    #[test]
    fn renaming_a_note_offers_to_keep_its_old_title() {
        let (mut state, dir) = open_state("keep-old-name");
        let scene = state.selected.unwrap();
        let tobin = add_note(&mut state, "Tobin", "Mends nets.");
        state.rename_item(tobin, "Old Tobin");
        assert_eq!(state.keep_name_offered().as_deref(), Some("Tobin"));
        state.keep_old_name();
        assert_eq!(state.binder.get(tobin).unwrap().aliases, ["Tobin"]);
        assert!(state.keep_name_offered().is_none(), "taken once");

        state.rename_item(tobin, "Tobin Marsh");
        assert_eq!(state.keep_name_offered().as_deref(), Some("Old Tobin"));
        state.status = "Saved".into();
        assert!(state.keep_name_offered().is_none(), "another message ends the offer");

        state.rename_item(scene, "The Quay");
        assert!(state.keep_name_offered().is_none(), "a scene keeps no other names");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A note's row counts its open tasks, as it is now while it is open and
    /// as last saved when it is not.
    #[test]
    fn a_notes_row_counts_its_open_tasks() {
        let (mut state, dir) = open_state("open-tasks");
        let scene = state.selected.unwrap();
        let rope = add_note(&mut state, "Rope", "- [ ] buy rope\n- [x] mend the net\n  - [ ] tar it");
        let open = |state: &StudioState| state.note_rows().into_iter().find(|row| row.id == rope).unwrap().open_tasks;
        assert_eq!(open(&state), 2, "the open ones, nested too");
        state.select_node(rope);
        state.apply_editor_markdown("- [x] buy rope\n- [x] mend the net\n  - [ ] tar it");
        assert_eq!(open(&state), 1, "the open note as it is now");
        state.select_node(scene);
        assert_eq!(open(&state), 1, "as saved");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A picture's path is relative to its item's file, so the page is told
    /// the folder the open item's file is in.
    #[test]
    fn the_open_items_folder_is_where_its_file_is() {
        let (mut state, dir) = open_state("item-folder");
        let scene = state.selected.unwrap();
        assert_eq!(state.open_item_folder(), "manuscript");
        let note = add_note(&mut state, "Mara", "A pilot.");
        state.select_node(note);
        assert_eq!(state.open_item_folder(), "notes");
        state.select_node(scene);
        assert_eq!(state.open_item_folder(), "manuscript");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A picture dropped or pasted on the page is kept in attachments/,
    /// under the open item, and its line comes back, written as the item's
    /// file sees it. Anything that is not a PNG or JPEG picture is refused.
    #[test]
    fn a_picture_dropped_on_the_page_is_kept_with_the_item() {
        let (mut state, dir) = open_state("drop-picture");
        let note = add_note(&mut state, "Lighthouse", "Dark.");
        state.select_node(note);
        // "\x89PNG\r\n\x1a\nquay", as the page sends it.
        let line = state.add_picture("iVBORw0KGgpxdWF5", "the [quay].png").expect("a picture is kept");
        let prefix = format!("![the quay](../attachments/{note}/");
        assert!(line.starts_with(&prefix) && line.ends_with(".png)"), "{line}");
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        let path = line.split_once("](").unwrap().1.trim_end_matches(')');
        let file = root.join(path.trim_start_matches("../"));
        assert_eq!(std::fs::read(&file).unwrap(), b"\x89PNG\r\n\x1a\nquay");
        assert!(state.add_picture("PHN2Zz4=", "fake.png").is_none(), "<svg> named a picture");
        assert!(state.status.contains("PNG or JPEG"), "{}", state.status);
        assert!(state.add_picture("not base64!", "x.png").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The check before compiling lists the pictures whose file is not there,
    /// and a picture that is there is read for the compile.
    #[test]
    fn the_check_lists_pictures_that_are_not_there() {
        let (mut state, dir) = open_state("missing-picture");
        let scene = state.selected.unwrap();
        let line = state.add_picture("iVBORw0KGgpxdWF5", "quay.png").unwrap();
        state.apply_editor_markdown(&format!("{line}\n\n![Gone](../attachments/gone.png)\n\n![Fake](../attachments/fake.png)"));
        state.flush_editor();
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        std::fs::write(root.join("attachments").join("fake.png"), b"<svg/>").unwrap();
        let check = state.check_compile();
        let found: Vec<CheckFinding> = check.lines.iter().filter(|line| line.id == scene).map(|line| line.finding).collect();
        assert!(found.contains(&CheckFinding::MissingPictures(2)), "{found:?}");
        let path = line.split_once("](").unwrap().1.trim_end_matches(')');
        let read = state.store.as_ref().unwrap().borrow().read_picture(path, "manuscript");
        assert_eq!(read.as_deref(), Some(&b"\x89PNG\r\n\x1a\nquay"[..]));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The toolbar's Source mode button and Ctrl+E switch it, and the choice
    /// is kept with the project.
    #[test]
    fn source_mode_switches_and_is_kept() {
        let (mut state, dir) = open_state("source-mode");
        assert!(!state.markdown_options().source_mode, "a project starts in live preview");
        state.toggle_source_mode();
        assert!(state.markdown_options().source_mode);
        assert!(state.status.starts_with("Source mode"), "{}", state.status);
        state.save_all();
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        let mut reopened = StudioState::default();
        reopened.open_project_at(root);
        assert!(reopened.markdown_options().source_mode, "kept with the project");
        reopened.toggle_source_mode();
        assert!(!reopened.markdown_options().source_mode);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A link to a heading is a link to its note, the page is told each
    /// note's headings for `[[`, and opening such a link opens the note at
    /// its heading.
    #[test]
    fn a_link_to_a_heading_opens_its_note_there() {
        let (mut state, dir) = open_state("heading-links");
        let scene = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara Venn", "A pilot.\n\n## Wants\n\nThe sea.\n\n## Fears\n\nThe hill.");
        state.select_node(scene);
        state.apply_editor_markdown("She thought of [[Mara Venn#Wants]].");
        state.flush_editor();
        assert!(state.backlinks(mara).iter().any(|link| link.id == scene), "it links to the note");
        let target = state.note_link_targets().into_iter().find(|target| target.title == "Mara Venn").unwrap();
        assert_eq!(target.headings, ["Wants", "Fears"]);
        state.open_note_titled("mara venn#Fears");
        assert_eq!(state.selected, Some(mara));
        assert_eq!(state.open_at_heading.as_deref(), Some("Fears"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Renaming a heading in a note, once it is saved, points the links to
    /// it at the new name, in other texts and the note itself; retyping it
    /// from empty counts, and adding or moving headings renames nothing.
    #[test]
    fn renaming_a_heading_moves_the_links_to_it() {
        let (mut state, dir) = open_state("heading-renames");
        let scene = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara Venn", "A pilot.\n\n## Wants\n\nThe sea, as in [[Mara Venn#Wants|above]].\n\n## Fears\n\nThe hill.");
        state.select_node(scene);
        state.apply_editor_markdown("She thought of [[Mara Venn#Wants]] and [[mara venn#Fears]].");
        state.flush_editor();
        state.select_node(mara);
        state.apply_editor_markdown("A pilot.\n\n## Hopes\n\nThe sea, as in [[Mara Venn#Wants|above]].\n\n## Fears\n\nThe hill.");
        state.flush_editor();
        assert!(state.status.contains("2 places"), "{}", state.status);
        assert!(state.editor_markdown().contains("[[Mara Venn#Hopes|above]]"), "the note's own link");
        state.select_node(scene);
        assert_eq!(state.editor_markdown().trim(), "She thought of [[Mara Venn#Hopes]] and [[mara venn#Fears]].");

        // Emptied, then given a new name.
        state.select_node(mara);
        state.apply_editor_markdown("A pilot.\n\n## \n\nThe sea.\n\n## Fears\n\nThe hill.");
        state.flush_editor();
        state.apply_editor_markdown("A pilot.\n\n## Dreams\n\nThe sea.\n\n## Fears\n\nThe hill.");
        state.flush_editor();
        // A heading added is no rename.
        state.apply_editor_markdown("A pilot.\n\n## Dreams\n\nThe sea.\n\n## Fears\n\nThe hill.\n\n## Home\n\nPort Ely.");
        state.flush_editor();
        state.select_node(scene);
        assert_eq!(state.editor_markdown().trim(), "She thought of [[Mara Venn#Dreams]] and [[mara venn#Fears]].");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A link's card has the note's folder and the start of its text: its
    /// first lines, cut at a word near 400 characters.
    #[test]
    fn a_link_card_has_the_start_of_its_note() {
        let (mut state, dir) = open_state("link-cards");
        let long = "word ".repeat(120);
        add_note(&mut state, "Mara", &format!("A pilot.\n\n## Wants\n\nThe sea.\n\n{long}"));
        let target = state.note_link_targets().into_iter().find(|target| target.title == "Mara").unwrap();
        assert!(target.start.starts_with("A pilot.\nWants\nThe sea.\nword word"), "{:?}", target.start);
        assert!(target.start.ends_with("word…") && target.start.chars().count() <= 401, "{:?}", target.start);
        assert!(!target.folder.is_empty() && target.tip == format!("{}: A pilot.", target.folder));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The page is sent what the open text's embeds show of each note: the
    /// whole note, or the part under a heading; nothing for a heading it
    /// has not, nor for a note the text does not embed.
    #[test]
    fn the_page_is_sent_what_an_embed_shows() {
        let (mut state, dir) = open_state("embed-texts");
        let scene = state.selected.unwrap();
        add_note(&mut state, "The Song", "Low water.\n\n## Verse\n\n*Slow* water.");
        add_note(&mut state, "Mara", "A pilot.");
        state.select_node(scene);
        state.apply_editor_markdown("![[The Song]]\n\n![[the song#VERSE]]\n\n![[The Song#Chorus]]\n\nShe sang ![[Mara]] once.");
        let targets = state.note_link_targets();
        let embeds = |title: &str| targets.iter().find(|target| target.title == title).unwrap().embeds.clone();
        let song = embeds("The Song");
        assert_eq!(song.iter().map(|(key, _)| key.as_str()).collect::<Vec<_>>(), ["", "verse"]);
        assert!(song[0].1.contains("## Verse") && song[1].1.trim() == "*Slow* water.", "{song:?}");
        assert!(embeds("Mara").is_empty(), "named in a sentence, not embedded");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The library shows the book or the notes, one tab at a time, and the
    /// tab follows what is opened: a note shows the notes, a scene the book.
    #[test]
    fn the_library_tab_follows_what_is_opened() {
        let (mut state, dir) = open_state("library-tabs");
        let scene = state.selected.unwrap();
        assert_eq!(state.library_tab, LibraryTab::Book, "a project opens on the book");
        let note = add_note(&mut state, "Mara", "A pilot.");
        state.select_node(note);
        assert_eq!(state.library_tab, LibraryTab::Notes);
        state.select_node(scene);
        assert_eq!(state.library_tab, LibraryTab::Book);
        state.library_tab = LibraryTab::Notes;
        state.select_node(state.binder.trash_root().unwrap().id);
        assert_eq!(state.library_tab, LibraryTab::Notes, "the trash leaves the tab as it is");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The writer chooses the library's layout: two tabs, as it starts, or
    /// the book and the notes in one list. The choice is the project's.
    #[test]
    fn the_library_layout_is_chosen_and_kept_with_the_project() {
        let (mut state, dir) = open_state("library-layout");
        assert!(!state.library_one_list(), "a project starts with the tabs");
        state.set_library_one_list(true);
        assert!(state.library_one_list());
        state.save_all();
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        let mut reopened = StudioState::default();
        reopened.open_project_at(root);
        assert!(reopened.library_one_list(), "kept when the project opens again");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// What the map shows is kept on this computer, in the project's
    /// local settings, and comes back when the project opens again.
    #[test]
    fn the_map_choices_are_kept() {
        let (mut state, dir) = open_state("map-show");
        assert_eq!(state.map_show(), homestead_project::MapShow::default());
        state.show_on_map(true, true);
        state.change_map_show(|show| {
            show.only_chosen = true;
            show.depth = 7;
            show.fade_unlinked = true;
            show.book_links = false;
            show.by_links = true;
        });
        let show = state.map_show();
        assert_eq!(show.depth, 3, "three steps at most");
        state.save_all();
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        let local = std::fs::read_to_string(root.join(".local/settings.json")).unwrap();
        assert!(local.contains("fade_unlinked"), "{local}");
        let shared = std::fs::read_to_string(root.join("project.json")).unwrap();
        assert!(!shared.contains("map_show"), "not shared with other computers");
        let mut reopened = StudioState::default();
        reopened.open_project_at(root);
        assert_eq!(reopened.map_show(), show);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// "Compile as footnotes" belongs to each note: setting it on a folder
    /// sets everything in it, a new note takes its folder's, and the right
    /// panel is beside a note, for its review tabs, but never a folder of notes.
    #[test]
    fn footnotes_cascade_from_a_folder_and_context_stays_off_notes() {
        let (mut state, dir) = open_state("footnote-cascade");
        let scene = state.selected.unwrap();
        assert!(state.context_shown(), "beside a scene");
        let notes = state.binder.notes_root().unwrap().id;
        let (footnotes, research) = (state.binder.children(Some(notes))[0].id, state.binder.children(Some(notes))[1].id);
        let cited = state.new_note_from_template(footnotes, "source.md").unwrap();
        assert!(state.binder.get(cited).unwrap().footnotes, "made in Footnotes");
        assert!(state.context_shown() && !state.has_context_tab(), "beside a note, without Context");
        state.select_node(research);
        assert!(!state.context_shown(), "nor a folder of notes");
        state.select_node(research);
        state.add_node(NodeKind::Folder);
        let inner = state.selected.unwrap();
        let deep = state.new_note_from_template(inner, "research.md").unwrap();
        assert!(!state.binder.get(deep).unwrap().footnotes);

        state.set_footnotes(research, true);
        assert!([research, inner, deep].iter().all(|id| state.binder.get(*id).unwrap().footnotes), "the folder and all in it");
        state.set_footnotes(deep, false);
        assert!(state.binder.get(inner).unwrap().footnotes && !state.binder.get(deep).unwrap().footnotes, "one note apart");
        state.set_footnotes(scene, true);
        assert!(!state.binder.get(scene).unwrap().footnotes, "only under Notes");
        let dots: Vec<(Id, Option<bool>)> = state.note_rows().into_iter().map(|row| (row.id, row.compiles)).collect();
        assert!(dots.contains(&(inner, Some(true))) && dots.contains(&(deep, Some(false))), "the library's dots");
        assert!(state.binder_rows().iter().all(|row| row.compiles.is_none()), "none in the manuscript");
        state.set_item_color(deep, "blue");
        assert_eq!(state.binder.get(deep).unwrap().color, "blue");
        let row = state.note_rows().into_iter().find(|row| row.id == deep).unwrap();
        assert_eq!(row.color, binder_color_hex("blue"), "the row's dot is the note's color");
        state.set_item_color(deep, "plaid");
        assert_eq!(state.binder.get(deep).unwrap().color, "", "not a binder color");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Context lists what an item is connected to, as its file will: its
    /// keywords, the notes its context and text link to, and those linked to
    /// it from Context, kept up as the text is typed.
    #[test]
    fn context_lists_what_an_item_is_connected_to() {
        let (mut state, dir) = open_state("connected");
        let scene = state.selected.unwrap();
        add_note(&mut state, "Mara", "A pilot's daughter.");
        let port = add_note(&mut state, "Port Ely", "A harbor town.");
        state.set_note_link(port, scene, true);
        state.select_node(scene);
        state.add_keyword(scene, "night");
        state.update_node_context(scene, "She looks for [[The Pilot]].".into());
        state.apply_editor_markdown("Mara ran. [[Mara]] again, and [[The Pilot]].");
        let written: Vec<String> = state.connected_of(scene).iter().map(homestead_storage::Tie::written).collect();
        assert_eq!(written, ["night", "[[The Pilot]]", "[[Mara]]", "[[Port Ely]]"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Update connections reads in a list changed by hand and writes it
    /// again as the item has it, and says when nothing was out of date.
    #[test]
    fn update_connections_writes_the_lists_that_are_out_of_date() {
        let (mut state, dir) = open_state("update-connections");
        let scene = state.selected.unwrap();
        state.add_keyword(scene, "night");
        state.save_all();
        let file = open_scene_file(&state);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("connected:
  - night
"), "{text}");
        std::fs::write(&file, text.replace("connected:
  - night
", "connected:
  - day
")).unwrap();
        state.update_connections();
        assert!(state.status.contains("Updated the connections in 1 file"), "{}", state.status);
        assert!(std::fs::read_to_string(&file).unwrap().contains("connected:
  - night
"));
        state.update_connections();
        assert_eq!(state.status, "Every file's connections are up to date.");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A scene's row carries its size for its ring's tooltip: the open
    /// scene's as it is typed, another's as last saved.
    #[test]
    fn a_scene_row_carries_the_scenes_size() {
        let (mut state, dir) = open_state("scene-size");
        let first = state.selected.unwrap();
        state.apply_editor_markdown("Mara ran for the quay.");
        let size = |state: &StudioState, id: Id| {
            let row = state.binder_rows().into_iter().find(|row| row.id == id).unwrap();
            (row.words, row.characters)
        };
        assert_eq!(size(&state, first), (5, 22), "the open scene, as typed");
        state.flush_editor();
        state.add_node(NodeKind::Scene);
        assert_eq!(size(&state, first), (5, 22), "as last saved, once another is open");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The library's Notes section holds the folders and notes under Notes,
    /// and its own search narrows it.
    #[test]
    fn the_library_lists_notes_and_a_search_narrows_them() {
        let (mut state, dir) = open_state("note-rows");
        let mara = add_note(&mut state, "Mara", "A pilot's daughter.");
        add_note(&mut state, "Port Ely", "A harbor town.");
        let rows: Vec<(String, u32)> = state.note_rows().into_iter().map(|row| (row.title, row.depth)).collect();
        assert_eq!(rows[0], ("Footnotes".to_string(), 0));
        assert_eq!(rows[1], ("Research".to_string(), 0));
        assert!(rows.contains(&("Mara".to_string(), 1)) && rows.contains(&("Port Ely".to_string(), 1)), "{rows:?}");

        state.notes_search = "harbor".into();
        let found: Vec<String> = state.note_rows().into_iter().map(|row| row.title).collect();
        assert_eq!(found, ["Research", "Port Ely"], "the note that matches and its folder");
        state.notes_search.clear();

        // + Note adds inside the chosen folder of notes.
        let research = state.binder.get(mara).unwrap().parent_id.unwrap();
        state.select_node(research);
        let added = state.add_in_notes(NodeKind::Note).unwrap();
        assert_eq!(state.binder.get(added).unwrap().parent_id, Some(research));
        assert_eq!(state.selected, Some(added));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_notes_map_is_the_notes_and_tab_adds_a_note() {
        let (mut state, dir) = open_state("notes-map");
        state.show_on_map(true, true);
        state.show_on_map(false, false);
        let (root, map) = state.current_map().unwrap();
        assert_eq!(Some(root), state.binder.notes_root().map(|node| node.id));
        let research = state.binder.children(Some(root))[1].id;
        assert!(map.get(research).is_some(), "its folders are on it");
        let note = state.binder.children(Some(research)).first().map(|node| node.id).or_else(|| state.binder.children(Some(root)).iter().find(|node| node.kind == NodeKind::Note).map(|node| node.id));
        if let Some(note) = note {
            assert!(map.get(note).is_some(), "and its notes");
        }
        let added = state.add_from_map(research, true).unwrap();
        let node = state.binder.get(added).unwrap();
        assert_eq!((node.kind, node.parent_id), (NodeKind::Note, Some(research)));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A note in the Research folder, with this title and text.
    fn add_note(state: &mut StudioState, title: &str, text: &str) -> Id {
        let notes = state.binder.notes_root().unwrap().id;
        let research = state.binder.children(Some(notes))[1].id;
        let note = state.new_note_from_template(research, "research.md").unwrap();
        state.rename_item(note, title);
        state.apply_editor_markdown(text);
        state.flush_editor();
        note
    }


    fn open_state(tag: &str) -> (StudioState, PathBuf) {
        let dir = std::env::temp_dir().join(format!("ws-ui-{tag}-{}", Id::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut state = StudioState::default();
        state.create_project_in(dir.clone());
        assert!(state.session.is_some(), "{}", state.status);
        (state, dir)
    }

    #[test]
    fn a_new_project_folder_ends_in_homestead() {
        let (state, dir) = open_state("ending");
        let root = state.project_root().unwrap();
        assert_eq!(root.extension().and_then(|ending| ending.to_str()), Some("homestead"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn snapshot_comparison_reads_unsaved_text_and_other_snapshots() {
        let (mut state, dir) = open_state("compare");
        assert!(state.snapshot_comparison().is_none());

        state.apply_editor_markdown("She opened the door.");
        state.snapshot();
        state.apply_editor_markdown("She opened the red door.\n\nNobody was there.");
        state.snapshot();
        // Typed after the last snapshot and not saved yet.
        state.apply_editor_markdown("She opened the red door.");

        let snapshots = state.snapshots_for_selected();
        assert_eq!(snapshots.len(), 2);
        let (newest, oldest) = (snapshots[0].id, snapshots[1].id);

        state.compare_snapshot(oldest);
        let against_current = state.snapshot_comparison().unwrap().unwrap();
        assert_eq!(against_current.newer, "Current text");
        assert_eq!(against_current.diff.paragraphs.len(), 1);
        assert_eq!(against_current.diff.paragraphs[0].change, ParagraphChange::Changed);
        assert_eq!(against_current.diff.words_added, 1);

        // Either snapshot can be the one chosen first; the older stays on the left.
        state.set_compare_against(Some(newest));
        let between = state.snapshot_comparison().unwrap().unwrap();
        assert_eq!(between.diff.paragraphs.len(), 2);
        assert_eq!(between.diff.paragraphs[1].change, ParagraphChange::Added);
        state.compare_snapshot(newest);
        state.set_compare_against(Some(oldest));
        assert_eq!(state.snapshot_comparison().unwrap().unwrap().diff, between.diff);

        // Comparing changes nothing on disk.
        assert_eq!(state.snapshots_for_selected().len(), 2);
        assert_eq!(state.editor_text, "She opened the red door.");

        state.compare_snapshot(newest);
        assert!(state.snapshot_comparison().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn review_edits_redraw_the_editor_and_save_with_the_scene() {
        let (mut state, dir) = open_state("review");
        state.apply_editor_markdown("The {==harbor==}{>>which one?<<} was {==quiet==}.\n\n{==Too long.==}{>>cut<<}");
        assert_eq!(state.review_items().len(), 3);
        let epoch = state.editor_epoch;

        state.set_note_kind(0, NoteKind::Question);
        state.resolve_note(0, true);
        state.set_note_text(1, "cut this");
        assert!(state.editor_epoch > epoch);
        let page = state.editor_markdown();
        assert!(page.contains("{>>(resolved) Question: which one?<<}"), "{page}");

        // What the page sends back after the redraw is not a new edit.
        let undo_to = |state: &StudioState| state.session.as_ref().unwrap().undo_target().map(|doc| doc.to_html());
        let before = undo_to(&state);
        state.apply_editor_markdown(&page);
        assert_eq!(undo_to(&state), before);

        state.flush_editor();
        let doc_id = state.session.as_ref().unwrap().document_id();
        let saved = state.store.as_ref().unwrap().borrow().load_document(doc_id).unwrap();
        let items = saved.review_items();
        assert_eq!(
            items[0].kind,
            ReviewKind::Note {
                comment: "which one?".into(),
                kind: NoteKind::Question,
                resolved: true,
            }
        );
        assert!(matches!(&items[2].kind, ReviewKind::Note { comment, .. } if comment == "cut this"));

        state.remove_review(ReviewTarget::Highlight(0));
        state.remove_resolved_notes();
        let left = state.review_items();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].text, "Too long.");
        assert_eq!(state.editor_text, "The harbor was quiet.\nToo long.");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rich_text_pasted_on_the_markdown_page_comes_in_as_markdown() {
        // What a browser on Windows puts on the clipboard: a fragment marked
        // inside a page with a style sheet and a title.
        let clipboard = concat!(
            "<html><head><title>Notes</title><style>p { color: red; }</style></head><body>",
            "<!--StartFragment--><p>She opened the <b>red</b> door.</p>",
            "<p>A <i>gull</i> cried.<o:p></o:p></p><!--EndFragment--></body></html>"
        );
        assert_eq!(pasted_markdown(clipboard), "She opened the **red** door.

A *gull* cried.");
        // One paragraph is a line, to go into the paragraph it is pasted in.
        assert_eq!(pasted_markdown("<span>a <a href=\"https://example.com\">link</a></span>"), "a [link](https://example.com)");
        assert_eq!(pasted_markdown("<style>p {}</style><p> </p>"), "");
        assert_eq!(pasted_markdown("<header>Kept</header>"), "Kept", "a tag that only starts like head is not head");
    }

    #[test]
    fn the_markdown_page_reads_and_writes_the_scene() {
        let (mut state, dir) = open_state("markdown-page");
        state.apply_editor_markdown("");
        assert_eq!(state.editor_markdown(), "", "an empty scene is an empty page");
        state.apply_editor_markdown("She opened the **red** door.\n\nNobody spoke.");
        assert_eq!(state.editor_markdown(), "She opened the **red** door.

Nobody spoke.");
        let ids: Vec<_> = state.session.as_ref().unwrap().document().blocks.iter().map(|block| block.id).collect();
        let epoch = state.editor_epoch;

        // A change from the page: the document follows, keeps its blocks'
        // ids, and the page is not drawn again for it.
        state.apply_editor_markdown("She opened the *red* door.

Nobody spoke. A gull cried.");
        let document = state.session.as_ref().unwrap().document().clone();
        assert_eq!(document.blocks.iter().map(|block| block.id).collect::<Vec<_>>(), ids);
        assert_eq!(state.editor_text, "She opened the red door.
Nobody spoke. A gull cried.");
        assert_eq!(state.editor_epoch, epoch);
        assert!(state.has_unsaved());
        // The same text again is no change and no undo step.
        state.apply_editor_markdown("She opened the *red* door.

Nobody spoke. A gull cried.");
        state.undo();
        assert_eq!(state.editor_markdown(), "She opened the **red** door.

Nobody spoke.");
        assert!(state.editor_epoch > epoch, "an undo redraws the page");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn tracked_changes_are_accepted_rejected_and_kept_across_reopen() {
        let (mut state, dir) = open_state("track");
        state.apply_editor_markdown("She opened the door.\n\nNobody spoke.");
        assert!(!state.is_tracking());
        assert!(state.tracked_changes().is_empty());

        state.start_tracking();
        assert!(state.is_tracking());
        assert!(state.tracked_changes().is_empty());

        state.apply_editor_markdown("She opened the red door.\n\nA gull cried.\n\nNobody spoke.\n\nThe end.");
        assert_eq!(state.tracked_changes().len(), 3);

        // Accepting keeps the text and drops the change.
        state.accept_tracked_change(0);
        assert_eq!(state.tracked_changes().len(), 2);
        assert!(state.editor_text.starts_with("She opened the red door."));

        // Rejecting takes the paragraph back out of the text, and undo returns it.
        let epoch = state.editor_epoch;
        state.reject_tracked_change(0);
        assert_eq!(state.editor_text, "She opened the red door.\nNobody spoke.\nThe end.");
        assert!(state.editor_epoch > epoch);
        assert_eq!(state.tracked_changes().len(), 1);
        state.undo();
        assert_eq!(state.tracked_changes().len(), 2);

        // The baseline is in the project, so the changes survive closing it.
        state.flush_editor();
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        let mut reopened = StudioState::default();
        reopened.open_project_at(root);
        assert!(reopened.is_tracking());
        assert_eq!(reopened.tracked_changes().len(), 2);

        reopened.reject_all_tracked_changes();
        assert_eq!(reopened.editor_text, "She opened the red door.\nNobody spoke.");
        assert!(reopened.tracked_changes().is_empty());
        reopened.undo();
        reopened.accept_all_tracked_changes();
        assert!(reopened.tracked_changes().is_empty());
        assert!(reopened.editor_text.ends_with("The end."));

        reopened.stop_tracking();
        assert!(!reopened.is_tracking());
        assert!(reopened.editor_text.ends_with("The end."));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn spelling_uses_the_dictionary_project_words_and_note_titles() {
        let (mut state, dir) = open_state("spell");
        assert_eq!(state.spelling_language().as_deref(), Some("en_US"));
        state.apply_editor_markdown("Maravance did not recieve teh letter. Teh end, said Zhul.");
        let words: Vec<String> = state.unknown_words().into_iter().map(|item| item.word).collect();
        assert_eq!(words, ["Maravance", "recieve", "teh", "Teh", "Zhul"]);
        assert!(state.spelling_suggestions("recieve").contains(&"receive".to_string()));

        state.add_project_word("Zhul");
        state.add_project_word("zhul");
        assert_eq!(state.project_words(), ["zhul"]);
        let scene = state.selected.unwrap();
        add_note(&mut state, "Maravance Oduya", "A pilot.");
        state.select_node(scene);
        state.replace_misspelling("recieve", "receive");
        state.replace_misspelling("teh", "the");
        let words: Vec<String> = state.unknown_words().into_iter().map(|item| item.word).collect();
        assert_eq!(words, ["Teh"]);
        assert!(state.editor_text.contains("receive the letter"));
        state.undo();
        assert!(state.editor_text.contains("receive teh letter"));

        // The switch, the language, and the word list are saved in the project.
        state.set_spelling(None);
        assert!(state.unknown_words().is_empty());
        state.save_all();
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        let mut reopened = StudioState::default();
        reopened.open_project_at(root);
        assert!(reopened.spelling_language().is_none());
        assert_eq!(reopened.project_words(), ["zhul"]);
        reopened.set_spelling(Some("missing_XX".into()));
        assert_eq!(reopened.spelling_language().as_deref(), Some("en_US"));
        reopened.remove_project_word("zhul");
        assert!(reopened.unknown_words().iter().any(|item| item.word == "Zhul"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn scene_diagnostics_report_the_text_and_a_context_saves_with_the_project() {
        let (mut state, dir) = open_state("diagnostics");
        let scene = state.selected.unwrap();
        assert!(state.has_scene_diagnostics(scene));
        let manuscript = state
            .binder
            .nodes
            .iter()
            .find(|node| node.kind == NodeKind::DraftRoot)
            .map(|node| node.id)
            .unwrap();
        assert!(!state.has_scene_diagnostics(manuscript));

        // A new scene has its opening line, and nothing to check yet.
        assert!(state.scene_report(scene).unwrap().findings.is_empty());

        add_note(&mut state, "Mara Vance", "A pilot's daughter.");
        state.select_node(scene);
        state.apply_editor_markdown("The boat was gone.");
        assert_eq!(state.scene_report(scene).unwrap().findings, [Finding::NoCharacterNamed]);
        state.apply_editor_markdown("Mara ran for the harbor. “Wait,” said the pilot.");
        state.update_node_context(scene, "Reach the harbor.\n\nThe boat has gone.".into());
        assert!(state.has_unsaved());
        let report = state.scene_report(scene).unwrap();
        assert!(report.findings.is_empty(), "{:?}", report.findings);
        assert_eq!(report.facts.words, 9);
        assert_eq!(report.facts.characters[0].name, "Mara Vance");
        assert_eq!(report.facts.dialogue_percent, 11);

        state.save_all();
        assert!(!state.has_unsaved());
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        let mut reopened = StudioState::default();
        reopened.open_project_at(root);
        assert_eq!(reopened.binder.get(scene).unwrap().summary(), "Reach the harbor.");
        reopened.load_diagnostic_texts();
        // Another scene is on screen; the table still reads this one's text.
        reopened.session = None;
        assert_eq!(reopened.scene_report(scene).unwrap().facts.words, 9);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The file of the open scene, found by the id in it.
    fn open_scene_file(state: &StudioState) -> PathBuf {
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        let id = state.session.as_ref().unwrap().document_id().to_string();
        std::fs::read_dir(root.join("manuscript"))
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| std::fs::read_to_string(path).unwrap_or_default().contains(&id))
            .unwrap()
    }

    #[test]
    fn escape_cancels_a_delete_waiting_for_its_second_click() {
        let (mut state, dir) = open_state("cancel");
        state.confirm_empty_trash = true;
        assert!(state.cancel_confirmation());
        assert!(!state.cancel_confirmation() && !state.confirm_empty_trash);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn choosing_the_open_mode_does_nothing() {
        let mut state = StudioState::default();
        assert!(!state.choose_mode(WorkspaceMode::Writing));
        assert!(state.choose_mode(WorkspaceMode::Outliner));
        assert_eq!(state.mode, WorkspaceMode::Outliner);
        assert!(!state.choose_mode(WorkspaceMode::Outliner));
        // From focus mode, the same mode brings the window back.
        state.focus_mode = true;
        assert!(state.choose_mode(WorkspaceMode::Outliner));
        assert!(!state.focus_mode);
    }

    /// The binder lists the scenes in their chapters, under the books and
    /// parts they are in, each row with what it shows; a search keeps the
    /// scenes that match and what they are in.
    #[test]
    fn the_binder_holds_the_scenes_in_their_chapters_and_a_search_narrows_it() {
        let (mut state, dir) = open_state("scene-list");
        let book = state.binder.manuscript_books()[0].id;
        state.choose_library(book);
        state.mode = WorkspaceMode::History;
        state.choose_library(book);
        assert_eq!(state.mode, WorkspaceMode::Writing);
        assert_eq!(state.shown_container(), Some(book));
        state.apply_editor_markdown("Finch had learned that the desert kept nothing.");
        state.save_all();
        let scene = state.selected.unwrap();
        let chapter = state.binder.get(scene).unwrap().parent_id.unwrap();
        state.update_node_status(scene, "Done".into());
        let rows = state.binder_rows();
        let depth = |id: Id| rows.iter().find(|row| row.id == id).map(|row| row.depth);
        assert_eq!((depth(book), depth(chapter), depth(scene)), (Some(0), Some(1), Some(2)), "nested");
        let chapter_row = rows.iter().find(|row| row.id == chapter).unwrap();
        assert_eq!((chapter_row.scenes, chapter_row.finished), (1, 1), "its ring");

        state.add_node(NodeKind::Scene);
        let other = state.selected.unwrap();
        state.search = "desert".into();
        let shown: Vec<Id> = state.binder_rows().iter().map(|row| row.id).collect();
        assert!(shown.contains(&scene) && shown.contains(&chapter) && !shown.contains(&other), "{shown:?}");
        state.search = "chapter 1".into();
        assert!(state.binder_rows().iter().any(|row| row.id == other), "a chapter whose name matches keeps its scenes");
        state.search.clear();
        state.toggle_collapsed(chapter);
        assert!(!state.binder_rows().iter().any(|row| row.id == scene), "folded");
        state.search = "desert".into();
        assert!(state.binder_rows().iter().any(|row| row.id == scene), "a search opens what it found");
        state.search.clear();
        state.toggle_collapsed(chapter);
        // A chosen row that is gone falls back to a container that is there.
        state.library_selection = Some(Id::new());
        assert!(state.shown_container().is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_folded_library_row_hides_what_is_inside_it_and_stays_folded() {
        let (mut state, dir) = open_state("fold");
        let book = state.binder.manuscript_books()[0].id;
        let inside_book = |state: &StudioState| {
            state.binder_rows().iter().filter(|row| row.id != book).count()
        };
        let before = inside_book(&state);
        assert!(before > 0, "a new project has a chapter in its book");
        assert!(state.binder_rows().iter().any(|row| row.id == book && row.has_children));
        state.toggle_collapsed(book);
        assert!(state.is_collapsed(book));
        assert_eq!(inside_book(&state), 0);
        // Folding is this computer's choice and outlasts closing the project.
        state.save_all();
        let root = state.project_root().unwrap();
        let mut reopened = StudioState::default();
        reopened.open_project_at(root);
        assert!(reopened.is_collapsed(book));
        reopened.toggle_collapsed(book);
        assert_eq!(inside_book(&reopened), before);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn keywords_show_on_cards_and_a_saved_filter_lists_their_scenes() {
        let (mut state, dir) = open_state("keywords");
        let tagged = state.selected.unwrap();
        state.add_node(NodeKind::Scene);
        let other = state.selected.unwrap();
        state.add_keyword(tagged, "Flashback");
        let card = |state: &StudioState, id: Id| state.binder_rows().into_iter().find(|row| row.id == id);
        let shown = card(&state, tagged).unwrap();
        assert_eq!(shown.keywords.len(), 1);
        assert!(!shown.keywords[0].1.is_empty(), "the keyword has a color");

        state.add_filter(SavedFilter {
            id: Id::new(),
            name: String::new(),
            keywords: vec!["flashback".into()],
            any: false,
            without: vec!["draft".into()],
            entries: Vec::new(),
            status: String::new(),
            text: String::new(),
        });
        assert_eq!(state.binder.filters[0].name, "flashback, not draft", "named for what it looks for");
        assert!(card(&state, tagged).is_some());
        assert!(card(&state, other).is_none(), "the filter shows only its matches");

        // The search's `#keyword` is not looked for in the text.
        state.search = "#flashback writing".into();
        assert!(state.shown_scenes().unwrap().contains(&tagged), "the keyword, and the words in the text");
        state.search = "#flashback".into();
        assert!(state.shown_scenes().unwrap().contains(&tagged), "the keyword alone, not looked for in the text");
        state.search.clear();

        state.keyword_filter = Some("Flashback".into());
        assert!(state.chosen_allows(tagged) && !state.chosen_allows(other));
        // A keyword nested under the one chosen counts, in any alphabet's case.
        state.add_keyword(other, "AÇÃO/fuga");
        state.keyword_filter = Some("ação".into());
        assert!(state.chosen_allows(other) && !state.chosen_allows(tagged));
        state.remove_keyword(other, "AÇÃO/fuga");
        state.keyword_filter = None;
        // A keyword with an empty part is refused, and says why.
        state.add_keyword(other, "act//two");
        assert!(state.status.contains("not a keyword"), "{}", state.status);
        assert!(state.binder.get(other).unwrap().keywords.is_empty());

        // Changing a saved filter keeps its row and shows what it finds now.
        let filter = state.binder.filters[0].id;
        state.edit_filter(filter);
        assert_eq!(state.editing_filter, Some(filter));
        let mut changed = state.binder.filters[0].clone();
        changed.keywords.clear();
        changed.without.clear();
        changed.name = "Everything".into();
        state.add_filter(changed);
        assert_eq!(state.binder.filters.len(), 1);
        assert_eq!(state.binder.filters[0].name, "Everything");
        assert!(card(&state, other).is_some());
        assert_eq!(state.editing_filter, None);

        state.remove_filter(filter);
        assert!(state.binder.filters.is_empty() && state.filter_selection.is_none());
        state.remove_keyword(tagged, "Flashback");
        assert!(state.binder.keywords.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_books_deadline_is_shared_and_gives_a_pace() {
        let (mut state, dir) = open_state("deadline");
        assert_eq!(state.compile_book_pace(), None);
        state.set_compile_book_deadline(Some("not a day".into()));
        assert_eq!(state.compile_book_deadline(), None);
        state.set_compile_book_deadline(Some("2999-01-01".into()));
        assert_eq!(state.compile_book_deadline().as_deref(), Some("2999-01-01"));
        assert!(matches!(state.compile_book_pace(), Some(Pace::Due { .. })));
        state.save_all();
        let root = state.project_root().unwrap();
        let shared = std::fs::read_to_string(root.join("project.json")).unwrap();
        assert!(shared.contains("2999-01-01"), "the deadline goes with the book");
        state.set_compile_book_deadline(None);
        assert_eq!(state.compile_book_pace(), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_page_style_is_this_computers_and_stays_in_its_limits() {
        let (mut state, dir) = open_state("page-style");
        assert_eq!(state.page_style(), PageStyle::default());
        let wide = PageStyle { line_length: 900, first_line_indent: 15, ..PageStyle::default() };
        state.set_page_style(wide);
        assert_eq!(state.page_style().line_length, 100);
        assert_eq!(state.page_style().first_line_indent, 15);
        state.save_all();
        let root = state.project_root().unwrap();
        let local = std::fs::read_to_string(root.join(".local").join("settings.json")).unwrap();
        let local: serde_json::Value = serde_json::from_str(&local).unwrap();
        assert_eq!(local["page"]["first_line_indent"], 15);
        let shared = std::fs::read_to_string(root.join("project.json")).unwrap();
        assert!(!shared.contains("first_line_indent"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_scene_added_with_a_chapter_chosen_lands_in_that_chapter() {
        let (mut state, dir) = open_state("add-here");
        let first_scene = state.selected.unwrap();
        state.add_node(NodeKind::Chapter);
        let second_chapter = state.selected.unwrap();
        // Back on a scene of the first chapter, then choose the second one.
        state.select_node(first_scene);
        state.choose_library(second_chapter);
        state.add_node(NodeKind::Scene);
        let added = state.selected.unwrap();
        assert_eq!(state.binder.get(added).unwrap().parent_id, Some(second_chapter));
        assert!(state.binder_rows().iter().any(|row| row.id == added));
        // The next one goes beside it, in the same chapter.
        state.add_node(NodeKind::Scene);
        assert_eq!(state.binder.get(state.selected.unwrap()).unwrap().parent_id, Some(second_chapter));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A scene and a note, both trashed: `(state, dir, scene, note)`.
    fn trashed_scene_and_note(tag: &str) -> (StudioState, PathBuf, Id, Id) {
        let (mut state, dir) = open_state(tag);
        let scene = state.selected.unwrap();
        let note = state.add_in_notes(NodeKind::Note).unwrap();
        state.trash_item(scene);
        state.trash_item(note);
        (state, dir, scene, note)
    }

    fn row_ids(rows: Vec<BinderRow>) -> Vec<Id> {
        rows.into_iter().map(|row| row.id).collect()
    }

    #[test]
    fn each_trash_lists_its_own() {
        let (state, dir, scene, note) = trashed_scene_and_note("two-trashes");
        assert_eq!(row_ids(state.trash_rows(TrashSide::Book)), [scene]);
        assert_eq!(row_ids(state.trash_rows(TrashSide::Notes)), [note]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn emptying_the_book_trash_keeps_the_notes_trash() {
        let (mut state, dir, scene, note) = trashed_scene_and_note("empty-book-trash");
        let document = state.binder.get(note).unwrap().document_id.unwrap();
        state.choose_trash(TrashSide::Book);
        state.empty_trash();
        state.empty_trash();
        assert!(state.binder.get(scene).is_none());
        assert!(state.binder.is_in_trash(note));
        assert!(state.store.as_ref().unwrap().borrow().load_document(document).is_ok(), "the note's file stays");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn trashing_the_open_scene_shows_the_book_trash() {
        let (mut state, dir) = open_state("trash-shows-book");
        let scene = state.selected.unwrap();
        state.choose_trash(TrashSide::Notes);
        state.select_node(scene);
        state.trash_item(scene);
        assert_eq!(state.selected, state.binder.trash_root().map(|node| node.id));
        assert_eq!(state.trash_side, TrashSide::Book);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_item_trashed_from_the_list_leaves_the_open_scene_open() {
        let (mut state, dir) = open_state("trash-item");
        let open = state.selected.unwrap();
        state.add_node(NodeKind::Scene);
        let other = state.selected.unwrap();
        state.select_node(open);
        state.trash_item(other);
        assert!(state.binder.is_in_trash(other));
        assert_eq!(state.selected, Some(open));
        // Trashing what is open moves the selection with it.
        state.trash_item(open);
        assert!(state.binder.is_in_trash(open));
        assert_eq!(state.selected, state.binder.trash_root().map(|node| node.id));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_book_or_chapter_is_renamed_but_never_to_nothing() {
        let (mut state, dir) = open_state("rename");
        let book = state.binder.manuscript_books()[0].id;
        state.rename_item(book, "  The Glass Cartographer ");
        assert_eq!(state.binder.get(book).unwrap().title, "The Glass Cartographer");
        assert!(!state.has_unsaved());
        state.rename_item(book, "   ");
        assert_eq!(state.binder.get(book).unwrap().title, "The Glass Cartographer");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn each_mode_shows_only_the_panels_it_needs() {
        let with_binder: Vec<_> = WorkspaceMode::ALL.into_iter().filter(|mode| mode.shows_binder()).collect();
        assert_eq!(
            with_binder,
            [WorkspaceMode::Writing, WorkspaceMode::History]
        );
        let with_inspector: Vec<_> = WorkspaceMode::ALL.into_iter().filter(|mode| mode.shows_inspector()).collect();
        // Context shows the node chosen on the mind map and in the outline.
        assert_eq!(with_inspector, [WorkspaceMode::Writing, WorkspaceMode::MindMap, WorkspaceMode::Outliner]);
    }

    /// `None` is Context, or, for a note, which has no Context tab,
    /// "Nothing to review".
    #[test]
    fn the_side_shows_context_until_a_tab_is_chosen() {
        use ReviewTab::*;
        assert_eq!(ReviewTab::side_shown(None, &[Spelling], true), None);
        assert_eq!(ReviewTab::side_shown(Some(Spelling), &[Spelling], true), Some(Spelling));
        // The last unknown word fixed: its tab went away, and Context shows.
        assert_eq!(ReviewTab::side_shown(Some(Spelling), &[], true), None);
        // A note: the first tab left.
        assert_eq!(ReviewTab::side_shown(Some(Spelling), &[Navigate], false), Some(Navigate));
        assert_eq!(ReviewTab::side_shown(None, &[], false), None);
    }

    #[test]
    fn a_note_has_the_side_panel_and_a_folder_does_not() {
        let (mut state, dir) = open_state("note-side");
        state.add_in_notes(NodeKind::Folder);
        let note = state.add_in_notes(NodeKind::Note).unwrap();
        let folder = state.binder.get(note).unwrap().parent_id.unwrap();
        assert!(state.context_shown());
        assert!(!state.has_context_tab());
        state.select_node(folder);
        assert!(!state.context_shown());
        let notes = state.binder.notes_root().unwrap().id;
        state.select_node(notes);
        assert!(!state.context_shown());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A note in the trash keeps Context, where its Restore button is.
    #[test]
    fn a_trashed_note_keeps_context_to_be_restored() {
        let (mut state, dir) = open_state("trashed-note-context");
        let note = state.add_in_notes(NodeKind::Note).unwrap();
        state.trash_item(note);
        state.select_node(note);
        assert!(state.context_shown());
        assert!(state.has_context_tab());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_misspelled_word_brings_the_spelling_tab() {
        let (mut state, dir) = open_state("spelling-tab");
        assert!(state.has_context_tab());
        state.apply_editor_markdown("She did not recieve it.");
        assert!(state.review_tabs().contains(&(ReviewTab::Spelling, 1)), "{:?}", state.review_tabs());
        state.mode = WorkspaceMode::MindMap;
        assert!(state.review_tabs().is_empty(), "the review tabs are for the page");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_prose_font_is_a_setting_of_this_machine() {
        let (mut state, dir) = open_state("font");
        assert_eq!(state.prose_font(), ProseFont::Serif);
        state.set_prose_font(ProseFont::Sans);
        assert!(state.has_unsaved());
        state.save_all();
        let root = state.project_root().unwrap();
        let local = std::fs::read_to_string(root.join(".local").join("settings.json")).unwrap();
        let local: serde_json::Value = serde_json::from_str(&local).unwrap();
        assert_eq!(local["prose_font"], "sans");
        let shared = std::fs::read_to_string(root.join("project.json")).unwrap();
        assert!(!shared.contains("prose_font"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn review_marks_are_this_machines_and_the_filler_words_the_projects() {
        let (mut state, dir) = open_state("review");
        assert!(!state.review_marks(), "off until turned on");
        assert_eq!(state.filler_words()[0], "just");
        state.set_review_marks(true);
        let mut list = state.filler_words();
        list.retain(|word| word != "just");
        list.push("Shrugged".into());
        state.set_filler_words(&list.join("
"));
        assert!(state.has_unsaved());
        state.save_all();
        let root = state.project_root().unwrap();
        let local: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join(".local").join("settings.json")).unwrap()).unwrap();
        assert_eq!(local["review_marks"], true);
        let shared: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join("project.json")).unwrap()).unwrap();
        assert_eq!(shared["settings"]["review"]["added"][0], "shrugged");
        assert_eq!(shared["settings"]["review"]["removed"][0], "just");

        let mut again = StudioState::default();
        again.open_project_at(root);
        assert!(again.review_marks());
        assert!(!again.filler_words().contains(&"just".to_string()));
        assert_eq!(again.filler_words().last().map(String::as_str), Some("shrugged"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_command_list_is_one_box_at_a_time_and_escape_closes_it() {
        let mut state = StudioState::default();
        state.toggle_menu(FrameMenu::Project);
        state.toggle_quick_open();
        state.toggle_command_list();
        assert!(state.command_list && !state.quick_open && state.open_menu.is_none());
        state.toggle_quick_open();
        assert!(state.quick_open && !state.command_list, "Go to takes its place");
        state.toggle_command_list();
        assert!(state.close_popup());
        assert!(!state.command_list);
    }

    #[test]
    fn escape_closes_the_menu_and_then_the_overlay() {
        let mut state = StudioState::default();
        state.toggle_overlay(FoldedPanel::Binder);
        state.toggle_menu(FrameMenu::Project);
        state.toggle_menu(FrameMenu::Settings);
        state.show_shortcuts = true;
        assert_eq!(state.open_menu, Some(FrameMenu::Settings));
        assert!(state.close_popup());
        assert!(!state.show_shortcuts);
        assert_eq!(state.open_menu, Some(FrameMenu::Settings));
        assert!(state.close_popup());
        assert_eq!(state.overlay, Some(FoldedPanel::Binder));
        assert!(state.close_popup());
        assert!(!state.close_popup());
        // A second click on the same menu closes it.
        state.toggle_menu(FrameMenu::Goals);
        state.toggle_menu(FrameMenu::Goals);
        assert_eq!(state.open_menu, None);
    }

    #[test]
    fn the_binder_changed_outside_is_read_again_and_kept_versions_are_listed() {
        let (mut state, dir) = open_state("lists");
        let root = state.project_root().unwrap();
        state.update_node_title(state.selected.unwrap(), "Mine".into());
        state.set_daily_goal(700);
        state.save_all();
        // What the program wrote itself is not taken for a change outside.
        state.status.clear();
        state.check_files_on_disk();
        assert!(state.status.is_empty(), "{}", state.status);

        // Changed outside, nothing unsaved: the window shows the change.
        let binder = root.join("binder.json");
        let scene = state.selected.unwrap();
        let file = open_scene_file(&state);
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, text.replace("\ntitle: Mine\n", "\ntitle: From git\n")).unwrap();
        let listed = std::fs::read_to_string(&binder).unwrap();
        std::fs::write(&binder, listed.replace("\"kind\"", "\"x\":1,\"kind\"")).unwrap();
        state.check_files_on_disk();
        assert!(state.status.contains("read again"), "{}", state.status);
        assert_eq!(state.binder.get(scene).unwrap().title, "From git");
        assert_eq!(state.selected, Some(scene));

        // With something unsaved nothing is replaced.
        state.apply_editor_markdown("Typing, not saved.");
        let listed = std::fs::read_to_string(&binder).unwrap();
        std::fs::write(&binder, listed.replace("\"x\":1", "\"x\":2")).unwrap();
        state.check_files_on_disk();
        assert!(state.status.contains("changed outside"), "{}", state.status);
        assert_eq!(state.editor_text, "Typing, not saved.");

        // A scene changed outside and saved over is listed, and comes back.
        let outside = format!("{}\nOutside.\n", std::fs::read_to_string(&file).unwrap());
        std::fs::write(&file, &outside).unwrap();
        state.flush_editor();
        let kept = state.kept_files();
        let (item, mine) = kept.iter().find(|(item, _)| item.kept_as.starts_with("manuscript/")).unwrap();
        assert!(*mine);
        let earlier = Earlier::Kept(item.kept_as.clone());
        state.compare_with_revision(earlier.clone());
        assert!(state.snapshot_comparison().unwrap().is_ok());
        state.restore_revision(&earlier);
        assert!(state.editor_text.contains("Outside."), "{}", state.editor_text);
        let kept_as = item.kept_as.clone();
        state.request_kept_removal(kept_as.clone());
        assert!(root.join(&kept_as).exists());
        state.request_kept_removal(kept_as.clone());
        assert!(!root.join(&kept_as).exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_scene_changed_outside_is_read_again_unless_the_writer_is_typing() {
        let (mut state, dir) = open_state("outside");
        state.apply_editor_markdown("Written here.");
        state.flush_editor();
        let file = open_scene_file(&state);
        let scene = state.selected.unwrap();

        // Changed outside, nothing unsaved: the window shows the change.
        let text = std::fs::read_to_string(&file).unwrap().replace("Written here.", "Written in git.");
        std::fs::write(&file, text.replace("\ntitle: Scene 1\n", "\ntitle: Pulled\n")).unwrap();
        state.check_files_on_disk();
        assert_eq!(state.editor_text, "Written in git.");
        assert_eq!(state.binder.get(scene).unwrap().title, "Pulled");
        assert!(state.status.contains("read again"), "{}", state.status);

        // Changed outside while the writer has unsaved typing: nothing is
        // replaced, and the save keeps both.
        state.apply_editor_markdown("Typing, not saved.");
        let outside = std::fs::read_to_string(&file).unwrap().replace("Written in git.", "Changed again outside.");
        std::fs::write(&file, &outside).unwrap();
        state.check_files_on_disk();
        assert_eq!(state.editor_text, "Typing, not saved.");
        assert!(state.status.contains("changed outside"), "{}", state.status);
        state.flush_editor();
        assert!(std::fs::read_to_string(&file).unwrap().contains("Typing, not saved."));
        assert!(state.status.contains(".conflict-"), "{}", state.status);
        let kept = std::fs::read_dir(file.parent().unwrap())
            .unwrap()
            .flatten()
            .find(|entry| entry.file_name().to_string_lossy().contains(".conflict-"))
            .unwrap();
        assert_eq!(std::fs::read_to_string(kept.path()).unwrap(), outside);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn markdown_files_come_in_as_scenes_where_a_new_scene_would_go() {
        let (mut state, dir) = open_state("import");
        let chapter = state.binder.get(state.selected.unwrap()).unwrap().parent_id;
        let files = dir.join("incoming");
        std::fs::create_dir_all(&files).unwrap();
        let good = files.join("arrival.md");
        std::fs::write(&good, "---\nsynopsis: Land\ntags:\n- \"#harbor/night\"\n- Flashback\n---\n\nThe ship came in.\n").unwrap();
        let broken = files.join("broken.md");
        std::fs::write(&broken, "---\ntitle: never closed\n").unwrap();

        state.import_markdown_files(vec![good, broken]);
        let scene = state.binder.get(state.selected.unwrap()).unwrap().clone();
        assert_eq!((scene.title.as_str(), scene.parent_id), ("arrival", chapter));
        assert_eq!(state.editor_text, "The ship came in.");
        assert_eq!(scene.context, "Land", "another program's synopsis is its context");
        // Its tags are keywords, each with a color, and saved.
        assert_eq!(scene.keywords, ["harbor/night", "Flashback"]);
        assert!(!state.binder.keyword_color("flashback").is_empty());
        let saved = std::fs::read_to_string(state.project_root().unwrap().join("binder.json")).unwrap();
        assert!(saved.contains("harbor/night"), "{saved}");
        assert!(state.status.starts_with("Imported 1 scenes. Not imported: broken:"), "{}", state.status);

        let parent = dir.join("exports");
        std::fs::create_dir_all(&parent).unwrap();
        state.export_markdown_folder(parent.clone());
        // The two scenes. A new project's notes are two empty folders.
        assert!(state.status.starts_with("Exported 2 files"), "{}", state.status);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn problems_found_on_opening_are_reported_and_a_missing_scene_is_marked() {
        let (state, dir) = open_state("problems");
        let scene = state.selected.unwrap();
        let file = open_scene_file(&state);
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        drop(state);
        std::fs::remove_file(&file).unwrap();

        let mut state = StudioState::default();
        state.open_project_at(root);
        assert!(state.status.contains("needed attention"), "{}", state.status);
        assert_eq!(state.open_problems().len(), 1);
        assert!(state.is_missing(scene));
        state.select_node(scene);
        assert!(state.status.contains("not written over"), "{}", state.status);
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    fn git(dir: &std::path::Path, args: &[&str]) {
        let done = std::process::Command::new("git").current_dir(dir).args(args).output().unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    }

    #[test]
    fn the_window_syncs_reopens_and_marks_what_both_machines_changed() {
        let (mut state, dir) = open_state("sync");
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        let remote = dir.join("remote.git");
        git(&dir, &["init", "-q", "--bare", "--initial-branch=main", &remote.to_string_lossy()]);
        assert!(state.sync_status().is_none());
        state.sync_address = remote.to_string_lossy().into_owned();
        state.connect_sync();
        for (key, value) in [("user.name", "Test Writer"), ("user.email", "test@example.com")] {
            git(&root, &["config", key, value]);
        }
        state.apply_editor_markdown("One.\n\nTwo.\n\nThree.");
        let folder = state.begin_sync().unwrap();
        assert!(state.syncing && state.begin_sync().is_none());
        state.finish_sync(git::sync(&folder));
        assert!(!state.syncing);
        assert_eq!(state.status, "Synced: sent this machine's changes.");
        assert!(state.sync_status().is_some());

        // Another machine changes the same paragraph and sends it.
        let other = dir.join("other.homestead");
        git(&dir, &["clone", "-q", &remote.to_string_lossy(), &other.to_string_lossy()]);
        for (key, value) in [("user.name", "Other"), ("user.email", "other@example.com")] {
            git(&other, &["config", key, value]);
        }
        let scene = state.selected.unwrap();
        {
            let store = ProjectStore::open(&other).unwrap();
            store.save_document(&homestead_document::Document::from_plain_text(scene, "One.\nTwo, there.\nThree.")).unwrap();
        }
        git::sync(&other).unwrap();

        state.apply_editor_markdown("One.\n\nTwo, here.\n\nThree.");
        let folder = state.begin_sync().unwrap();
        state.finish_sync(git::sync(&folder));
        assert!(state.status.contains("History lists them"), "{}", state.status);
        assert_eq!(state.selected, Some(scene));
        assert_eq!(state.editor_text, "One.\nTwo, here.\nTwo, there.\nThree.");
        assert!(state.is_tracking());
        assert_eq!(state.tracked_changes().len(), 1);
        assert_eq!(state.sync_conflicts.len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_scene_can_be_compared_with_and_restored_from_an_earlier_sync() {
        let (mut state, dir) = open_state("revisions");
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        let remote = dir.join("remote.git");
        git(&dir, &["init", "-q", "--bare", "--initial-branch=main", &remote.to_string_lossy()]);
        state.sync_address = remote.to_string_lossy().into_owned();
        state.connect_sync();
        for (key, value) in [("user.name", "Test Writer"), ("user.email", "test@example.com")] {
            git(&root, &["config", key, value]);
        }
        for text in ["First draft.", "Second draft."] {
            state.apply_editor_markdown(text);
            let folder = state.begin_sync().unwrap();
            state.finish_sync(git::sync(&folder));
        }
        let revisions = state.scene_revisions();
        assert_eq!(revisions.len(), 2);
        assert!(revisions[0].message.contains("Scene 1"), "{revisions:?}");

        let older = revisions[1].commit.clone();
        state.compare_with_revision(Earlier::Sync(older.clone()));
        let comparison = state.snapshot_comparison().unwrap().unwrap();
        assert!(comparison.older.starts_with("Synced "), "{}", comparison.older);
        assert!(!comparison.diff.is_unchanged());

        state.restore_revision(&Earlier::Sync(older));
        assert_eq!(state.editor_text, "First draft.");
        state.undo();
        assert_eq!(state.editor_text, "Second draft.");
        state.restore_revision(&Earlier::Sync("not-a-commit".into()));
        assert!(state.status.contains("not a commit"), "{}", state.status);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn choosing_another_document_closes_the_comparison() {
        let (mut state, dir) = open_state("compare-select");
        state.apply_editor_markdown("First draft.");
        state.snapshot();
        let snapshot = state.snapshots_for_selected()[0].id;
        state.compare_snapshot(snapshot);
        assert!(state.snapshot_comparison().is_some());

        let current = state.selected.unwrap();
        state.select_node(current);
        assert_eq!(state.compare_snapshot, Some(snapshot));

        let other = state
            .binder
            .nodes
            .iter()
            .find(|node| node.id != current && node.kind == NodeKind::Chapter)
            .map(|node| node.id)
            .unwrap();
        state.select_node(other);
        assert!(state.compare_snapshot.is_none());
        assert!(state.snapshot_comparison().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Prose for the measurements: `words` words, in paragraphs of about
    /// 120, naming a note now and then.
    fn prose(words: usize, seed: usize, notes: &[String]) -> String {
        const WORDS: [&str; 16] = [
            "the", "tide", "came", "in", "over", "harbor", "stones", "and", "she", "watched", "lamp", "dark", "slowly",
            "keeper", "paraffin", "gull",
        ];
        let mut out = String::new();
        for at in 0..words {
            if at > 0 {
                out.push_str(if at % 120 == 0 { ".\n\n" } else { " " });
            }
            if at % 97 == 0 && !notes.is_empty() {
                out.push_str(&format!("[[{}]]", notes[(at + seed) % notes.len()]));
            } else {
                out.push_str(WORDS[(at * 7 + seed) % WORDS.len()]);
            }
        }
        out.push('.');
        out
    }

    fn timed<T>(what: &str, runs: u32, mut work: impl FnMut() -> T) {
        let mut slowest = std::time::Duration::ZERO;
        let start = std::time::Instant::now();
        for _ in 0..runs {
            let one = std::time::Instant::now();
            std::hint::black_box(work());
            slowest = slowest.max(one.elapsed());
        }
        let each = start.elapsed() / runs;
        println!("{what:<46} {:>9.2} ms each, slowest {:>9.2} ms ({runs} runs)", each.as_secs_f64() * 1e3, slowest.as_secs_f64() * 1e3);
    }

    /// How long the work behind opening, typing, and searching takes in a
    /// large book: 20 chapters of 10 scenes of 750 words (150,000 words),
    /// one scene of 10,000 words, and 60 notes. It prints the times and
    /// checks nothing, so it is ignored; run it with
    /// `cargo test --release -p homestead-ui measure_a_large_book -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn measure_a_large_book() {
        let (mut state, dir) = open_state("measure");
        let built = std::time::Instant::now();
        let notes: Vec<String> = (0..60).map(|at| format!("Note {at}")).collect();
        for (at, title) in notes.iter().enumerate() {
            let id = state.add_in_notes(NodeKind::Note).unwrap();
            state.rename_item(id, title);
            state.select_node(id);
            state.apply_editor_markdown(&prose(300, at, &notes));
            state.flush_editor();
        }
        let mut long = None;
        for chapter in 0..20 {
            state.add_node(NodeKind::Chapter);
            for scene in 0..10 {
                state.add_node(NodeKind::Scene);
                let words = if chapter == 10 && scene == 5 { 10_000 } else { 750 };
                state.apply_editor_markdown(&prose(words, chapter * 10 + scene, &notes));
                state.flush_editor();
                if words == 10_000 {
                    long = state.selected;
                }
            }
        }
        let long = long.unwrap();
        println!("built the book in {:.1} s", built.elapsed().as_secs_f64());
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        drop(state);

        timed("open the project", 3, || {
            let mut opened = StudioState::default();
            opened.open_project_at(root.clone());
            opened
        });

        let mut state = StudioState::default();
        state.open_project_at(root.clone());
        assert!(state.store.is_some(), "{}", state.status);
        state.select_node(long);
        assert!(state.session.is_some() && state.editor_text.len() > 50_000, "{}", state.status);
        let mut text = homestead_format::blocks_to_markdown(&state.session.as_ref().unwrap().document().blocks);
        let mut typed = 0;
        {
            let markdown = text.clone();
            timed("  read the Markdown into blocks", 50, || homestead_format::markdown_to_blocks(&markdown));
            let blocks = homestead_format::markdown_to_blocks(&format!("{markdown}a"));
            let mut session = state.session.clone().unwrap();
            timed("  apply the blocks to the session", 50, || session.apply_blocks(blocks.clone()));
            timed("  the session's plain text", 50, || session.plain_text());
            let plain = session.plain_text();
            timed("  the links in the text", 50, || homestead_storage::links_in(&plain));
        }
        timed("a keystroke in a 10,000-word scene", 200, || {
            typed += 1;
            text.push(if typed % 6 == 0 { ' ' } else { 'a' });
            state.apply_editor_markdown(&text);
        });
        state.flush_editor();
        let scenes: Vec<Id> = state.binder.nodes.iter().filter(|node| node.kind == NodeKind::Scene && node.id != long).map(|node| node.id).collect();
        for id in scenes {
            state.select_node(id);
            if state.editor_text.len() > 3_000 {
                break;
            }
        }
        assert!(state.editor_text.len() > 3_000 && state.editor_text.len() < 10_000);
        let mut text = homestead_format::blocks_to_markdown(&state.session.as_ref().unwrap().document().blocks);
        timed("a keystroke in a 750-word scene", 200, || {
            typed += 1;
            text.push(if typed % 6 == 0 { ' ' } else { 'a' });
            state.apply_editor_markdown(&text);
        });
        state.flush_editor();
        timed("save the open scene", 20, || {
            state.apply_editor_markdown(&format!("{text} b"));
            state.flush_editor();
        });
        timed("the library's rows", 200, || state.binder_rows());
        state.search = "paraffin keeper".into();
        timed("the library's rows while searching", 200, || state.binder_rows());
        state.search = "#nothing".into();
        timed("the library's rows with a keyword asked for", 200, || state.binder_rows());
        let _ = std::fs::remove_dir_all(dir);
    }
}
