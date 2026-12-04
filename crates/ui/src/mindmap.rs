//! Where each node of the mind map goes. The book is in the middle; its
//! parts, chapters, and scenes branch out to the right and the left, in
//! binder order: the first half of its top-level items to the right, top to
//! bottom, the rest to the left. Each branch takes the height of what it
//! holds, so no two nodes overlap. A folded node's branch is not laid out.
//!
//! With the notes beside the book, the book's branches all go to the right
//! and the notes' to the left, the two middles side by side.
//!
//! Ideas sit in a row under the book. A node the writer dragged somewhere
//! keeps that place,
//! and a binder node takes its branch along; everything else stays laid out
//! around it.
//!
//! Plain arithmetic on the binder, so it is tested here; the map pane only
//! draws what this returns.

use homestead_core::Id;
use homestead_project::{BinderTree, NodeKind};

pub mod graph;

/// A node's size and the room between nodes, in map units (pixels at
/// a zoom of 1).
pub const NODE_WIDTH: f64 = 184.0;
pub const NODE_HEIGHT: f64 = 46.0;
const ROW_GAP: f64 = 12.0;
/// From one depth's centers to the next.
const COLUMN: f64 = 236.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Middle,
    Right,
    Left,
}

/// What a node of the map is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapKind {
    /// A book, part, chapter, folder, or scene.
    Binder,
    /// An idea, which is not in the book.
    Idea,
}

/// A tree to lay out: what is directly under a node, and what each node is.
pub struct Tree<'a> {
    pub under: &'a dyn Fn(Id) -> Vec<Id>,
    pub kind_of: &'a dyn Fn(Id) -> MapKind,
}

/// A node besides the binder's, an idea, and the node it is drawn joined
/// to: what it hangs from.
#[derive(Clone, Debug, PartialEq)]
pub struct Extra {
    pub id: Id,
    pub kind: MapKind,
    pub joined: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MapNode {
    pub id: Id,
    pub kind: MapKind,
    pub parent: Option<Id>,
    pub depth: usize,
    pub side: Side,
    /// The center of the node.
    pub x: f64,
    pub y: f64,
    pub has_children: bool,
    pub folded: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapLayout {
    /// The middle first, then each branch in binder order, parents before
    /// their children.
    pub nodes: Vec<MapNode>,
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
}

impl MapLayout {
    pub fn get(&self, id: Id) -> Option<&MapNode> {
        self.nodes.iter().find(|node| node.id == id)
    }

    pub fn width(&self) -> f64 {
        self.max_x - self.min_x
    }

    pub fn height(&self) -> f64 {
        self.max_y - self.min_y
    }
}

/// What the map shows under an item: its books, parts, chapters, folders,
/// scenes, and notes, outside the trash, in binder order.
pub fn branches(binder: &BinderTree, id: Id) -> Vec<Id> {
    binder
        .children(Some(id))
        .into_iter()
        .filter(|node| {
            matches!(node.kind, NodeKind::Book | NodeKind::Part | NodeKind::Chapter | NodeKind::Folder | NodeKind::Scene | NodeKind::Note)
        })
        .filter(|node| !binder.is_in_trash(node.id))
        .map(|node| node.id)
        .collect()
}

/// The map of everything under `root` in the binder, with the nodes in
/// `folded` closed.
pub fn layout(binder: &BinderTree, root: Id, folded: &[Id]) -> MapLayout {
    if binder.get(root).is_none() {
        return MapLayout::default();
    }
    let under = |id: Id| branches(binder, id);
    let kind_of = |_: Id| MapKind::Binder;
    layout_tree(&Tree { under: &under, kind_of: &kind_of }, root, folded)
}

/// Any tree laid out as the book is: `root` in the middle, the first half
/// of what is under it to the right, the rest to the left.
pub fn layout_tree(tree: &Tree<'_>, root: Id, folded: &[Id]) -> MapLayout {
    layout_tree_toward(tree, root, folded, None)
}

/// A tree laid out with `root` in the middle and its branches to both
/// sides, or all to one `side`.
fn layout_tree_toward(tree: &Tree<'_>, root: Id, folded: &[Id], side: Option<Side>) -> MapLayout {
    let mut map = MapLayout::default();
    let top = (tree.under)(root);
    let right_count = match side {
        None => top.len().div_ceil(2),
        Some(Side::Left) => 0,
        Some(_) => top.len(),
    };
    let (right, left) = top.split_at(right_count);
    map.nodes.push(MapNode {
        id: root,
        kind: (tree.kind_of)(root),
        parent: None,
        depth: 0,
        side: Side::Middle,
        x: 0.0,
        y: 0.0,
        has_children: !top.is_empty(),
        folded: false,
    });
    for (side, ids) in [(Side::Right, right), (Side::Left, left)] {
        let total = stack_height(tree, ids, folded, 1);
        let mut top_edge = -total / 2.0;
        for id in ids {
            let height = branch_height(tree, *id, folded, 1);
            place(tree, &mut map, *id, root, 1, side, top_edge, folded);
            top_edge += height + ROW_GAP;
        }
    }
    map.measure();
    map
}

/// Nodes the writer placed by hand go where they were put (`placed`, by
/// id, as centers), each taking its branch along, unless a node in it was
/// placed too.
pub fn place_by_hand(map: &mut MapLayout, placed: &[(Id, f64, f64)]) {
    let placed_ids: Vec<Id> = placed.iter().map(|(id, _, _)| *id).collect();
    for (id, x, y) in placed {
        let Some(node) = map.get(*id) else {
            continue;
        };
        let (dx, dy) = (x - node.x, y - node.y);
        let mut moving = vec![*id];
        let mut at = 0;
        while at < moving.len() && moving.len() < 100_000 {
            let parent = moving[at];
            moving.extend(
                map.nodes
                    .iter()
                    .filter(|child| child.parent == Some(parent) && !placed_ids.contains(&child.id))
                    .map(|child| child.id),
            );
            at += 1;
        }
        for node in map.nodes.iter_mut().filter(|node| moving.contains(&node.id)) {
            node.x += dx;
            node.y += dy;
        }
    }
    map.measure();
}

/// Two trees of the binder on one map: `root`'s branches to the right of
/// it and `beside`'s to the left, the two middles side by side.
pub fn layout_pair(binder: &BinderTree, root: Id, beside: Id, folded: &[Id]) -> MapLayout {
    if binder.get(root).is_none() || binder.get(beside).is_none() {
        return MapLayout::default();
    }
    let under = |id: Id| branches(binder, id);
    let kind_of = |_: Id| MapKind::Binder;
    let tree = Tree { under: &under, kind_of: &kind_of };
    let half = NODE_WIDTH / 2.0 + ROW_GAP * 2.0;
    let mut map = layout_tree_toward(&tree, root, folded, Some(Side::Right));
    let other = layout_tree_toward(&tree, beside, folded, Some(Side::Left));
    for node in &mut map.nodes {
        node.x += half;
    }
    map.nodes.extend(other.nodes.into_iter().map(|mut node| {
        node.x -= half;
        node
    }));
    map.measure();
    map
}

/// The binder's map with ideas added, and the nodes the writer
/// placed by hand where they were put (`placed`, by id, as centers);
/// `beside`'s tree to the left of `root`'s when there is one.
pub fn layout_all_beside(binder: &BinderTree, root: Id, beside: Option<Id>, folded: &[Id], extras: &[Extra], placed: &[(Id, f64, f64)]) -> MapLayout {
    let mut map = match beside {
        Some(beside) => layout_pair(binder, root, beside, folded),
        None => layout(binder, root, folded),
    };
    if map.nodes.is_empty() {
        return map;
    }
    // Ideas in a row under the tree, centered.
    let row: Vec<&Extra> = extras.iter().filter(|extra| extra.kind == MapKind::Idea).collect();
    let step = NODE_WIDTH + ROW_GAP * 2.0;
    let first = -(row.len().saturating_sub(1) as f64) * step / 2.0;
    let y = map.max_y + NODE_HEIGHT * 1.5;
    for (at, extra) in row.into_iter().enumerate() {
        map.nodes.push(MapNode {
            id: extra.id,
            kind: MapKind::Idea,
            parent: None,
            depth: 0,
            side: Side::Middle,
            x: first + at as f64 * step,
            y,
            has_children: false,
            folded: false,
        });
    }
    place_by_hand(&mut map, placed);
    map
}

impl MapLayout {
    fn measure(&mut self) {
        let half = (NODE_WIDTH / 2.0, NODE_HEIGHT / 2.0);
        self.min_x = self.nodes.iter().map(|node| node.x - half.0).fold(f64::INFINITY, f64::min);
        self.max_x = self.nodes.iter().map(|node| node.x + half.0).fold(f64::NEG_INFINITY, f64::max);
        self.min_y = self.nodes.iter().map(|node| node.y - half.1).fold(f64::INFINITY, f64::min);
        self.max_y = self.nodes.iter().map(|node| node.y + half.1).fold(f64::NEG_INFINITY, f64::max);
    }
}

fn is_folded(folded: &[Id], id: Id) -> bool {
    folded.contains(&id)
}

/// The height a branch takes: its node, or what it holds stacked, whichever
/// is taller.
fn branch_height(tree: &Tree<'_>, id: Id, folded: &[Id], depth: usize) -> f64 {
    let held = (tree.under)(id);
    if held.is_empty() || is_folded(folded, id) || depth > 64 {
        return NODE_HEIGHT;
    }
    stack_height(tree, &held, folded, depth + 1).max(NODE_HEIGHT)
}

fn stack_height(tree: &Tree<'_>, ids: &[Id], folded: &[Id], depth: usize) -> f64 {
    let heights: f64 = ids.iter().map(|id| branch_height(tree, *id, folded, depth)).sum();
    heights + ROW_GAP * ids.len().saturating_sub(1) as f64
}

#[allow(clippy::too_many_arguments)]
fn place(tree: &Tree<'_>, map: &mut MapLayout, id: Id, parent: Id, depth: usize, side: Side, top_edge: f64, folded: &[Id]) {
    let held = (tree.under)(id);
    let closed = is_folded(folded, id);
    let height = branch_height(tree, id, folded, depth);
    let sign = if side == Side::Left { -1.0 } else { 1.0 };
    map.nodes.push(MapNode {
        id,
        kind: (tree.kind_of)(id),
        parent: Some(parent),
        depth,
        side,
        x: sign * COLUMN * depth as f64,
        y: top_edge + height / 2.0,
        has_children: !held.is_empty(),
        folded: closed && !held.is_empty(),
    });
    if closed || depth > 64 {
        return;
    }
    let mut child_top = top_edge + (height - stack_height(tree, &held, folded, depth + 1)) / 2.0;
    for child in held {
        let child_height = branch_height(tree, child, folded, depth + 1);
        place(tree, map, child, id, depth + 1, side, child_top, folded);
        child_top += child_height + ROW_GAP;
    }
}

/// A link drawn on the map: an item's `[[link]]` to a note, or a note
/// linked to it in its Context. `both` when the note links back, drawn as
/// one line with a head at each end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapLink {
    pub from: Id,
    pub to: Id,
    pub both: bool,
}

/// The links between items, `(from, to)`, as the map draws them: each pair
/// once, in the order first found, one item never linked to itself, and a
/// pair that links each way as one link with `both`.
pub fn map_links(pairs: &[(Id, Id)]) -> Vec<MapLink> {
    let mut links: Vec<MapLink> = Vec::new();
    for &(from, to) in pairs {
        if from == to || links.iter().any(|link| link.from == from && link.to == to) {
            continue;
        }
        match links.iter_mut().find(|link| link.from == to && link.to == from) {
            Some(back) => back.both = true,
            None => links.push(MapLink { from, to, both: false }),
        }
    }
    links
}

/// Room between a link's end and its node, for its head.
const LINK_GAP: f64 = 4.0;

/// The items within `depth` links of `from`, either way, `from` first,
/// then each step's in the order the links come.
pub fn linked_within(links: &[MapLink], from: Id, depth: u8) -> Vec<Id> {
    let mut near = vec![from];
    let mut edge = vec![from];
    for _ in 0..depth {
        let mut next: Vec<Id> = Vec::new();
        for link in links {
            for (one, other) in [(link.from, link.to), (link.to, link.from)] {
                if edge.contains(&one) && !near.contains(&other) && !next.contains(&other) {
                    next.push(other);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        near.extend(&next);
        edge = next;
    }
    near
}

/// A link's line: a curve from one node to the other, bent to one side so
/// it is not taken for a branch, starting and ending at the edges of the two
/// nodes, where its heads show. Empty for a node not on the map.
pub fn link_path(map: &MapLayout, from: Id, to: Id) -> String {
    let (Some(one), Some(other)) = (map.get(from), map.get(to)) else {
        return String::new();
    };
    let (dx, dy) = (other.x - one.x, other.y - one.y);
    let length = (dx * dx + dy * dy).sqrt();
    if length < 1.0 {
        return String::new();
    }
    let bend = 0.18 * length;
    let control = ((one.x + other.x) / 2.0 - dy / length * bend, (one.y + other.y) / 2.0 + dx / length * bend);
    // Where the line from a node's center toward the bend leaves the node.
    let edge = |node: &MapNode| -> (f64, f64) {
        let (vx, vy) = (control.0 - node.x, control.1 - node.y);
        let half_width = NODE_WIDTH / 2.0 + LINK_GAP;
        let half_height = NODE_HEIGHT / 2.0 + LINK_GAP;
        let scale = (half_width / vx.abs().max(1e-9)).min(half_height / vy.abs().max(1e-9)).min(1.0);
        (node.x + vx * scale, node.y + vy * scale)
    };
    let (start, end) = (edge(one), edge(other));
    format!("M{:.1} {:.1} Q{:.1} {:.1} {:.1} {:.1}", start.0, start.1, control.0, control.1, end.0, end.1)
}

/// A key that moves the chosen node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
    /// Toward the screen's left: out of a right-side branch, deeper into a
    /// left-side one.
    Left,
    Right,
}

/// The node an arrow key moves to from `from`: up and down among the nodes
/// with the same parent on the same side; left and right toward the middle
/// or away from it, as the branch runs.
pub fn step(map: &MapLayout, from: Id, key: Step) -> Option<Id> {
    let node = map.get(from)?;
    let outward = match (node.side, key) {
        (Side::Right, Step::Right) | (Side::Left, Step::Left) => Some(true),
        (Side::Right, Step::Left) | (Side::Left, Step::Right) => Some(false),
        (Side::Middle, Step::Right) => {
            return map.nodes.iter().find(|child| child.parent == Some(from) && child.side == Side::Right).map(|n| n.id);
        }
        (Side::Middle, Step::Left) => {
            return map.nodes.iter().find(|child| child.parent == Some(from) && child.side == Side::Left).map(|n| n.id);
        }
        _ => None,
    };
    match outward {
        Some(true) => map.nodes.iter().find(|child| child.parent == Some(from)).map(|child| child.id),
        Some(false) => node.parent,
        None => {
            let mut siblings: Vec<&MapNode> =
                map.nodes.iter().filter(|other| other.parent == node.parent && other.side == node.side).collect();
            siblings.sort_by(|one, other| one.y.total_cmp(&other.y));
            let at = siblings.iter().position(|other| other.id == from)?;
            let next = if key == Step::Up { at.checked_sub(1)? } else { at + 1 };
            siblings.get(next).map(|other| other.id)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use homestead_project::BinderNode;

    /// Each pair of linked items is one link, and two items that link each
    /// way are one link with a head at each end.
    #[test]
    fn links_are_one_line_for_each_pair() {
        let [a, b, c] = [Id::new(), Id::new(), Id::new()];
        let links = map_links(&[(a, b), (a, b), (b, a), (a, c), (c, c)]);
        assert_eq!(links, [MapLink { from: a, to: b, both: true }, MapLink { from: a, to: c, both: false }]);
    }

    /// A link's line is a curve that starts and ends just outside its two
    /// nodes, bent to one side of the straight line between them.
    #[test]
    fn a_link_runs_from_edge_to_edge_and_bends() {
        let node = |x: f64, y: f64| MapNode { id: Id::new(), kind: MapKind::Binder, parent: None, depth: 1, side: Side::Right, x, y, has_children: false, folded: false };
        let (one, other) = (node(0.0, 0.0), node(400.0, 0.0));
        let map = MapLayout { nodes: vec![one.clone(), other.clone()], ..MapLayout::default() };
        let path = link_path(&map, one.id, other.id);
        let numbers: Vec<f64> = path.split(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-')).filter(|part| !part.is_empty()).map(|part| part.parse().unwrap()).collect();
        let [sx, sy, cx, cy, ex, ey] = numbers[..] else { panic!("{path}") };
        // Just outside a node's box: past one of its edges, by no more than the gap.
        let at_edge = |x: f64, y: f64| {
            let (x, y) = (x.abs(), y.abs());
            (x > NODE_WIDTH / 2.0 || y > NODE_HEIGHT / 2.0) && x <= NODE_WIDTH / 2.0 + 4.1 && y <= NODE_HEIGHT / 2.0 + 4.1
        };
        assert!(at_edge(sx, sy), "starts at the first node's edge: {path}");
        assert!(at_edge(ex - 400.0, ey), "ends at the other's: {path}");
        assert!((cx - 200.0).abs() < 0.1 && cy.abs() > 40.0, "bent off the straight line: {path}");
        assert_eq!(link_path(&map, one.id, Id::new()), "", "a node not on the map");
    }

    /// A book with three chapters; the first holds two scenes, the second
    /// one, the third none. A scene in the trash is left off.
    fn book() -> (BinderTree, Id, [Id; 3], [Id; 3]) {
        let draft = BinderNode::new(NodeKind::DraftRoot, "Manuscript", None, 0);
        let trash = BinderNode::new(NodeKind::TrashRoot, "Trash", None, 2);
        let book = BinderNode::new(NodeKind::Book, "Tide", Some(draft.id), 0);
        let one = BinderNode::new(NodeKind::Chapter, "One", Some(book.id), 0);
        let two = BinderNode::new(NodeKind::Chapter, "Two", Some(book.id), 1);
        let three = BinderNode::new(NodeKind::Chapter, "Three", Some(book.id), 2);
        let a = BinderNode::new(NodeKind::Scene, "A", Some(one.id), 0);
        let b = BinderNode::new(NodeKind::Scene, "B", Some(one.id), 1);
        let c = BinderNode::new(NodeKind::Scene, "C", Some(two.id), 0);
        let gone = BinderNode::new(NodeKind::Scene, "Gone", Some(trash.id), 0);
        let ids = (book.id, [one.id, two.id, three.id], [a.id, b.id, c.id]);
        let tree = BinderTree::new(vec![draft, trash, book, one, two, three, a, b, c, gone]);
        (tree, ids.0, ids.1, ids.2)
    }

    /// With the notes beside the book, the book's branches go to the right
    /// of it and the notes' to the left of Notes, and nothing overlaps.
    #[test]
    fn the_notes_go_to_the_left_of_the_book() {
        let (tree, book, chapters, scenes) = book();
        let mut nodes = tree.nodes.clone();
        let notes = BinderNode::new(NodeKind::NotesRoot, "Notes", None, 1);
        let folder = BinderNode::new(NodeKind::Folder, "Research", Some(notes.id), 0);
        let mara = BinderNode::new(NodeKind::Note, "Mara", Some(folder.id), 0);
        let tobin = BinderNode::new(NodeKind::Note, "Tobin", Some(notes.id), 1);
        let (notes_id, under_notes) = (notes.id, [folder.id, mara.id, tobin.id]);
        nodes.extend([notes, folder, mara, tobin]);
        let tree = BinderTree::new(nodes);
        let map = layout_pair(&tree, book, notes_id, &[]);
        let (book_node, notes_node) = (map.get(book).unwrap(), map.get(notes_id).unwrap());
        assert!(book_node.x > 0.0 && notes_node.x < 0.0 && book_node.y == notes_node.y, "the middles side by side");
        assert!(book_node.x - notes_node.x >= NODE_WIDTH, "apart");
        for id in chapters.iter().chain(&scenes) {
            assert!(map.get(*id).unwrap().x > book_node.x, "the book's branches to the right");
        }
        for id in under_notes {
            assert!(map.get(id).unwrap().x < notes_node.x, "the notes' to the left");
        }
        for (at, one) in map.nodes.iter().enumerate() {
            assert!(map.nodes[at + 1..].iter().all(|other| !overlaps(one, other)), "{} overlaps", one.id);
        }
    }

    /// An item's links reach one, two, or three steps out, either way.
    #[test]
    fn an_item_reaches_as_far_as_its_links_go() {
        let [a, b, c, d, lone] = [Id::new(), Id::new(), Id::new(), Id::new(), Id::new()];
        let links = [
            MapLink { from: a, to: b, both: false },
            MapLink { from: c, to: b, both: false },
            MapLink { from: c, to: d, both: true },
        ];
        assert_eq!(linked_within(&links, a, 1), [a, b]);
        assert_eq!(linked_within(&links, a, 2), [a, b, c], "against the link's way too");
        assert_eq!(linked_within(&links, a, 3), [a, b, c, d]);
        assert_eq!(linked_within(&links, b, 1), [b, a, c]);
        assert_eq!(linked_within(&links, lone, 3), [lone], "nothing links to it");
    }

    fn overlaps(one: &MapNode, other: &MapNode) -> bool {
        (one.x - other.x).abs() < NODE_WIDTH && (one.y - other.y).abs() < NODE_HEIGHT + ROW_GAP / 2.0
    }

    #[test]
    fn every_node_is_placed_in_binder_order_and_none_overlap() {
        let (tree, book, chapters, scenes) = book();
        let map = layout(&tree, book, &[]);
        let ids: Vec<Id> = map.nodes.iter().map(|node| node.id).collect();
        assert_eq!(ids, [book, chapters[0], scenes[0], scenes[1], chapters[1], scenes[2], chapters[2]]);
        let side = |id: Id| map.get(id).unwrap().side;
        assert_eq!((side(chapters[0]), side(chapters[1]), side(chapters[2])), (Side::Right, Side::Right, Side::Left));
        assert!(map.get(scenes[0]).unwrap().x > map.get(chapters[0]).unwrap().x, "a branch runs outward");
        assert!(map.get(chapters[2]).unwrap().x < 0.0, "the left side runs left");
        assert!(map.get(scenes[0]).unwrap().y < map.get(scenes[1]).unwrap().y, "siblings top to bottom");
        assert!(map.get(scenes[1]).unwrap().y < map.get(scenes[2]).unwrap().y, "and branch after branch");
        for (at, one) in map.nodes.iter().enumerate() {
            for other in &map.nodes[at + 1..] {
                assert!(!overlaps(one, other), "{:?} and {:?} overlap", one.id, other.id);
            }
        }
        assert!(map.width() > 0.0 && map.height() >= NODE_HEIGHT);
    }

    #[test]
    fn a_folded_branch_keeps_its_node_and_hides_what_it_holds() {
        let (tree, book, chapters, scenes) = book();
        let map = layout(&tree, book, &[chapters[0]]);
        let one = map.get(chapters[0]).unwrap();
        assert!(one.folded && one.has_children);
        assert!(map.get(scenes[0]).is_none() && map.get(scenes[2]).is_some());
        assert!(!map.get(chapters[2]).unwrap().has_children);
        assert!(layout(&tree, Id::new(), &[]).nodes.is_empty());
    }

    #[test]
    fn ideas_go_under_the_tree_and_placed_nodes_where_put() {
        let (tree, book, chapters, scenes) = book();
        let idea = Id::new();
        let extras = [Extra { id: idea, kind: MapKind::Idea, joined: vec![scenes[0]] }];
        let plain = layout(&tree, book, &[]);
        let map = layout_all_beside(&tree, book, None, &[], &extras, &[]);
        assert!(map.get(idea).unwrap().y > plain.max_y, "an idea under the tree");
        assert_eq!(map.get(idea).unwrap().kind, MapKind::Idea);

        // Chapter One placed by hand takes its scenes along; its scene B,
        // placed too, stays where it was put.
        let one = map.get(chapters[0]).unwrap().clone();
        let a = map.get(scenes[0]).unwrap().clone();
        let placed = [(chapters[0], one.x + 100.0, one.y - 50.0), (scenes[1], 900.0, 900.0), (idea, -5.0, 7.0)];
        let moved = layout_all_beside(&tree, book, None, &[], &extras, &placed);
        assert_eq!((moved.get(chapters[0]).unwrap().x, moved.get(chapters[0]).unwrap().y), (one.x + 100.0, one.y - 50.0));
        assert_eq!((moved.get(scenes[0]).unwrap().x, moved.get(scenes[0]).unwrap().y), (a.x + 100.0, a.y - 50.0));
        assert_eq!((moved.get(scenes[1]).unwrap().x, moved.get(scenes[1]).unwrap().y), (900.0, 900.0));
        assert_eq!((moved.get(idea).unwrap().x, moved.get(idea).unwrap().y), (-5.0, 7.0));
        assert_eq!(moved.get(chapters[1]).unwrap().x, map.get(chapters[1]).unwrap().x, "the others stay");
        assert!(moved.max_x >= 900.0 + NODE_WIDTH / 2.0, "the bounds take it in");
    }

    /// Any tree lays out as the book does: a middle, two branches, and one
    /// nested two deep.
    #[test]
    fn any_tree_lays_out_as_the_book_does() {
        let (middle, places, people, country, city) = (Id::new(), Id::new(), Id::new(), Id::new(), Id::new());
        let under = move |id: Id| -> Vec<Id> {
            if id == middle {
                vec![places, people]
            } else if id == places {
                vec![country]
            } else if id == country {
                vec![city]
            } else {
                Vec::new()
            }
        };
        let kind_of = move |id: Id| if id == city { MapKind::Idea } else { MapKind::Binder };
        let map = layout_tree(&Tree { under: &under, kind_of: &kind_of }, middle, &[]);
        let ids: Vec<Id> = map.nodes.iter().map(|node| node.id).collect();
        assert_eq!(ids, [middle, places, country, city, people]);
        assert_eq!((map.get(city).unwrap().depth, map.get(city).unwrap().kind), (3, MapKind::Idea));
        assert_eq!(map.get(people).unwrap().side, Side::Left);
        let mut moved = map.clone();
        place_by_hand(&mut moved, &[(country, 0.0, 400.0)]);
        assert_eq!(moved.get(city).unwrap().y - moved.get(country).unwrap().y, map.get(city).unwrap().y - map.get(country).unwrap().y, "its branch goes along");
    }

    #[test]
    fn arrow_keys_move_along_a_branch_and_between_siblings() {
        let (tree, book, chapters, scenes) = book();
        let map = layout(&tree, book, &[]);
        assert_eq!(step(&map, book, Step::Right), Some(chapters[0]));
        assert_eq!(step(&map, book, Step::Left), Some(chapters[2]));
        assert_eq!(step(&map, chapters[0], Step::Right), Some(scenes[0]), "outward on the right");
        assert_eq!(step(&map, scenes[0], Step::Left), Some(chapters[0]), "back toward the middle");
        assert_eq!(step(&map, scenes[0], Step::Down), Some(scenes[1]));
        assert_eq!(step(&map, scenes[1], Step::Down), None, "the last of its siblings");
        assert_eq!(step(&map, chapters[0], Step::Down), Some(chapters[1]));
        assert_eq!(step(&map, chapters[2], Step::Right), Some(book), "on the left, right goes inward");
        assert_eq!(step(&map, book, Step::Up), None);
    }
}
