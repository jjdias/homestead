//! The map laid out by its links instead of the binder: linked items pull
//! together and every item pushes the others away, for a fixed number of
//! rounds from binder order, so the same items and links always give the
//! same picture. Each group of linked items is laid out by itself and the
//! groups are packed side by side, the largest first; a last pass moves
//! apart any boxes that still overlap. The notes with no link sit in a row
//! along the bottom; anything else with none is left out.

use homestead_core::Id;

use super::{MapKind, MapLayout, MapLink, MapNode, Side, Step, NODE_HEIGHT, NODE_WIDTH};

/// The room kept between two boxes, and between groups.
const GAP: f64 = 24.0;
const GROUP_GAP: f64 = 96.0;
/// The length a link settles at, center to center.
const LINK_LENGTH: f64 = NODE_WIDTH + 72.0;
const ROUNDS: usize = 300;
/// How wide a row of groups, or of loose notes, may grow before the next
/// row starts, unless one group is wider.
const ROW_WIDTH: f64 = 2400.0;

/// An item that may go on the graph, in binder order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphItem {
    pub id: Id,
    /// A note: kept, in the bottom row, when nothing links it.
    pub note: bool,
}

/// The graph, and the top of the row of notes nothing links, when there
/// is one, for its label.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphLayout {
    pub map: MapLayout,
    pub loose_top: Option<f64>,
}

/// Lay out `items` by `links`; a link to something not among them counts
/// for nothing.
pub fn layout_graph(items: &[GraphItem], links: &[MapLink]) -> GraphLayout {
    let at = |id: Id| items.iter().position(|item| item.id == id);
    let mut edges: Vec<(usize, usize)> = Vec::new();
    for link in links {
        if let (Some(one), Some(other)) = (at(link.from), at(link.to)) {
            let pair = (one.min(other), one.max(other));
            if one != other && !edges.contains(&pair) {
                edges.push(pair);
            }
        }
    }
    let linked: Vec<bool> = (0..items.len()).map(|index| edges.iter().any(|(one, other)| *one == index || *other == index)).collect();

    let mut nodes: Vec<MapNode> = Vec::new();
    let (mut left, mut top, mut row_height) = (0.0_f64, 0.0_f64, 0.0_f64);
    for group in groups(items.len(), &edges, &linked) {
        let placed = settle(&group, &edges);
        let (width, height) = extent(&placed);
        if left > 0.0 && left + width > ROW_WIDTH {
            (left, top, row_height) = (0.0, top + row_height + GROUP_GAP, 0.0);
        }
        for (index, (x, y)) in group.iter().zip(placed) {
            nodes.push(node(items[*index].id, left + x, top + y));
        }
        left += width + GROUP_GAP;
        row_height = row_height.max(height);
    }

    let loose: Vec<Id> = items.iter().zip(&linked).filter(|(item, linked)| item.note && !**linked).map(|(item, _)| item.id).collect();
    let loose_top = (!loose.is_empty()).then_some(if nodes.is_empty() { 0.0 } else { top + row_height + GROUP_GAP });
    if let Some(row_top) = loose_top {
        let per_row = ((ROW_WIDTH / (NODE_WIDTH + GAP)).floor() as usize).max(1);
        for (index, id) in loose.into_iter().enumerate() {
            let (column, row) = (index % per_row, index / per_row);
            let x = column as f64 * (NODE_WIDTH + GAP) + NODE_WIDTH / 2.0;
            let y = row_top + row as f64 * (NODE_HEIGHT + GAP) + NODE_HEIGHT / 2.0;
            nodes.push(node(id, x, y));
        }
    }

    let mut map = MapLayout { nodes, ..MapLayout::default() };
    if !map.nodes.is_empty() {
        map.measure();
    }
    GraphLayout { map, loose_top }
}

fn node(id: Id, x: f64, y: f64) -> MapNode {
    MapNode { id, kind: MapKind::Binder, parent: None, depth: 0, side: Side::Middle, x, y, has_children: false, folded: false }
}

/// The linked items in groups that link among themselves, each in binder
/// order, the largest group first, then the one that starts first.
fn groups(count: usize, edges: &[(usize, usize)], linked: &[bool]) -> Vec<Vec<usize>> {
    let mut group_of: Vec<usize> = (0..count).collect();
    fn find(group_of: &mut [usize], index: usize) -> usize {
        let mut root = index;
        while group_of[root] != root {
            root = group_of[root];
        }
        group_of[index] = root;
        root
    }
    for &(one, other) in edges {
        let (one, other) = (find(&mut group_of, one), find(&mut group_of, other));
        if one != other {
            group_of[one.max(other)] = one.min(other);
        }
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut roots: Vec<usize> = Vec::new();
    for index in (0..count).filter(|index| linked[*index]) {
        let root = find(&mut group_of, index);
        match roots.iter().position(|known| *known == root) {
            Some(at) => groups[at].push(index),
            None => {
                roots.push(root);
                groups.push(vec![index]);
            }
        }
    }
    groups.sort_by(|one, other| other.len().cmp(&one.len()).then(one[0].cmp(&other[0])));
    groups
}

/// Where each item of a group settles, its boxes' top left at 0, 0.
fn settle(group: &[usize], edges: &[(usize, usize)]) -> Vec<(f64, f64)> {
    let count = group.len();
    let local: Vec<(usize, usize)> = edges
        .iter()
        .filter_map(|(one, other)| Some((group.iter().position(|index| index == one)?, group.iter().position(|index| index == other)?)))
        .collect();
    // From a circle in binder order, wide enough for its boxes.
    let radius = LINK_LENGTH * (count as f64).sqrt() / 2.0;
    let mut at: Vec<(f64, f64)> = (0..count)
        .map(|index| {
            let angle = std::f64::consts::TAU * index as f64 / count as f64;
            (radius * angle.cos(), radius * angle.sin())
        })
        .collect();
    let mut heat = LINK_LENGTH * (count as f64).sqrt().max(1.0);
    let cooling = heat / ROUNDS as f64;
    for _ in 0..ROUNDS {
        let mut moved = vec![(0.0_f64, 0.0_f64); count];
        for one in 0..count {
            for other in one + 1..count {
                let (dx, dy, distance) = apart(at[one], at[other], one, other);
                let push = LINK_LENGTH * LINK_LENGTH / distance;
                let (px, py) = (dx / distance * push, dy / distance * push);
                moved[one].0 += px;
                moved[one].1 += py;
                moved[other].0 -= px;
                moved[other].1 -= py;
            }
        }
        for &(one, other) in &local {
            let (dx, dy, distance) = apart(at[one], at[other], one, other);
            let pull = distance * distance / LINK_LENGTH;
            let (px, py) = (dx / distance * pull, dy / distance * pull);
            moved[one].0 -= px;
            moved[one].1 -= py;
            moved[other].0 += px;
            moved[other].1 += py;
        }
        for (place, (mx, my)) in at.iter_mut().zip(moved) {
            let length = (mx * mx + my * my).sqrt();
            if length > 0.0 {
                let step = length.min(heat);
                place.0 += mx / length * step;
                place.1 += my / length * step;
            }
        }
        heat = (heat - cooling).max(1.0);
    }
    unoverlap(&mut at);
    let (min_x, min_y) = at.iter().fold((f64::INFINITY, f64::INFINITY), |(x, y), place| (x.min(place.0), y.min(place.1)));
    at.into_iter().map(|(x, y)| (x - min_x + NODE_WIDTH / 2.0, y - min_y + NODE_HEIGHT / 2.0)).collect()
}

/// From `other` to `one`, and how far, never zero: two in one place are
/// set apart by their order.
fn apart(one: (f64, f64), other: (f64, f64), one_index: usize, other_index: usize) -> (f64, f64, f64) {
    let (mut dx, mut dy) = (one.0 - other.0, one.1 - other.1);
    if dx.abs() < 0.01 && dy.abs() < 0.01 {
        dx = if one_index < other_index { -0.1 } else { 0.1 };
        dy = 0.05;
    }
    (dx, dy, (dx * dx + dy * dy).sqrt())
}

/// Moves apart any two boxes closer than the gap, along the way they
/// overlap least, until none do.
fn unoverlap(at: &mut [(f64, f64)]) {
    let (width, height) = (NODE_WIDTH + GAP, NODE_HEIGHT + GAP);
    for _ in 0..500 {
        let mut clear = true;
        for one in 0..at.len() {
            for other in one + 1..at.len() {
                let (dx, dy, _) = apart(at[one], at[other], one, other);
                let (over_x, over_y) = (width - dx.abs(), height - dy.abs());
                if over_x <= 0.0 || over_y <= 0.0 {
                    continue;
                }
                clear = false;
                if over_x / width < over_y / height {
                    let half = over_x / 2.0 * dx.signum();
                    at[one].0 += half;
                    at[other].0 -= half;
                } else {
                    let half = over_y / 2.0 * dy.signum();
                    at[one].1 += half;
                    at[other].1 -= half;
                }
            }
        }
        if clear {
            break;
        }
    }
}

/// The node an arrow goes to from `from`: the nearest that way, a node
/// straight ahead counting nearer than one off to the side.
pub fn nearest(map: &MapLayout, from: Id, key: Step) -> Option<Id> {
    let start = map.get(from)?;
    map.nodes
        .iter()
        .filter(|node| node.id != from)
        .filter_map(|node| {
            let (dx, dy) = (node.x - start.x, node.y - start.y);
            let (ahead, aside) = match key {
                Step::Right => (dx, dy),
                Step::Left => (-dx, dy),
                Step::Down => (dy, dx),
                Step::Up => (-dy, dx),
            };
            (ahead > 0.0 && aside.abs() <= ahead * 2.0).then_some((ahead + 2.0 * aside.abs(), node.id))
        })
        .min_by(|one, other| one.0.total_cmp(&other.0))
        .map(|(_, id)| id)
}

/// The width and height of a group's boxes.
fn extent(placed: &[(f64, f64)]) -> (f64, f64) {
    let (x, y) = placed.iter().fold((0.0_f64, 0.0_f64), |(x, y), place| (x.max(place.0), y.max(place.1)));
    (x + NODE_WIDTH / 2.0, y + NODE_HEIGHT / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(notes: usize, others: usize) -> Vec<GraphItem> {
        (0..notes).map(|_| GraphItem { id: Id::new(), note: true }).chain((0..others).map(|_| GraphItem { id: Id::new(), note: false })).collect()
    }

    fn link(items: &[GraphItem], one: usize, other: usize) -> MapLink {
        MapLink { from: items[one].id, to: items[other].id, both: false }
    }

    fn center(graph: &GraphLayout, item: &GraphItem) -> (f64, f64) {
        let node = graph.map.get(item.id).unwrap();
        (node.x, node.y)
    }

    fn distance(one: (f64, f64), other: (f64, f64)) -> f64 {
        ((one.0 - other.0).powi(2) + (one.1 - other.1).powi(2)).sqrt()
    }

    fn overlap(one: &MapNode, other: &MapNode) -> bool {
        (one.x - other.x).abs() < NODE_WIDTH && (one.y - other.y).abs() < NODE_HEIGHT
    }

    fn no_overlaps(graph: &GraphLayout) {
        for (at, one) in graph.map.nodes.iter().enumerate() {
            for other in &graph.map.nodes[at + 1..] {
                assert!(!overlap(one, other), "{} and {} overlap", one.id, other.id);
            }
        }
    }

    /// Items that link sit nearer each other than items that do not, and
    /// a group's boxes never touch another group's.
    #[test]
    fn linked_items_sit_together_in_groups_apart() {
        let items = items(7, 0);
        // A triangle, and a chain of four.
        let links = [link(&items, 0, 1), link(&items, 1, 2), link(&items, 2, 0), link(&items, 3, 4), link(&items, 4, 5), link(&items, 5, 6)];
        let graph = layout_graph(&items, &links);
        assert_eq!(graph.map.nodes.len(), 7);
        let near = distance(center(&graph, &items[0]), center(&graph, &items[1]));
        let far = distance(center(&graph, &items[0]), center(&graph, &items[3]));
        assert!(near < far, "{near} < {far}");
        assert!(distance(center(&graph, &items[3]), center(&graph, &items[4])) < distance(center(&graph, &items[3]), center(&graph, &items[6])));
        let bounds = |group: &[usize]| {
            let nodes: Vec<&MapNode> = group.iter().map(|index| graph.map.get(items[*index].id).unwrap()).collect();
            let min_x = nodes.iter().map(|node| node.x).fold(f64::INFINITY, f64::min) - NODE_WIDTH / 2.0;
            let max_x = nodes.iter().map(|node| node.x).fold(f64::NEG_INFINITY, f64::max) + NODE_WIDTH / 2.0;
            let min_y = nodes.iter().map(|node| node.y).fold(f64::INFINITY, f64::min) - NODE_HEIGHT / 2.0;
            let max_y = nodes.iter().map(|node| node.y).fold(f64::NEG_INFINITY, f64::max) + NODE_HEIGHT / 2.0;
            (min_x, max_x, min_y, max_y)
        };
        let (chain, triangle) = (bounds(&[3, 4, 5, 6]), bounds(&[0, 1, 2]));
        assert!(chain.1 <= triangle.0 || triangle.1 <= chain.0 || chain.3 <= triangle.2 || triangle.3 <= chain.2, "the groups' boxes do not meet");
        assert!(graph.map.get(items[3].id).unwrap().x < graph.map.get(items[0].id).unwrap().x, "the larger group first");
        no_overlaps(&graph);
    }

    /// The notes nothing links sit in a row under everything else, in
    /// order; anything else nothing links is left out.
    #[test]
    fn loose_notes_sit_in_the_bottom_row() {
        let items = items(4, 2);
        let links = [link(&items, 0, 4), link(&items, 4, 1)];
        let graph = layout_graph(&items, &links);
        assert!(graph.map.get(items[5].id).is_none(), "a scene nothing links is not on it");
        let top = graph.loose_top.unwrap();
        let (loose, linked) = ([&items[2], &items[3]], [&items[0], &items[1], &items[4]]);
        for item in linked {
            assert!(graph.map.get(item.id).unwrap().y + NODE_HEIGHT / 2.0 < top, "linked above the row");
        }
        let (first, second) = (center(&graph, loose[0]), center(&graph, loose[1]));
        assert!(first.1 > top && first.1 == second.1 && first.0 < second.0, "one row, in order");
        no_overlaps(&graph);

        let alone = layout_graph(&items[2..4], &[]);
        assert_eq!((alone.loose_top, alone.map.nodes.len()), (Some(0.0), 2), "only loose notes");
        let none = layout_graph(&[], &[]);
        assert!(none.map.nodes.is_empty() && none.loose_top.is_none());
    }

    /// The arrows go to the nearest node that way, and nowhere when there
    /// is none.
    #[test]
    fn the_arrows_go_to_the_nearest_node_that_way() {
        let [middle, right, far_right, below, up_left] = [Id::new(), Id::new(), Id::new(), Id::new(), Id::new()];
        let map = MapLayout {
            nodes: vec![node(middle, 0.0, 0.0), node(right, 300.0, 40.0), node(far_right, 700.0, 0.0), node(below, 20.0, 200.0), node(up_left, -400.0, -100.0)],
            ..MapLayout::default()
        };
        assert_eq!(nearest(&map, middle, Step::Right), Some(right));
        assert_eq!(nearest(&map, right, Step::Right), Some(far_right));
        assert_eq!(nearest(&map, middle, Step::Down), Some(below));
        assert_eq!(nearest(&map, middle, Step::Left), Some(up_left));
        assert_eq!(nearest(&map, up_left, Step::Up), None);
        assert_eq!(nearest(&map, Id::new(), Step::Up), None, "not on the map");
    }

    /// The same items and links give the same layout, and a crowd around
    /// one note, with links that go both ways and links to what is not on
    /// it, still has no box over another.
    #[test]
    fn the_layout_is_the_same_each_time_and_never_crowded() {
        let items = items(16, 4);
        let mut links: Vec<MapLink> = (1..16).map(|index| link(&items, index, 0)).collect();
        links.push(link(&items, 0, 1));
        links.extend([link(&items, 16, 17), link(&items, 17, 18), link(&items, 18, 16), link(&items, 19, 19)]);
        links.push(MapLink { from: items[2].id, to: Id::new(), both: false });
        let graph = layout_graph(&items, &links);
        assert_eq!(graph, layout_graph(&items, &links));
        assert_eq!(graph.map.nodes.len(), 19, "a link to itself is none");
        assert!(graph.loose_top.is_none());
        no_overlaps(&graph);
    }
}
