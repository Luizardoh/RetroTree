//! Pixel-aligned squarified treemap. Geometry has no SDL dependency.
use crate::filesystem::index::{Index, NONE, NodeId};
use crate::storage::EntryKind;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}
impl Rect {
    pub fn area(self) -> u64 {
        u64::from(self.w) * u64::from(self.h)
    }
    pub fn inset(self, n: u32) -> Self {
        let d = n.min(self.w / 2).min(self.h / 2);
        Self {
            x: self.x + d as i32,
            y: self.y + d as i32,
            w: self.w - 2 * d,
            h: self.h - 2 * d,
        }
    }
    pub fn contains(self, r: Self) -> bool {
        r.x >= self.x
            && r.y >= self.y
            && i64::from(r.x) + i64::from(r.w) <= i64::from(self.x) + i64::from(self.w)
            && i64::from(r.y) + i64::from(r.h) <= i64::from(self.y) + i64::from(self.h)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Node(NodeId),
    Other(Vec<NodeId>),
    Empty(Vec<NodeId>),
}
#[derive(Clone, Debug)]
pub struct Block {
    pub target: Target,
    pub rect: Rect,
    pub level: u8,
    pub color_root: NodeId,
    pub parent: Option<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZeroMetric {
    Logical,
    Physical,
    Difference,
}
#[derive(Clone, Copy, Debug)]
pub struct ViewOptions {
    pub expanded: bool,
    pub show_empty: bool,
    pub zero_metric: ZeroMetric,
}
#[derive(Clone, Copy, Debug)]
struct Item {
    id: NodeId,
    weight: u64,
}
#[derive(Clone, Debug)]
struct Cell {
    target: Target,
    weight: u128,
}

fn worst(sum: f64, min: f64, max: f64, side: f64) -> f64 {
    if sum <= 0.0 || min <= 0.0 || side <= 0.0 {
        return f64::INFINITY;
    }
    (side * side * max / (sum * sum)).max(sum * sum / (side * side * min))
}
fn rounded(part: u128, total: u128, span: u32) -> u32 {
    (part * u128::from(span) + total / 2)
        .checked_div(total)
        .unwrap_or(0)
        .min(u128::from(span)) as u32
}
fn tile(cells: &[Cell], bounds: Rect) -> Vec<(Target, Rect)> {
    let mut out = Vec::with_capacity(cells.len());
    let mut r = bounds;
    let mut remaining: u128 = cells.iter().map(|c| c.weight).sum();
    let mut i = 0;
    while i < cells.len() && r.area() > 0 && remaining > 0 {
        let vertical = r.w >= r.h;
        let side = f64::from(if vertical { r.h } else { r.w });
        let scale = r.area() as f64 / remaining as f64;
        let mut end = i + 1;
        let mut sum = cells[i].weight;
        let mut min = sum as f64 * scale;
        let mut max = min;
        while end < cells.len() {
            let a = cells[end].weight as f64 * scale;
            let next = (sum + cells[end].weight) as f64 * scale;
            if worst(next, min.min(a), max.max(a), side) > worst(sum as f64 * scale, min, max, side)
            {
                break;
            }
            sum += cells[end].weight;
            min = min.min(a);
            max = max.max(a);
            end += 1;
        }
        let span = if vertical { r.w } else { r.h };
        let strip = if end == cells.len() {
            span
        } else {
            rounded(sum, remaining, span).clamp(1, span.saturating_sub(1).max(1))
        };
        let length = if vertical { r.h } else { r.w };
        let mut acc = 0u128;
        let mut prev = 0;
        for c in &cells[i..end] {
            acc += c.weight;
            let edge = rounded(acc, sum, length);
            let len = edge.saturating_sub(prev);
            if len > 0 {
                let rect = if vertical {
                    Rect {
                        x: r.x,
                        y: r.y + prev as i32,
                        w: strip,
                        h: len,
                    }
                } else {
                    Rect {
                        x: r.x + prev as i32,
                        y: r.y,
                        w: len,
                        h: strip,
                    }
                };
                out.push((c.target.clone(), rect));
            }
            prev = edge;
        }
        if vertical {
            r.x += strip as i32;
            r.w -= strip;
        } else {
            r.y += strip as i32;
            r.h -= strip;
        }
        remaining -= sum;
        i = end;
    }
    out
}

/// Group by projected pixels and a rendering budget. Each group omits at least
/// one visible item, so expanding it strictly reduces the candidate set.
fn cells(mut items: Vec<Item>, bounds: Rect, expanded: bool) -> Vec<Cell> {
    items.sort_unstable_by(|a, b| b.weight.cmp(&a.weight).then(a.id.cmp(&b.id)));
    items.retain(|i| i.weight > 0);
    if items.is_empty() || bounds.area() == 0 {
        return Vec::new();
    }
    let total: u128 = items.iter().map(|i| u128::from(i.weight)).sum();
    let budget = (bounds.area() / 64).clamp(1, 1024) as usize;
    let mut keep = items
        .iter()
        .take(budget)
        .take_while(|i| u128::from(i.weight) * u128::from(bounds.area()) >= total * 48)
        .count();
    if items.len() > 1 && keep == 0 {
        keep = 1;
    }
    if keep == items.len() {
        return items
            .into_iter()
            .map(|i| Cell {
                target: Target::Node(i.id),
                weight: u128::from(i.weight),
            })
            .collect();
    }
    if items.len().saturating_sub(keep) == 1 {
        return items
            .into_iter()
            .map(|i| Cell {
                target: Target::Node(i.id),
                weight: u128::from(i.weight),
            })
            .collect();
    }
    let rest = items.split_off(keep);
    let mut result: Vec<Cell> = items
        .into_iter()
        .map(|i| Cell {
            target: Target::Node(i.id),
            weight: u128::from(i.weight),
        })
        .collect();
    let groups = if expanded {
        (rest.len() / 2).clamp(1, 32).min(budget.max(1))
    } else {
        1
    };
    let chunk = rest.len().div_ceil(groups);
    for part in rest.chunks(chunk) {
        let weight = part.iter().map(|i| u128::from(i.weight)).sum();
        let target = if part.len() == 1 {
            Target::Node(part[0].id)
        } else {
            Target::Other(part.iter().map(|i| i.id).collect())
        };
        result.push(Cell { target, weight });
    }
    result.sort_by_key(|b| std::cmp::Reverse(b.weight));
    result
}
pub fn children(index: &Index, parent: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut id = index.nodes()[parent as usize].first_child;
    while id != NONE {
        out.push(id);
        id = index.nodes()[id as usize].next_sibling;
    }
    out
}
pub fn layout(index: &Index, ids: &[NodeId], bounds: Rect, depth: u8) -> Vec<Block> {
    layout_view(index, ids, bounds, depth, false)
}
pub fn layout_view(
    index: &Index,
    ids: &[NodeId],
    bounds: Rect,
    depth: u8,
    expanded: bool,
) -> Vec<Block> {
    layout_view_by(index, ids, bounds, depth, expanded, |id| {
        index.nodes()[id as usize].logical
    })
}

pub fn layout_view_by(
    index: &Index,
    ids: &[NodeId],
    bounds: Rect,
    depth: u8,
    expanded: bool,
    weight: impl Fn(NodeId) -> u64,
) -> Vec<Block> {
    layout_view_by_with_empty(
        index,
        ids,
        bounds,
        depth,
        ViewOptions {
            expanded,
            show_empty: true,
            zero_metric: ZeroMetric::Logical,
        },
        weight,
    )
}

/// Lay out real-size entries and expose direct zero-size children in their
/// parent's scope. Inside the virtual group, equal access tiles are explicitly
/// non-proportional and do not alter any indexed size.
pub fn layout_view_by_with_empty(
    index: &Index,
    ids: &[NodeId],
    bounds: Rect,
    depth: u8,
    options: ViewOptions,
    weight: impl Fn(NodeId) -> u64,
) -> Vec<Block> {
    fn visit(
        index: &Index,
        ids: &[NodeId],
        r: Rect,
        levels: (u8, u8, Option<usize>, Option<NodeId>),
        options: ViewOptions,
        weight: &impl Fn(NodeId) -> u64,
        out: &mut Vec<Block>,
    ) {
        let (depth, level, parent, root) = levels;
        if depth == 0 || r.area() == 0 {
            return;
        }
        let is_zero = |id: NodeId| {
            let node = &index.nodes()[id as usize];
            let metric_is_zero = match options.zero_metric {
                ZeroMetric::Logical => node.logical == 0,
                ZeroMetric::Physical => node.allocated == Some(0),
                ZeroMetric::Difference => node.logical == 0 && node.allocated == Some(0),
            };
            node.counted && node.complete && weight(id) == 0 && metric_is_zero
        };
        let empty: Vec<_> = if options.show_empty {
            ids.iter()
                .copied()
                .filter(|&id| {
                    is_zero(id)
                        && matches!(
                            index.nodes()[id as usize].kind,
                            EntryKind::File | EntryKind::Directory
                        )
                })
                .collect()
        } else {
            Vec::new()
        };
        // While inside a zero-size group, blocks are equal access affordances.
        // Weight one exists only for this geometry and never reaches statistics.
        let items: Vec<_> = ids
            .iter()
            .filter_map(|&id| {
                if options.show_empty {
                    let node = &index.nodes()[id as usize];
                    (node.counted && weight(id) > 0).then_some(Item {
                        id,
                        weight: weight(id),
                    })
                } else {
                    is_zero(id).then_some(Item { id, weight: 1 })
                }
            })
            .collect();
        let empty_band = if empty.is_empty() || r.h == 0 {
            0
        } else {
            22.min((r.h / 3).max(1))
        };
        let data_rect = Rect {
            h: r.h.saturating_sub(empty_band),
            ..r
        };
        for (target, rect) in tile(&cells(items, data_rect, options.expanded), data_rect) {
            let color_root = root.unwrap_or_else(|| match &target {
                Target::Node(id) => *id,
                Target::Other(v) => v[0],
                Target::Empty(v) => v[0],
            });
            let child = match &target {
                Target::Node(id) if index.nodes()[*id as usize].kind == EntryKind::Directory => {
                    Some(*id)
                }
                _ => None,
            };
            let here = out.len();
            out.push(Block {
                parent,
                target,
                rect,
                level,
                color_root,
            });
            if let Some(id) = child
                && depth > 1
            {
                let inner = rect.inset(3);
                if inner.w >= 12 && inner.h >= 12 {
                    // Leave a header so the containing directory remains focusable.
                    let header = 14.min(inner.h / 3);
                    let inner = Rect {
                        y: inner.y + header as i32,
                        h: inner.h - header,
                        ..inner
                    };
                    visit(
                        index,
                        &children(index, id),
                        inner,
                        (depth - 1, level + 1, Some(here), Some(color_root)),
                        ViewOptions {
                            expanded: false,
                            ..options
                        },
                        weight,
                        out,
                    );
                }
            }
        }
        if empty_band > 0 {
            out.push(Block {
                target: Target::Empty(empty),
                rect: Rect {
                    y: r.y + data_rect.h as i32,
                    h: empty_band,
                    ..r
                },
                level,
                color_root: root.unwrap_or(ids[0]),
                parent,
            });
        }
    }
    let mut out = Vec::new();
    visit(
        index,
        ids,
        bounds,
        (depth.clamp(1, 6), 0, None, None),
        options,
        &weight,
        &mut out,
    );
    out
}
#[derive(Clone, Copy, Debug)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}
/// Directional focus prefers perpendicular overlap, then distance and alignment.
pub fn neighbor(blocks: &[Block], current: usize, direction: Direction) -> Option<usize> {
    neighbor_rects(blocks.iter().map(|b| b.rect), current, direction)
}
pub fn neighbor_rects(
    rects: impl Iterator<Item = Rect> + Clone,
    current: usize,
    direction: Direction,
) -> Option<usize> {
    let a = rects.clone().nth(current)?;
    let center = |r: Rect| {
        (
            i64::from(r.x) * 2 + i64::from(r.w),
            i64::from(r.y) * 2 + i64::from(r.h),
        )
    };
    let (ax, ay) = center(a);
    rects
        .enumerate()
        .filter(|(i, _)| *i != current)
        .filter_map(|(i, b)| {
            let (bx, by) = center(b);
            let (forward, cross, overlap) = match direction {
                Direction::Right => (bx - ax, (by - ay).abs(), overlap(a.y, a.h, b.y, b.h)),
                Direction::Left => (ax - bx, (by - ay).abs(), overlap(a.y, a.h, b.y, b.h)),
                Direction::Down => (by - ay, (bx - ax).abs(), overlap(a.x, a.w, b.x, b.w)),
                Direction::Up => (ay - by, (bx - ax).abs(), overlap(a.x, a.w, b.x, b.w)),
            };
            (forward > 0).then_some(((overlap == 0, forward + cross * 2, cross, i), i))
        })
        .min_by_key(|v| v.0)
        .map(|v| v.1)
}
fn overlap(a: i32, aw: u32, b: i32, bw: u32) -> i64 {
    (i64::from(a) + i64::from(aw)).min(i64::from(b) + i64::from(bw))
        - i64::from(a).max(i64::from(b))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample(weights: &[u64], r: Rect) -> Vec<(Target, Rect)> {
        let items = weights
            .iter()
            .enumerate()
            .map(|(id, &weight)| Item {
                id: id as u32,
                weight,
            })
            .collect();
        tile(&cells(items, r, false), r)
    }
    #[test]
    fn pixel_tiles_are_contained_disjoint_and_deterministic() {
        let r = Rect {
            x: 3,
            y: 7,
            w: 300,
            h: 200,
        };
        let a = sample(&[60, 30, 10], r);
        let b = sample(&[60, 30, 10], r);
        assert_eq!(a, b);
        assert_eq!(a.iter().map(|(_, r)| r.area()).sum::<u64>(), r.area());
        for (i, (_, x)) in a.iter().enumerate() {
            assert!(r.contains(*x));
            for (_, y) in &a[i + 1..] {
                assert!(
                    x.x + x.w as i32 <= y.x
                        || y.x + y.w as i32 <= x.x
                        || x.y + x.h as i32 <= y.y
                        || y.y + y.h as i32 <= x.y
                );
            }
        }
        assert!((a[0].1.area() as i64 - 36000).abs() < 300);
    }
    #[test]
    fn grouping_shrinks_and_zero_is_not_drawn() {
        let r = Rect {
            x: 0,
            y: 0,
            w: 100,
            h: 100,
        };
        let c = cells(
            vec![
                Item {
                    id: 0,
                    weight: u64::MAX,
                },
                Item { id: 1, weight: 1 },
                Item { id: 2, weight: 1 },
                Item { id: 3, weight: 0 },
            ],
            r,
            false,
        );
        assert!(
            c.iter()
                .any(|c| matches!(&c.target,Target::Other(v) if v.len()==2))
        );
        assert!(sample(&[0, 0], r).is_empty());
        assert!(sample(&[1], Rect::default()).is_empty());
    }
    #[test]
    fn spatial_navigation_is_directional() {
        let block = |x, y| Block {
            target: Target::Node(0),
            rect: Rect { x, y, w: 20, h: 20 },
            level: 0,
            color_root: 0,
            parent: None,
        };
        let blocks = vec![block(0, 0), block(30, 0), block(0, 30)];
        assert_eq!(neighbor(&blocks, 0, Direction::Right), Some(1));
        assert_eq!(neighbor(&blocks, 0, Direction::Down), Some(2));
    }
}

#[cfg(test)]
mod hierarchy_tests {
    use super::*;
    use crate::test_support::sample;
    #[test]
    fn custom_metric_controls_geometry_without_changing_index() {
        let index = sample();
        let ids = children(&index, 0);
        let bounds = Rect {
            x: 0,
            y: 0,
            w: 500,
            h: 300,
        };
        let blocks = layout_view_by(&index, &ids, bounds, 1, false, |id| {
            if id == ids[0] { 9 } else { 1 }
        });
        let first = blocks
            .iter()
            .find(|b| b.target == Target::Node(ids[0]))
            .unwrap();
        let second = blocks
            .iter()
            .find(|b| b.target == Target::Node(ids[1]))
            .unwrap();
        assert!(first.rect.area() > second.rect.area() * 8);
        assert_eq!(children(&index, 0), ids);
    }
    #[test]
    fn known_zero_size_entries_have_a_virtual_map_group() {
        let index = sample();
        let ids = children(&index, 1);
        let bounds = Rect {
            x: 0,
            y: 0,
            w: 420,
            h: 240,
        };
        let blocks = layout_view_by_with_empty(
            &index,
            &ids,
            bounds,
            1,
            ViewOptions {
                expanded: false,
                show_empty: true,
                zero_metric: ZeroMetric::Logical,
            },
            |id| index.nodes()[id as usize].logical,
        );
        let empty = blocks
            .iter()
            .find(|b| matches!(b.target, Target::Empty(_)))
            .unwrap();
        assert_eq!(empty.target, Target::Empty(vec![3]));
        assert_eq!(empty.rect.h, 22);
        assert!(blocks.iter().any(|b| b.target == Target::Node(2)));
        assert!(!blocks.iter().any(|b| b.target == Target::Node(3)));

        let inside_group = layout_view_by_with_empty(
            &index,
            match &empty.target {
                Target::Empty(ids) => ids,
                _ => unreachable!(),
            },
            empty.rect,
            1,
            ViewOptions {
                expanded: false,
                show_empty: false,
                zero_metric: ZeroMetric::Logical,
            },
            |id| index.nodes()[id as usize].logical,
        );
        assert_eq!(inside_group.len(), 1);
        assert_eq!(inside_group[0].target, Target::Node(3));
    }
    #[test]
    fn physical_empty_group_requires_known_complete_zero_allocation() {
        let mut index = sample();
        index.nodes[1].allocated = Some(0);
        index.nodes[3].allocated = Some(0);
        let sparse = crate::test_support::add(&mut index, 1, "sparse.rom", EntryKind::File, 8);
        index.nodes[sparse as usize].allocated = Some(0);
        let ids = children(&index, 1);
        let blocks = layout_view_by_with_empty(
            &index,
            &ids,
            Rect {
                x: 0,
                y: 0,
                w: 400,
                h: 200,
            },
            1,
            ViewOptions {
                expanded: false,
                show_empty: true,
                zero_metric: ZeroMetric::Physical,
            },
            |id| index.nodes()[id as usize].allocated.unwrap_or(0),
        );
        let Some(Target::Empty(empty)) = blocks
            .iter()
            .find(|b| matches!(b.target, Target::Empty(_)))
            .map(|b| &b.target)
        else {
            panic!("missing physical zero group")
        };
        assert!(empty.contains(&3));
        assert!(empty.contains(&sparse));
        assert!(!empty.contains(&2));
    }
    #[test]
    fn empty_groups_never_flatten_descendants_or_mix_parent_paths() {
        let mut index = Index::new("root".into());
        let outer_a =
            crate::test_support::add(&mut index, 0, "RetroTree_TEST_52", EntryKind::Directory, 0);
        let dir_a = crate::test_support::add(&mut index, outer_a, "dir_1", EntryKind::Directory, 0);
        let dir_b = crate::test_support::add(&mut index, outer_a, "dir_2", EntryKind::Directory, 0);
        let file_a = crate::test_support::add(&mut index, dir_a, "file_1.bin", EntryKind::File, 0);
        let file_b = crate::test_support::add(&mut index, dir_b, "file_1.bin", EntryKind::File, 0);
        let root_ids = children(&index, 0);
        let options = ViewOptions {
            expanded: false,
            show_empty: true,
            zero_metric: ZeroMetric::Logical,
        };
        let root_blocks = layout_view_by_with_empty(
            &index,
            &root_ids,
            Rect {
                x: 0,
                y: 0,
                w: 400,
                h: 200,
            },
            1,
            options,
            |id| index.nodes()[id as usize].logical,
        );
        let root_empty = root_blocks
            .iter()
            .find_map(|block| match &block.target {
                Target::Empty(ids) => Some(ids),
                _ => None,
            })
            .unwrap();
        assert_eq!(root_empty, &[outer_a]);
        assert!(
            root_empty
                .iter()
                .all(|&id| index.nodes()[id as usize].parent == 0)
        );

        let access = layout_view_by_with_empty(
            &index,
            root_empty,
            Rect {
                x: 0,
                y: 0,
                w: 400,
                h: 200,
            },
            1,
            ViewOptions {
                show_empty: false,
                ..options
            },
            |id| index.nodes()[id as usize].logical,
        );
        assert!(
            access
                .iter()
                .any(|block| block.target == Target::Node(outer_a))
        );
        assert!(
            !access
                .iter()
                .any(|block| block.target == Target::Node(file_a)
                    || block.target == Target::Node(file_b))
        );

        let folder_ids = children(&index, outer_a);
        let folder_blocks = layout_view_by_with_empty(
            &index,
            &folder_ids,
            Rect {
                x: 0,
                y: 0,
                w: 400,
                h: 200,
            },
            1,
            options,
            |id| index.nodes()[id as usize].logical,
        );
        let folders_empty = folder_blocks
            .iter()
            .find_map(|block| match &block.target {
                Target::Empty(ids) => Some(ids),
                _ => None,
            })
            .unwrap();
        let mut folders = folders_empty.clone();
        folders.sort_unstable();
        let mut expected_folders = vec![dir_a, dir_b];
        expected_folders.sort_unstable();
        assert_eq!(folders, expected_folders);
        assert!(
            folders_empty
                .iter()
                .all(|&id| index.nodes()[id as usize].parent == outer_a)
        );

        let file_ids = children(&index, dir_a);
        let file_blocks = layout_view_by_with_empty(
            &index,
            &file_ids,
            Rect {
                x: 0,
                y: 0,
                w: 400,
                h: 200,
            },
            1,
            options,
            |id| index.nodes()[id as usize].logical,
        );
        let files_empty = file_blocks
            .iter()
            .find_map(|block| match &block.target {
                Target::Empty(ids) => Some(ids),
                _ => None,
            })
            .unwrap();
        assert_eq!(files_empty, &[file_a]);
        assert_ne!(
            index.relative_path(file_a).unwrap(),
            index.relative_path(file_b).unwrap()
        );
        assert_eq!(
            index.relative_path(file_a).unwrap().parent(),
            Some(std::path::Path::new("RetroTree_TEST_52/dir_1"))
        );
    }
    #[test]
    fn depth_and_mixed_children_use_real_ids() {
        let index = sample();
        let ids = children(&index, 0);
        let r = Rect {
            x: 0,
            y: 0,
            w: 500,
            h: 300,
        };
        let flat = layout(&index, &ids, r, 1);
        let nested = layout(&index, &ids, r, 2);
        assert_eq!(flat.len(), 2);
        assert_eq!(nested.len(), 4);
        let parent = nested.iter().find(|b| b.target == Target::Node(1)).unwrap();
        let child = nested.iter().find(|b| b.target == Target::Node(2)).unwrap();
        assert!(parent.rect.contains(child.rect));
        assert!(!nested.iter().any(|b| b.target == Target::Node(3)));
        assert!(nested.iter().any(|b| b.target == Target::Empty(vec![3])));
        assert!(children(&index, 1).contains(&3));
    }
    #[test]
    fn expanded_groups_shrink_and_large_inputs_are_bounded() {
        let r = Rect {
            x: 0,
            y: 0,
            w: 320,
            h: 120,
        };
        let items: Vec<_> = (0..100_000).map(|id| Item { id, weight: 1 }).collect();
        let groups = cells(items.clone(), r, false);
        let ids = groups
            .iter()
            .find_map(|c| match &c.target {
                Target::Other(v) => Some(v),
                _ => None,
            })
            .unwrap();
        assert!(ids.len() < items.len());
        let expanded = cells(
            ids.iter().map(|&id| Item { id, weight: 1 }).collect(),
            r,
            true,
        );
        assert!(expanded.len() > 2);
        assert!(
            expanded
                .iter()
                .all(|c| !matches!(&c.target,Target::Other(v) if v.len()>=ids.len()))
        );
    }
}
