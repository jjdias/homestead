//! A second page beside the first: a note, or another scene, open while the
//! main page keeps its own. It has its own editor session and saves on its
//! own, as the main page does.
//!
//! What the main page does to its text (an edit, a save and all that follows
//! it, a rename's links) the side page does through the same code: its
//! session, item, text, and redraw count are swapped in for the main page's
//! for that one call, and back after. The main page's stay in `side` while
//! they are out, so a call made in between (a rename that reaches the other
//! page) finds the other page there, and swaps it in the same way.

use homestead_core::Id;
use homestead_project::NodeKind;

use super::{markdown_of, EditorSession, StudioState};

/// A file of the project shown on the page beside: where it is in the
/// project folder, and the words of the link that opened it.
#[derive(Clone, Debug, PartialEq)]
pub struct SideFile {
    pub path: String,
    pub name: String,
}

/// The page beside the main one, or, while it is swapped in, the main page.
#[derive(Clone, Default)]
pub struct SidePage {
    /// A file shown in place of a text: a picture, or a PDF.
    pub file: Option<SideFile>,
    pub node: Option<Id>,
    pub session: Option<EditorSession>,
    pub text: String,
    pub epoch: u64,
    /// The heading it was opened at, from a link to it, for the page to
    /// show when it is mounted.
    pub heading: Option<String>,
}

impl StudioState {
    /// Swap the side page in for the main one, run `act`, and swap back.
    /// `None` when there is no side page.
    pub(crate) fn with_side<R>(&mut self, act: impl FnOnce(&mut Self) -> R) -> Option<R> {
        let mut page = self.side.take()?;
        // A file shown beside has no text to work on.
        if page.session.is_none() {
            self.side = Some(page);
            return None;
        }
        self.swap_page(&mut page);
        self.side = Some(page);
        let out = act(self);
        let mut page = self.side.take().expect("the swapped-out page stays while swapped");
        self.swap_page(&mut page);
        self.side = Some(page);
        Some(out)
    }

    fn swap_page(&mut self, page: &mut SidePage) {
        std::mem::swap(&mut self.session, &mut page.session);
        std::mem::swap(&mut self.selected, &mut page.node);
        std::mem::swap(&mut self.editor_text, &mut page.text);
        std::mem::swap(&mut self.editor_epoch, &mut page.epoch);
    }

    /// The item open on the side page.
    pub fn side_node(&self) -> Option<Id> {
        self.side.as_ref().and_then(|page| page.node)
    }

    /// The file shown on the page beside, when it shows one.
    pub fn side_file(&self) -> Option<&SideFile> {
        self.side.as_ref().and_then(|page| page.file.as_ref())
    }

    /// A link to a file of the project, clicked on the main page or the page
    /// beside: the file opens beside, as it is. `src` is the link's address,
    /// relative to the file of the item it is in, as every link is.
    pub fn open_file_beside(&mut self, src: &str, name: &str, from_side: bool) {
        let folder = if from_side { self.side_item_folder() } else { self.open_item_folder() };
        let Some(path) = homestead_document::picture_file(src, &folder) else {
            self.status = "Only a file in the project opens beside the page.".into();
            return;
        };
        let Some(root) = self.store.as_ref().map(|store| store.borrow().root.clone()) else {
            return;
        };
        if !root.join(&path).is_file() {
            self.status = format!("No file at {path}.");
            return;
        }
        self.show_file_beside(path, name);
    }

    /// Show a file of the project, by its path in the project folder, on
    /// the page beside, saving the text it had.
    pub(crate) fn show_file_beside(&mut self, path: String, name: &str) {
        self.flush_side();
        let epoch = self.side.as_ref().map_or(0, |page| page.epoch.saturating_add(1));
        let name = if name.trim().is_empty() { path.rsplit('/').next().unwrap_or(&path).to_string() } else { name.trim().to_string() };
        self.side = Some(SidePage { file: Some(SideFile { path, name }), epoch, ..SidePage::default() });
    }

    /// The side page's text as its page shows it.
    pub fn side_markdown(&self) -> String {
        self.side.as_ref().and_then(|page| page.session.as_ref()).map(markdown_of).unwrap_or_default()
    }

    /// Open an item with text on the side page, saving what it had. The
    /// item open on the main page stays there, and is not opened twice.
    pub fn open_beside(&mut self, id: Id) {
        let Some(node) = self.binder.get(id).filter(|node| node.deleted_at.is_none()) else {
            return;
        };
        let title = node.title.clone();
        let Some(document_id) = node.document_id.filter(|_| matches!(node.kind, NodeKind::Scene | NodeKind::Note)) else {
            self.status = format!("“{title}” has no text to open beside.");
            return;
        };
        if self.selected == Some(id) {
            self.status = format!("“{title}” is open on the main page.");
            return;
        }
        if self.side_node() == Some(id) {
            return;
        }
        let Some(store) = self.store.clone() else {
            return;
        };
        self.flush_side();
        // Open in one place only: its tab moves here.
        self.tabs.retain(|tab| *tab != id);
        self.parked.retain(|page| page.node != Some(id));
        let loaded = store.borrow().load_or_create_document(document_id);
        match loaded {
            Ok(document) => {
                let session = EditorSession::new(document);
                let epoch = self.side.as_ref().map_or(0, |page| page.epoch.saturating_add(1));
                self.side = Some(SidePage { node: Some(id), text: session.plain_text(), session: Some(session), epoch, heading: None, file: None });
            }
            Err(err) => self.status = format!("Could not load “{title}”: {err}"),
        }
    }

    /// A link clicked on the side page: its note opens there, at its
    /// heading when it names one.
    pub fn open_note_beside(&mut self, target: &str) {
        let (title, heading) = homestead_format::split_heading(target);
        match self.note_titled(&title) {
            Some(id) if self.selected == Some(id) => self.open_note_titled(target),
            Some(id) => {
                self.open_beside(id);
                if let Some(page) = self.side.as_mut().filter(|page| page.node == Some(id)) {
                    page.heading = heading;
                }
            }
            None => self.status = format!("No note is called “{}”. Make one under Notes, or check the spelling.", title.trim()),
        }
    }

    /// Take what the side page holds as its item's text.
    pub fn apply_side_markdown(&mut self, text: &str) {
        self.with_side(|state| state.apply_editor_markdown(text));
    }

    /// Save the side page's text, as the main page's is saved.
    pub fn flush_side(&mut self) {
        if self.side.as_ref().and_then(|page| page.session.as_ref()).is_some_and(|session| session.is_dirty()) {
            self.with_side(|state| state.flush_editor());
            // Saving looked at the side page's item for the main page's lists.
            self.refresh_named_here();
        }
    }

    /// Close the side page, its text saved.
    pub fn close_side(&mut self) {
        self.flush_side();
        self.side = None;
    }

    /// Close the side page when its item has gone to the trash.
    pub(crate) fn close_side_if_trashed(&mut self) {
        if self.side_node().is_some_and(|id| self.binder.get(id).is_none_or(|node| node.deleted_at.is_some() || self.binder.is_in_trash(id))) {
            self.side = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn open_state(tag: &str) -> (StudioState, PathBuf) {
        let dir = std::env::temp_dir().join(format!("ws-ui-{tag}-{}", Id::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut state = StudioState::default();
        state.create_project_in(dir.clone());
        assert!(state.session.is_some(), "{}", state.status);
        (state, dir)
    }

    fn add_note(state: &mut StudioState, title: &str, text: &str) -> Id {
        let notes = state.binder.notes_root().unwrap().id;
        let research = state.binder.children(Some(notes))[1].id;
        let note = state.new_note_from_template(research, "research.md").unwrap();
        state.rename_item(note, title);
        state.apply_editor_markdown(text);
        state.flush_editor();
        note
    }

    /// A note opens beside the scene and saves on its own; each page keeps
    /// its own text, and the side page's save counts as the main page's
    /// does (its links, its start).
    #[test]
    fn a_note_opens_beside_the_scene_and_saves_on_its_own() {
        let (mut state, dir) = open_state("side-page");
        let scene = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara", "A pilot.");
        state.select_node(scene);
        state.apply_editor_markdown("The ferry came in.");
        state.open_beside(mara);
        assert_eq!(state.side_node(), Some(mara));
        assert_eq!(state.selected, Some(scene), "the scene stays open");
        assert_eq!(state.side_markdown(), "A pilot.");

        state.apply_side_markdown("A pilot. Knows [[Tobin]].");
        assert_eq!(state.editor_markdown(), "The ferry came in.", "the main page keeps its text");
        state.flush_side();
        assert!(state.session.as_ref().unwrap().is_dirty(), "the main page is not saved with it");
        state.flush_editor();
        let store = state.store.clone().unwrap();
        let note_document = state.binder.get(mara).unwrap().document_id.unwrap();
        let saved = store.borrow().load_document(note_document).unwrap();
        assert_eq!(saved.to_plain_text().trim(), "A pilot. Knows [[Tobin]].");
        assert!(state.openings.get(&mara).is_some_and(|start| start.contains("Knows")), "its start is kept, as a save of the main page's");

        state.open_beside(scene);
        assert_eq!(state.side_node(), Some(mara), "the main page's item is not opened twice");
        state.close_side();
        assert!(state.side.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A link clicked on the side page opens there, at its heading; opening
    /// the side page's item on the main page closes the side page, its text
    /// saved.
    #[test]
    fn a_link_on_the_side_page_opens_there() {
        let (mut state, dir) = open_state("side-links");
        let scene = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara", "A pilot.\n\n## Wants\n\nThe sea.");
        let tobin = add_note(&mut state, "Tobin", "Mends nets.");
        state.select_node(scene);
        state.open_beside(tobin);
        state.open_note_beside("mara#Wants");
        assert_eq!(state.side_node(), Some(mara));
        assert_eq!(state.side.as_ref().unwrap().heading.as_deref(), Some("Wants"));
        assert_eq!(state.selected, Some(scene));

        state.apply_side_markdown("A pilot, and more.\n\n## Wants\n\nThe sea.");
        state.select_node(mara);
        assert!(state.side.is_none(), "the same text is not open twice");
        assert!(state.editor_markdown().starts_with("A pilot, and more."), "the side page's text was saved first");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Renaming a note changes the links on the side page in the page,
    /// and saving the side page later keeps the change.
    #[test]
    fn a_rename_reaches_the_side_page() {
        let (mut state, dir) = open_state("side-rename");
        let scene = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara", "A pilot.");
        let tobin = add_note(&mut state, "Tobin", "Taught [[Mara]] the tides.");
        state.select_node(scene);
        state.open_beside(tobin);
        state.apply_side_markdown("Taught [[Mara]] the tides, and the knots.");
        let epoch = state.side.as_ref().unwrap().epoch;
        state.rename_item(mara, "Mara Venn");
        assert_eq!(state.side_markdown(), "Taught [[Mara Venn]] the tides, and the knots.");
        assert!(state.side.as_ref().unwrap().epoch > epoch, "the side page is told to show it");
        state.flush_side();
        let store = state.store.clone().unwrap();
        let saved = store.borrow().load_document(state.binder.get(tobin).unwrap().document_id.unwrap()).unwrap();
        assert_eq!(saved.to_plain_text().trim(), "Taught [[Mara Venn]] the tides, and the knots.");
        assert_eq!(state.selected, Some(scene));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A link to a file of the project opens it beside, by its path from
    /// the file of the item the link is in; nothing outside the project,
    /// and nothing that is not there.
    #[test]
    fn a_linked_file_opens_beside() {
        let (mut state, dir) = open_state("side-file");
        let scene = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara", "A pilot.");
        let root = state.store.as_ref().unwrap().borrow().root.clone();
        std::fs::create_dir_all(root.join("attachments")).unwrap();
        std::fs::write(root.join("attachments").join("log.pdf"), b"%PDF-1.7").unwrap();
        state.select_node(scene);
        state.open_beside(mara);
        state.apply_side_markdown("A pilot. [The log](../attachments/log.pdf)");
        state.open_file_beside("../attachments/log.pdf", "The log", true);
        assert_eq!(state.side_file(), Some(&SideFile { path: "attachments/log.pdf".into(), name: "The log".into() }));
        assert!(state.side_node().is_none());
        let store = state.store.clone().unwrap();
        let saved = store.borrow().load_document(state.binder.get(mara).unwrap().document_id.unwrap()).unwrap();
        assert!(saved.to_plain_text().contains("The log"), "the text it was in was saved first");
        state.apply_side_markdown("nothing happens to a file");
        state.flush_side();

        state.open_file_beside("../../outside.pdf", "", false);
        assert!(state.status.contains("Only a file in the project"), "{}", state.status);
        state.open_file_beside("../attachments/gone.pdf", "", false);
        assert!(state.status.contains("No file at attachments/gone.pdf"), "{}", state.status);
        assert_eq!(state.side_file().map(|file| file.path.as_str()), Some("attachments/log.pdf"), "what was beside stays");
        state.open_beside(mara);
        assert!(state.side_file().is_none() && state.side_node() == Some(mara));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Trashing the side page's item closes it.
    #[test]
    fn trashing_the_side_page_item_closes_it() {
        let (mut state, dir) = open_state("side-trash");
        let scene = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara", "A pilot.");
        state.select_node(scene);
        state.open_beside(mara);
        state.trash_item(mara);
        assert!(state.side.is_none());
        assert_eq!(state.selected, Some(scene));
        let _ = std::fs::remove_dir_all(dir);
    }
}
