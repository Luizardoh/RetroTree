//! Navigation state independent of SDL and filesystem I/O.
use crate::filesystem::index::{Index, NodeId};
use crate::storage::{EntryKind, FileIdentity};
use crate::treemap::{self, Target};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Keep only the shallowest selected paths so a parent and its descendants
/// cannot trigger duplicate filesystem operations.
pub fn normalize_selected_paths(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut paths: Vec<_> = paths
        .into_iter()
        .filter(|path| {
            !path.as_os_str().is_empty() && crate::storage::validate_relative(path).is_ok()
        })
        .collect();
    paths.sort_by(|a, b| {
        a.components()
            .count()
            .cmp(&b.components().count())
            .then_with(|| a.cmp(b))
    });
    let mut roots: Vec<PathBuf> = Vec::new();
    for path in paths {
        if !roots.iter().any(|parent| path.starts_with(parent)) && !roots.contains(&path) {
            roots.push(path);
        }
    }
    roots
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Map,
    List,
    Units,
}
impl Tab {
    pub fn step(self, forward: bool) -> Self {
        match (self, forward) {
            (Self::Map, true) | (Self::Units, false) => Self::List,
            (Self::List, true) | (Self::Map, false) => Self::Units,
            (Self::Units, true) | (Self::List, false) => Self::Map,
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct Location {
    pub path: PathBuf,
    pub groups: Vec<Vec<NodeId>>,
    pub empty_group: bool,
}
#[derive(Debug)]
pub struct Browser {
    pub location: Location,
    pub tab: Tab,
    pub depth: u8,
    pub focus: Option<Target>,
    pub marks: HashSet<PathBuf>,
    history: Vec<(Location, Option<Target>)>,
}
#[derive(Debug)]
enum SavedFocus {
    Path(SavedNode),
    Other(Vec<SavedNode>),
    Empty(Vec<SavedNode>),
}
#[derive(Debug)]
pub struct Checkpoint {
    location: SavedLocation,
    focus: Option<SavedFocus>,
    history: Vec<(SavedLocation, Option<SavedFocus>)>,
}
#[derive(Debug, Clone)]
struct SavedLocation {
    path: PathBuf,
    groups: Vec<Vec<SavedNode>>,
    empty_group: bool,
}
#[derive(Debug, Clone)]
struct SavedNode {
    path: PathBuf,
    kind: EntryKind,
    identity: Option<FileIdentity>,
    modified_ns: Option<u64>,
    logical: u64,
    allocated: Option<u64>,
}
impl Default for Browser {
    fn default() -> Self {
        Self {
            location: Location::default(),
            tab: Tab::Map,
            depth: 2,
            focus: None,
            marks: HashSet::new(),
            history: Vec::new(),
        }
    }
}
impl Browser {
    fn saved_node(index: &Index, id: NodeId) -> Option<SavedNode> {
        let node = index.nodes().get(id as usize)?;
        Some(SavedNode {
            path: index.relative_path(id)?,
            kind: node.kind,
            identity: node.identity,
            modified_ns: node.modified_ns,
            logical: node.logical,
            allocated: node.allocated,
        })
    }

    fn resolve_node(index: &Index, saved: &SavedNode) -> Option<NodeId> {
        let id = index.find(&saved.path)?;
        let node = index.nodes().get(id as usize)?;
        if node.kind != saved.kind {
            return None;
        }
        let same_observation = if let Some(identity) = saved.identity {
            node.identity == Some(identity)
        } else if let Some(modified_ns) = saved.modified_ns {
            node.modified_ns == Some(modified_ns)
                && (saved.kind != EntryKind::File
                    || (node.logical == saved.logical && node.allocated == saved.allocated))
        } else {
            false
        };
        same_observation.then_some(id)
    }

    fn valid_virtual_group(&self, index: &Index, ids: &[NodeId], minimum: usize) -> bool {
        if ids.len() < minimum {
            return false;
        }
        let Some(first) = ids.first().and_then(|&id| index.nodes().get(id as usize)) else {
            return false;
        };
        let parent = if let Some(group) = self.location.groups.last() {
            let Some(&member) = group.first() else {
                return false;
            };
            let Some(member) = index.nodes().get(member as usize) else {
                return false;
            };
            member.parent
        } else {
            let Some(parent) = index.find(&self.location.path) else {
                return false;
            };
            parent
        };
        if first.parent != parent {
            return false;
        }
        let mut seen = HashSet::with_capacity(ids.len());
        ids.iter().all(|&id| {
            index.nodes().get(id as usize).is_some_and(|node| {
                node.parent == parent && index.relative_path(id).is_some() && seen.insert(id)
            })
        })
    }

    pub fn ids(&self, index: &Index) -> Vec<NodeId> {
        if let Some(ids) = self.location.groups.last() {
            return if self.valid_virtual_group(index, ids, 1) {
                ids.clone()
            } else {
                Vec::new()
            };
        }
        index
            .find(&self.location.path)
            .map(|id| treemap::children(index, id))
            .unwrap_or_default()
    }
    pub fn enter(&mut self, index: &Index, target: Target) -> bool {
        match &target {
            Target::Node(id)
                if index.nodes().get(*id as usize).is_some_and(|node| {
                    node.kind == EntryKind::Directory && index.relative_path(*id).is_some()
                }) =>
            {
                self.history
                    .push((self.location.clone(), Some(target.clone())));
                let Some(path) = index.relative_path(*id) else {
                    return false;
                };
                self.location.path = path;
                self.location.groups.clear();
                self.location.empty_group = false;
            }
            Target::Other(ids) if self.valid_virtual_group(index, ids, 2) => {
                self.history
                    .push((self.location.clone(), Some(target.clone())));
                self.location.groups.push(ids.clone());
            }
            Target::Empty(ids)
                if self.valid_virtual_group(index, ids, 1)
                    && ids.iter().all(|&id| {
                        matches!(
                            index.nodes()[id as usize].kind,
                            EntryKind::File | EntryKind::Directory
                        )
                    }) =>
            {
                self.history
                    .push((self.location.clone(), Some(target.clone())));
                self.location.groups.push(ids.clone());
                self.location.empty_group = true;
            }
            _ => return false,
        }
        self.focus = None;
        true
    }
    pub fn back(&mut self) -> bool {
        if let Some((location, focus)) = self.history.pop() {
            self.location = location;
            self.focus = focus;
            true
        } else {
            false
        }
    }
    pub fn mark(&mut self, index: &Index, target: &Target) {
        let Target::Node(id) = target else {
            return;
        };
        let Some(path) = index.relative_path(*id) else {
            return;
        };
        if self.marks.remove(&path) {
            return;
        }
        self.marks.insert(path);
    }
    pub fn marked_total(&self, index: &Index) -> u128 {
        self.marks
            .iter()
            .filter(|path| !path.ancestors().skip(1).any(|p| self.marks.contains(p)))
            .filter_map(|p| index.find(p))
            .map(|id| u128::from(index.nodes()[id as usize].logical))
            .sum()
    }
    /// Save paths rather than NodeIds because updates may reuse or renumber IDs.
    pub fn checkpoint(&self, index: &Index, affected: Option<&Path>) -> Checkpoint {
        let group_paths = |ids: &[NodeId]| -> Option<Vec<SavedNode>> {
            let (&first, rest) = ids.split_first()?;
            let parent = index.nodes().get(first as usize)?.parent;
            if parent == crate::filesystem::index::NONE
                || affected.is_some_and(|p| {
                    index
                        .relative_path(parent)
                        .is_none_or(|parent_path| parent_path.starts_with(p))
                })
            {
                return None;
            }
            let mut seen = HashSet::with_capacity(ids.len());
            std::iter::once(first)
                .chain(rest.iter().copied())
                .map(|id| {
                    index
                        .nodes()
                        .get(id as usize)
                        .filter(|node| node.parent == parent && seen.insert(id))?;
                    Self::saved_node(index, id)
                })
                .collect()
        };
        let location = |l: &Location| {
            let groups = l
                .groups
                .iter()
                .map(|group| group_paths(group))
                .collect::<Option<Vec<_>>>();
            SavedLocation {
                path: l.path.clone(),
                groups: groups.clone().unwrap_or_default(),
                empty_group: l.empty_group && groups.is_some(),
            }
        };
        let focus = |t: &Option<Target>| match t {
            Some(Target::Node(id)) => Self::saved_node(index, *id).map(SavedFocus::Path),
            Some(Target::Other(ids)) => group_paths(ids).map(SavedFocus::Other),
            Some(Target::Empty(ids)) => group_paths(ids).map(SavedFocus::Empty),
            _ => None,
        };
        Checkpoint {
            location: location(&self.location),
            focus: focus(&self.focus),
            history: self
                .history
                .iter()
                .map(|(l, t)| (location(l), focus(t)))
                .collect(),
        }
    }
    fn resolve_location(index: &Index, mut saved: SavedLocation) -> Location {
        while index.find(&saved.path).is_none() {
            if !saved.path.pop() {
                break;
            }
        }
        if index.find(&saved.path).is_none() {
            saved.path.clear();
        }
        let mut groups: Vec<Vec<NodeId>> = Vec::new();
        for paths in saved.groups {
            let parent = groups
                .last()
                .and_then(|group| group.first())
                .and_then(|id| index.nodes().get(*id as usize))
                .map(|node| node.parent)
                .or_else(|| index.find(&saved.path));
            let Some(parent) = parent else { break };
            let Some(ids) = paths
                .iter()
                .map(|node| Self::resolve_node(index, node))
                .collect::<Option<Vec<_>>>()
            else {
                break;
            };
            let unique: HashSet<_> = ids.iter().copied().collect();
            if unique.len() != ids.len()
                || ids.iter().any(|id| {
                    index
                        .nodes()
                        .get(*id as usize)
                        .is_none_or(|node| node.parent != parent)
                })
            {
                break;
            }
            groups.push(ids);
        }
        let empty_group = saved.empty_group && !groups.is_empty();
        Location {
            path: saved.path,
            groups,
            empty_group,
        }
    }

    fn resolve_focus(
        index: &Index,
        location: &Location,
        saved: Option<SavedFocus>,
    ) -> Option<Target> {
        match saved? {
            SavedFocus::Path(node) => Self::resolve_node(index, &node).map(Target::Node),
            SavedFocus::Other(paths) => Self::resolve_virtual_focus(index, location, paths, true),
            SavedFocus::Empty(paths) => Self::resolve_virtual_focus(index, location, paths, false),
        }
    }

    fn resolve_virtual_focus(
        index: &Index,
        location: &Location,
        paths: Vec<SavedNode>,
        other: bool,
    ) -> Option<Target> {
        let parent = location
            .groups
            .last()
            .and_then(|group| group.first())
            .and_then(|id| index.nodes().get(*id as usize))
            .map(|node| node.parent)
            .or_else(|| index.find(&location.path))?;
        let ids = paths
            .iter()
            .map(|node| Self::resolve_node(index, node))
            .collect::<Option<Vec<_>>>()?;
        if ids.iter().any(|id| {
            index
                .nodes()
                .get(*id as usize)
                .is_none_or(|node| node.parent != parent)
        }) {
            return None;
        }
        Some(if other {
            Target::Other(ids)
        } else {
            Target::Empty(ids)
        })
    }

    fn focus_belongs_to_context(&self, index: &Index, target: &Target) -> bool {
        match target {
            Target::Node(id) => index.relative_path(*id).is_some() && self.ids(index).contains(id),
            Target::Other(ids) => self.valid_virtual_group(index, ids, 2),
            Target::Empty(ids) => self.valid_virtual_group(index, ids, 1),
        }
    }

    pub fn focus_is_valid(&self, index: &Index) -> bool {
        self.focus
            .as_ref()
            .is_none_or(|target| self.focus_belongs_to_context(index, target))
    }

    fn target_belongs_to(index: &Index, location: &Location, target: &Target) -> bool {
        let browser = Self {
            location: location.clone(),
            ..Self::default()
        };
        browser.focus_belongs_to_context(index, target)
    }

    pub fn restore(&mut self, index: &Index, saved: Checkpoint) {
        self.location = Self::resolve_location(index, saved.location);
        self.history = saved
            .history
            .into_iter()
            .map(|(location, target)| {
                let location = Self::resolve_location(index, location);
                let focus = Self::resolve_focus(index, &location, target)
                    .filter(|target| Self::target_belongs_to(index, &location, target));
                (location, focus)
            })
            .filter(|(location, _)| index.find(&location.path).is_some())
            .collect();
        self.focus = Self::resolve_focus(index, &self.location, saved.focus)
            .filter(|target| self.focus_belongs_to_context(index, target))
            .or_else(|| {
                index
                    .find(&self.location.path)
                    .and_then(|id| treemap::children(index, id).into_iter().next())
                    .map(Target::Node)
            });
    }
    /// Node IDs may be recycled by an update. Retain only paths that still exist.
    pub fn reconcile(&mut self, index: &Index) {
        self.marks.retain(|p| index.find(p).is_some());
        while index.find(&self.location.path).is_none() {
            if !self.location.path.pop() {
                break;
            }
        }
        self.location.groups.clear();
        self.location.empty_group = false;
        self.history.clear();
        self.focus = None;
    }
    pub fn focus_path(&mut self, index: &Index, path: &Path) {
        self.focus = index.find(path).map(Target::Node);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Entry;
    #[test]
    fn defaults_and_tabs() {
        let b = Browser::default();
        assert_eq!(b.depth, 2);
        assert_eq!(Tab::Map.step(true), Tab::List);
        assert_eq!(Tab::List.step(true), Tab::Units);
        assert_eq!(Tab::Units.step(true), Tab::Map);
        assert_eq!(Tab::Map.step(false), Tab::Units);
    }
    #[test]
    fn virtual_history_restores_focus() {
        let index = crate::test_support::sample();
        let mut b = Browser::default();
        let t = Target::Other(vec![1, 4]);
        assert!(b.enter(&index, t.clone()));
        assert_eq!(b.ids(&index), vec![1, 4]);
        assert!(b.back());
        assert_eq!(b.focus, Some(t));
        assert!(!b.enter(&index, Target::Other(vec![1])));
    }
    #[test]
    fn virtual_groups_cannot_be_marked() {
        let index = crate::test_support::sample();
        let mut b = Browser::default();
        b.mark(&index, &Target::Other(vec![1, 2]));
        b.mark(&index, &Target::Empty(vec![1, 4]));
        assert!(b.marks.is_empty());
    }
    #[test]
    fn empty_and_other_subgroups_stay_in_one_real_parent_scope() {
        let index = crate::test_support::sample();
        let mut browser = Browser::default();
        assert!(!browser.enter(&index, Target::Empty(vec![2, 4])));
        browser.location.path = PathBuf::from("Carpeta ñ");
        assert!(browser.enter(&index, Target::Empty(vec![2, 3])));
        assert!(browser.location.empty_group);
        assert!(browser.enter(&index, Target::Other(vec![2, 3])));
        assert!(browser.location.empty_group);
        assert!(browser.back());
        assert!(browser.location.empty_group);
        assert_eq!(browser.ids(&index), vec![2, 3]);
    }
    #[test]
    fn selected_parent_paths_remove_redundant_descendants() {
        let paths = normalize_selected_paths([
            PathBuf::from("games/a.rom"),
            PathBuf::from("games"),
            PathBuf::from("games/sub/b.rom"),
            PathBuf::from("other.rom"),
            PathBuf::from("games"),
        ]);
        assert_eq!(
            paths,
            vec![PathBuf::from("games"), PathBuf::from("other.rom")]
        );
    }

    #[test]
    fn restoring_deleted_focus_selects_a_valid_nearby_item() {
        let mut index = Index::new("root".into());
        let make_file = |name: &str| Entry {
            name: name.into(),
            kind: EntryKind::File,
            logical: Some(1),
            allocated: Some(1),
            identity: None,
            links: None,
            modified_ns: Some(1),
        };
        index
            .refresh_listing(
                Path::new(""),
                &[make_file("a.rom"), make_file("b.rom")],
                1,
                10,
            )
            .unwrap();
        let mut browser = Browser::default();
        browser.focus_path(&index, Path::new("a.rom"));
        let saved = browser.checkpoint(&index, Some(Path::new("")));
        index
            .refresh_listing(Path::new(""), &[make_file("b.rom")], 2, 10)
            .unwrap();
        browser.restore(&index, saved);
        assert_eq!(
            browser.focus,
            index.find(Path::new("b.rom")).map(Target::Node)
        );
    }
}

#[cfg(test)]
mod update_tests {
    use super::*;
    #[test]
    fn back_restores_directory_and_virtual_group_focus() {
        let index = crate::test_support::sample();
        let mut browser = Browser::default();
        let group = Target::Other(vec![1, 4]);
        assert!(browser.enter(&index, group.clone()));
        assert!(browser.enter(&index, Target::Node(1)));
        assert_eq!(browser.location.path, Path::new("Carpeta ñ"));
        assert!(browser.back());
        assert_eq!(browser.focus, Some(Target::Node(1)));
        assert_eq!(browser.ids(&index), vec![1, 4]);
        assert!(browser.back());
        assert_eq!(browser.focus, Some(group));
        assert!(browser.location.path.as_os_str().is_empty());
    }
    #[test]
    fn virtual_history_survives_updates_outside_its_parent() {
        let index = crate::test_support::sample();
        let mut browser = Browser::default();
        assert!(browser.enter(&index, Target::Other(vec![1, 4])));
        assert!(browser.enter(&index, Target::Node(1)));
        let saved = browser.checkpoint(&index, Some(Path::new("Carpeta ñ")));
        browser.restore(&index, saved);
        assert!(browser.back());
        assert_eq!(browser.ids(&index), vec![1, 4]);
        assert!(browser.back());
        assert_eq!(browser.focus, Some(Target::Other(vec![1, 4])));
    }
    #[test]
    fn marks_deduplicate_and_update_restores_native_paths() {
        let index = crate::test_support::sample();
        let mut b = Browser::default();
        b.mark(&index, &Target::Node(1));
        b.mark(&index, &Target::Node(2));
        assert_eq!(b.marked_total(&index), 60);
        assert!(b.enter(&index, Target::Node(1)));
        b.focus = Some(Target::Node(2));
        let saved = b.checkpoint(&index, None);
        b.restore(&index, saved);
        assert_eq!(b.focus, Some(Target::Node(2)));
        assert!(b.back());
        assert_eq!(b.focus, Some(Target::Node(1)));
    }

    #[test]
    fn checkpoint_rebinds_node_and_virtual_group_paths_after_id_reordering() {
        let entry = |name: &str| crate::storage::Entry {
            name: name.into(),
            kind: EntryKind::Directory,
            logical: None,
            allocated: None,
            identity: None,
            links: None,
            modified_ns: Some(1),
        };
        let mut old = Index::new("root".into());
        let a = old.add(0, entry("a"), true);
        let b = old.add(0, entry("b"), true);
        let mut browser = Browser::default();
        assert!(browser.enter(&old, Target::Other(vec![a, b])));
        browser.focus = Some(Target::Node(a));
        let checkpoint = browser.checkpoint(&old, None);

        let mut replacement = Index::new("root".into());
        let b_new = replacement.add(0, entry("b"), true);
        let a_new = replacement.add(0, entry("a"), true);
        assert_ne!(a, a_new);
        assert_ne!(b, b_new);
        browser.restore(&replacement, checkpoint);
        assert_eq!(browser.focus, Some(Target::Node(a_new)));
        let mut restored_paths = browser
            .ids(&replacement)
            .into_iter()
            .map(|id| replacement.relative_path(id).unwrap())
            .collect::<Vec<_>>();
        restored_paths.sort();
        assert_eq!(restored_paths, vec![PathBuf::from("a"), PathBuf::from("b")]);
    }

    #[test]
    fn saved_path_is_not_rebound_to_a_replaced_file_identity() {
        let make = |identity| crate::storage::Entry {
            name: "same.rom".into(),
            kind: EntryKind::File,
            logical: Some(10),
            allocated: Some(4096),
            identity: Some(identity),
            links: None,
            modified_ns: Some(7),
        };
        let mut old = Index::new("root".into());
        let old_id = old.add(
            0,
            make(FileIdentity {
                volume: 1,
                file: 10,
            }),
            true,
        );
        let saved = Browser::saved_node(&old, old_id).unwrap();
        let mut replacement = Index::new("root".into());
        replacement.add(
            0,
            make(FileIdentity {
                volume: 1,
                file: 11,
            }),
            true,
        );
        assert!(Browser::resolve_node(&replacement, &saved).is_none());
    }
}
