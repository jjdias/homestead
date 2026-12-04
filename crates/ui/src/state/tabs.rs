//! Tabs on the main page: the texts opened, in a row, each kept as it was
//! left when another is shown.
//!
//! The text shown is the main page's session, as before. Each other tab's
//! session is kept aside (`parked`), saved, with its undo history, and is
//! swapped back in when its tab is shown again. A kept session is always
//! saved: anything else that writes its file lets it go, and the tab reads
//! the file again when it is shown.

use homestead_core::Id;
use homestead_project::OpenPages;

use super::{SidePage, StudioState};

impl StudioState {
    /// The tabs to show, in order, with each item's title: those whose item
    /// is still in the binder and out of the trash.
    pub fn open_tabs(&self) -> Vec<(Id, String)> {
        self.tabs
            .iter()
            .filter_map(|id| self.binder.get(*id).filter(|node| node.deleted_at.is_none() && !self.binder.is_in_trash(node.id)))
            .map(|node| (node.id, node.title.clone()))
            .collect()
    }

    /// Keep the text shown aside, as its tab left it, before another is
    /// shown. Only a saved text with a tab is kept.
    pub(crate) fn park_open_page(&mut self) {
        let Some(id) = self.selected.filter(|id| self.tabs.contains(id)) else {
            return;
        };
        if self.session.as_ref().is_none_or(|session| session.is_dirty()) {
            return;
        }
        self.parked.retain(|page| page.node != Some(id));
        self.parked.push(SidePage { node: Some(id), session: self.session.take(), text: self.editor_text.clone(), ..SidePage::default() });
    }

    /// The session kept for `id`'s tab, taken out to be shown again.
    pub(crate) fn take_parked(&mut self, id: Id) -> Option<SidePage> {
        let at = self.parked.iter().position(|page| page.node == Some(id))?;
        Some(self.parked.remove(at))
    }

    /// Let go of the session kept for a text whose file was written from
    /// elsewhere; its tab reads the file again.
    pub(crate) fn forget_parked_document(&mut self, document: Id) {
        self.parked.retain(|page| page.session.as_ref().is_none_or(|session| session.document_id() != document));
    }

    /// Give a newly shown item a tab, after the tab of the one shown before.
    pub(crate) fn add_tab(&mut self, id: Id, after: Option<Id>) {
        if self.tabs.contains(&id) {
            return;
        }
        match after.and_then(|before| self.tabs.iter().position(|tab| *tab == before)) {
            Some(at) => self.tabs.insert(at + 1, id),
            None => self.tabs.push(id),
        }
    }

    /// Close a tab, its text saved. Closing the one shown shows the tab to
    /// its right, or else to its left, or nothing when it was the last.
    pub fn close_tab(&mut self, id: Id) {
        if !self.tabs.contains(&id) {
            return;
        }
        if self.selected == Some(id) {
            let shown: Vec<Id> = self.open_tabs().into_iter().map(|(tab, _)| tab).collect();
            let at = shown.iter().position(|tab| *tab == id);
            let next = at.and_then(|at| shown.get(at + 1).or_else(|| at.checked_sub(1).and_then(|before| shown.get(before)))).copied();
            self.flush_editor();
            if self.session.as_ref().is_some_and(|session| session.is_dirty()) {
                // The save failed and said so; the text stays open.
                return;
            }
            self.tabs.retain(|tab| *tab != id);
            match next {
                Some(next) => self.select_node(next),
                None => self.show_nothing(),
            }
        } else {
            self.tabs.retain(|tab| *tab != id);
        }
        self.parked.retain(|page| page.node != Some(id));
    }

    /// The tabs and the page beside as they are now, to be kept with the
    /// project's other panel choices on this computer.
    pub(crate) fn note_open_pages(&mut self) {
        let tabs: Vec<Id> = self.open_tabs().into_iter().map(|(id, _)| id).collect();
        let pages = OpenPages {
            shown: self.selected.filter(|id| tabs.contains(id)),
            tabs,
            beside: self.side_node(),
            beside_file: self.side_file().map(|file| (file.path.clone(), file.name.clone())),
        };
        if let Some(meta) = self.meta.as_mut() {
            meta.settings.open_pages = pages;
        }
    }

    /// As a project opens: its tabs, the one shown, and the page beside, as
    /// they were left on this computer; those gone since are left out, and
    /// with none to show, a scene of the book is shown. A project opened
    /// again, with tabs already, keeps them.
    pub(crate) fn open_saved_pages(&mut self) {
        let saved = self.meta.as_ref().map(|meta| meta.settings.open_pages.clone()).unwrap_or_default();
        let usable = |state: &Self, id: &Id| {
            state.binder.get(*id).is_some_and(|node| node.document_id.is_some() && node.deleted_at.is_none() && !state.binder.is_in_trash(node.id))
        };
        if self.tabs.is_empty() {
            self.tabs = saved.tabs.iter().copied().filter(|id| usable(self, id)).collect();
        }
        let shown = saved.shown.filter(|id| self.tabs.contains(id)).or_else(|| self.opening_scene());
        if let Some(id) = shown {
            self.select_node(id);
        }
        if let Some(id) = saved.beside.filter(|id| usable(self, id)) {
            self.open_beside(id);
        } else if let Some((path, name)) = saved.beside_file {
            let there = self.store.as_ref().is_some_and(|store| store.borrow().root.join(&path).is_file());
            if there && homestead_document::project_path(&path).is_some() {
                self.show_file_beside(path, &name);
            }
        }
    }

    /// No text shown: the last tab was closed.
    fn show_nothing(&mut self) {
        self.selected = None;
        self.session = None;
        self.editor_text.clear();
        self.editor_epoch = self.editor_epoch.saturating_add(1);
        self.named_here.clear();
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

    fn titles(state: &StudioState) -> Vec<String> {
        state.open_tabs().into_iter().map(|(_, title)| title).collect()
    }

    /// Each item opened gets a tab after the one shown; going back to a tab
    /// finds its text as it was left, its undo history too.
    #[test]
    fn a_tab_keeps_its_text_and_its_undo() {
        let (mut state, dir) = open_state("tabs-keep");
        let scene = state.selected.unwrap();
        let scene_title = state.binder.get(scene).unwrap().title.clone();
        let mara = add_note(&mut state, "Mara", "A pilot.");
        let tobin = add_note(&mut state, "Tobin", "Mends nets.");
        assert_eq!(titles(&state), [scene_title.as_str(), "Mara", "Tobin"]);
        state.select_node(mara);
        state.apply_editor_markdown("A pilot, thirty-four.");
        state.select_node(tobin);
        assert!(state.parked.iter().any(|page| page.node == Some(mara)), "Mara is kept aside, saved");
        state.select_node(scene);
        let another = add_note(&mut state, "Gullhaven", "A town.");
        assert_eq!(titles(&state), [scene_title.as_str(), "Gullhaven", "Mara", "Tobin"], "after the tab shown");
        state.select_node(mara);
        assert_eq!(state.editor_markdown(), "A pilot, thirty-four.");
        state.undo();
        assert_eq!(state.editor_markdown(), "A pilot.", "its undo history came back with it");
        state.select_node(another);
        assert_eq!(state.tabs.len(), 4, "a tab is not opened twice");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Closing the tab shown shows the one to its right, or else to its
    /// left; closing the last shows nothing. A text is saved as it closes.
    #[test]
    fn closing_a_tab_shows_its_neighbour() {
        let (mut state, dir) = open_state("tabs-close");
        let scene = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara", "A pilot.");
        let tobin = add_note(&mut state, "Tobin", "Mends nets.");
        state.select_node(mara);
        state.apply_editor_markdown("A pilot, at the wheel.");
        state.close_tab(mara);
        assert_eq!(state.selected, Some(tobin), "the tab to its right");
        let store = state.store.clone().unwrap();
        let saved = store.borrow().load_document(state.binder.get(mara).unwrap().document_id.unwrap()).unwrap();
        assert_eq!(saved.to_plain_text().trim(), "A pilot, at the wheel.");
        state.close_tab(tobin);
        assert_eq!(state.selected, Some(scene), "the last tab: the one to its left");
        state.close_tab(scene);
        assert!(state.selected.is_none() && state.session.is_none() && state.open_tabs().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The tabs, the one shown, and the page beside are kept with the
    /// project on this computer, and come back as it opens; a tab whose item
    /// went to the trash meanwhile does not.
    #[test]
    fn the_open_pages_come_back_with_the_project() {
        let (mut state, dir) = open_state("tabs-kept");
        let scene = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara", "A pilot.");
        let tobin = add_note(&mut state, "Tobin", "Mends nets.");
        let gull = add_note(&mut state, "Gullhaven", "A town.");
        state.select_node(mara);
        state.open_beside(tobin);
        state.save_all();
        let root = state.project_root().unwrap();

        let mut again = StudioState::default();
        again.open_project_at(root.clone());
        assert_eq!(again.open_tabs().into_iter().map(|(id, _)| id).collect::<Vec<_>>(), [scene, mara, gull]);
        assert_eq!(again.selected, Some(mara), "the tab shown");
        assert_eq!(again.side_node(), Some(tobin), "and the page beside");

        again.trash_item(gull);
        again.save_all();
        let mut third = StudioState::default();
        third.open_project_at(root);
        assert!(!third.tabs.contains(&gull));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A rename's links reach a tab not shown: it reads its file again. A
    /// trashed item's tab goes; a tab opened beside moves there.
    #[test]
    fn a_tab_not_shown_follows_renames_trash_and_the_page_beside() {
        let (mut state, dir) = open_state("tabs-follow");
        let scene = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara", "A pilot.");
        let tobin = add_note(&mut state, "Tobin", "Taught [[Mara]] the tides.");
        let gull = add_note(&mut state, "Gullhaven", "A town.");
        state.select_node(scene);
        state.rename_item(mara, "Mara Venn");
        state.select_node(tobin);
        assert_eq!(state.editor_markdown(), "Taught [[Mara Venn]] the tides.");

        state.select_node(scene);
        state.trash_item(gull);
        assert!(!state.open_tabs().iter().any(|(id, _)| *id == gull));

        state.open_beside(tobin);
        assert_eq!(state.side_node(), Some(tobin));
        assert!(!state.tabs.contains(&tobin), "open in one place only");
        state.select_node(tobin);
        assert!(state.side.is_none() && state.tabs.contains(&tobin), "and back to a tab");
        let _ = std::fs::remove_dir_all(dir);
    }
}
