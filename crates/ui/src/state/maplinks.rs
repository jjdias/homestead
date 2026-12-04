//! The links the mind map draws: which items on it link to which notes on
//! it. A link is a `[[link]]` in an item's text, or a note linked to the
//! item in its Context, as Linked here finds them, from the link index, so
//! no file is read.

use std::collections::{HashMap, HashSet};

use homestead_core::Id;
use homestead_project::NodeKind;

use super::StudioState;
use crate::mindmap::{map_links, MapLink};

impl StudioState {
    /// The links among `shown`, each pair once, as the map draws them. A
    /// note is found by its title or another name, in any case.
    pub fn links_among(&self, shown: &[Id]) -> Vec<MapLink> {
        let named: HashMap<String, Id> = shown
            .iter()
            .filter_map(|id| self.binder.get(*id))
            .filter(|node| node.kind == NodeKind::Note)
            .flat_map(|node| std::iter::once(&node.title).chain(node.aliases.iter()).map(move |name| (name.trim().to_lowercase(), node.id)))
            .collect();
        let mut pairs: Vec<(Id, Id)> = Vec::new();
        for &item in shown {
            for title in self.link_index.get(&item).into_iter().flatten() {
                if let Some(&note) = named.get(title.trim()) {
                    pairs.push((item, note));
                }
            }
            if let Some(node) = self.binder.get(item).filter(|node| node.kind == NodeKind::Note) {
                pairs.extend(node.links.iter().filter(|from| shown.contains(from)).map(|from| (*from, item)));
            }
        }
        map_links(&pairs)
    }

    /// The notes among `shown` with no link either way, in the whole
    /// project: none in their text to a note, none to them from another
    /// item's text, and none in their Context.
    pub fn unlinked_notes(&self, shown: &[Id]) -> Vec<Id> {
        let live = |id: Id| self.binder.get(id).is_some() && !self.binder.is_in_trash(id);
        let note = |id: Id| live(id) && self.binder.get(id).is_some_and(|node| node.kind == NodeKind::Note) && self.binder.is_in_notes(id);
        let named: HashMap<String, Id> = self
            .binder
            .nodes
            .iter()
            .filter(|node| note(node.id))
            .flat_map(|node| std::iter::once(&node.title).chain(node.aliases.iter()).map(move |name| (name.trim().to_lowercase(), node.id)))
            .collect();
        let mut linked: HashSet<Id> = HashSet::new();
        for (&item, titles) in &self.link_index {
            if !live(item) {
                continue;
            }
            for title in titles {
                if let Some(&to) = named.get(title.trim()).filter(|to| **to != item) {
                    linked.extend([item, to]);
                }
            }
        }
        for node in self.binder.nodes.iter().filter(|node| note(node.id)) {
            for &from in node.links.iter().filter(|from| **from != node.id && live(**from)) {
                linked.extend([node.id, from]);
            }
        }
        shown.iter().copied().filter(|id| note(*id) && !linked.contains(id)).collect()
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

    /// Notes link by their text, by another name, and by Context; two that
    /// link each way are one link; an item not on the map has none.
    #[test]
    fn the_map_finds_the_links_among_what_it_shows() {
        let (mut state, dir) = open_state("map-links");
        let scene = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara", "She knows [[Tobin]] and [[nobody]].");
        let tobin = add_note(&mut state, "Tobin", "He taught [[mara#Wants|her]].");
        state.add_alias(tobin, "Old Tobin");
        let quay = add_note(&mut state, "The Quay", "Where [[Old Tobin]] mends nets.");
        let gull = add_note(&mut state, "Gulls", "No links.");
        state.set_note_link(gull, quay, true);
        state.set_note_link(gull, scene, true);

        let links = state.links_among(&[mara, tobin, quay, gull]);
        assert_eq!(
            links,
            [
                MapLink { from: mara, to: tobin, both: true },
                MapLink { from: quay, to: tobin, both: false },
                MapLink { from: quay, to: gull, both: false },
            ]
        );
        assert!(state.links_among(&[mara, quay]).is_empty(), "only links between items on the map");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A note nothing links to, and that links to nothing, is unlinked; a
    /// link to it, from it, or in its Context is enough to be linked.
    #[test]
    fn a_note_nothing_links_to_is_found() {
        let (mut state, dir) = open_state("map-unlinked");
        let scene = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara", "She knows [[Tobin]] and [[nobody]].");
        let tobin = add_note(&mut state, "Tobin", "A fisher.");
        let gull = add_note(&mut state, "Gulls", "Birds, see [[Gulls]].");
        let quay = add_note(&mut state, "The Quay", "Stone.");
        let lone = add_note(&mut state, "Lone", "Nobody.");
        state.set_note_link(quay, scene, true);
        assert_eq!(state.unlinked_notes(&[scene, mara, tobin, gull, quay, lone]), [gull, lone], "a link to itself is none");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Laid out by its links, the map has what the trees hold, folded or
    /// not, but no folder or middle; the notes nothing links are in the
    /// bottom row, and a scene with no link is left out. It is worked out
    /// again when a link changes.
    #[test]
    fn the_map_can_be_laid_out_by_its_links() {
        let (mut state, dir) = open_state("map-graph");
        let scene = state.selected.unwrap();
        state.add_node(NodeKind::Scene);
        let quiet = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara", "She knows [[Tobin]].");
        let tobin = add_note(&mut state, "Tobin", "A fisher.");
        let lone = add_note(&mut state, "Lone", "Nobody.");
        state.select_node(scene);
        state.apply_editor_markdown("Mara waits. [[Mara]]");
        state.flush_editor();
        let notes = state.binder.notes_root().unwrap().id;
        let research = state.binder.children(Some(notes))[1].id;
        state.toggle_map_fold(research);
        state.show_on_map(true, true);
        state.change_map_show(|show| show.by_links = true);

        let (root, map) = state.current_map().unwrap();
        for id in [scene, mara, tobin, lone] {
            assert!(map.get(id).is_some(), "{id} is on it, folded or not");
        }
        for id in [quiet, research, notes, root] {
            assert!(map.get(id).is_none(), "{id} is not");
        }
        let (_, graph) = state.current_graph().unwrap();
        let lone_y = graph.map.get(lone).unwrap().y;
        assert!(lone_y > graph.loose_top.unwrap() && map.nodes.iter().filter(|node| node.id != lone).all(|node| node.y < lone_y));
        let links = state.map_links_drawn(&map);
        assert!(links.contains(&MapLink { from: scene, to: mara, both: false }) && links.contains(&MapLink { from: mara, to: tobin, both: false }));

        state.change_map_show(|show| show.book_links = false);
        assert!(state.current_map().unwrap().1.get(scene).is_none(), "the scene's link is not drawn, so the scene is left out");
        state.set_note_link(lone, tobin, true);
        assert!(state.current_graph().unwrap().1.loose_top.is_none(), "worked out again for the new link");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// With the book and the notes on one map, a scene's links to notes are
    /// among its links, by its text and by a note's Context; the book or the
    /// notes alone, and never neither.
    #[test]
    fn the_book_and_the_notes_share_one_map() {
        let (mut state, dir) = open_state("map-both");
        let scene = state.selected.unwrap();
        let mara = add_note(&mut state, "Mara", "A pilot.");
        let gull = add_note(&mut state, "Gulls", "Birds.");
        state.set_note_link(gull, scene, true);
        state.select_node(scene);
        state.apply_editor_markdown("Mara waits on the quay. [[Mara]]");
        state.flush_editor();

        state.show_on_map(true, true);
        let (root, map) = state.current_map().unwrap();
        assert_eq!(Some(root), state.map_root(), "the book's middle");
        let notes = state.binder.notes_root().unwrap().id;
        for id in [scene, mara, gull, notes] {
            assert!(map.get(id).is_some(), "{id} is on the map");
        }
        let shown: Vec<Id> = map.nodes.iter().map(|node| node.id).collect();
        let links = state.links_among(&shown);
        assert!(links.contains(&MapLink { from: scene, to: mara, both: false }), "{links:?}");
        assert!(links.contains(&MapLink { from: scene, to: gull, both: false }), "{links:?}");

        state.show_on_map(false, false);
        assert_eq!(state.current_map().unwrap().0, notes, "the notes alone");
        state.show_on_map(true, false);
        assert!(state.map_show().notes, "never neither");
        let _ = std::fs::remove_dir_all(dir);
    }
}
