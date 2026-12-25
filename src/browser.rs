//! Navigation state independent of SDL and filesystem I/O.
use crate::filesystem::index::{Index, NodeId};
use crate::storage::EntryKind;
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
    Path(PathBuf),
    Other(Vec<NodeId>),
    Empty(Vec<NodeId>),
}
#[derive(Debug)]
pub struct Checkpoint {
    location: Location,
    focus: Option<SavedFocus>,
    history: Vec<(Location, Option<SavedFocus>)>,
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
            index
                .nodes()
                .get(id as usize)
                .is_some_and(|node| node.parent == parent && seen.insert(id))
        })
    }

    pub fn ids(&self, index: &Index) -> Vec<NodeId> {
        if let Some(ids) = self.location.groups.last() {
            return ids.clone();
        }
        index
            .find(&self.location.path)
            .map(|id| treemap::children(index, id))
            .unwrap_or_default()
    }
    pub fn enter(&mut self, index: &Index, target: Target) -> bool {
        match &target {
            Target::Node(id) if index.nodes()[*id as usize].kind == EntryKind::Directory => {
                self.history
                    .push((self.location.clone(), Some(target.clone())));
                self.location.path = index.relative_path(*id);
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
        let path = index.relative_path(*id);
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
    /// Save real paths and retain virtual groups only when the update cannot replace their nodes.
    pub fn checkpoint(&self, index: &Index, affected: Option<&Path>) -> Checkpoint {
        let group_safe = |ids: &[NodeId]| {
            let Some(&id) = ids.first() else {
                return false;
            };
            let parent = index.nodes()[id as usize].parent;
            parent != crate::filesystem::index::NONE
                && affected.is_none_or(|p| !index.relative_path(parent).starts_with(p))
        };
        let location = |l: &Location| {
            let mut l = l.clone();
            if !l.groups.iter().all(|g| group_safe(g)) {
                l.groups.clear();
                l.empty_group = false;
            }
            l
        };
        let focus = |t: &Option<Target>| match t {
            Some(Target::Node(id)) => Some(SavedFocus::Path(index.relative_path(*id))),
            Some(Target::Other(ids)) if group_safe(ids) => Some(SavedFocus::Other(ids.clone())),
            Some(Target::Empty(ids)) if group_safe(ids) => Some(SavedFocus::Empty(ids.clone())),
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
    pub fn restore(&mut self, index: &Index, saved: Checkpoint) {
        let focus = |t: Option<SavedFocus>| match t {
            Some(SavedFocus::Path(p)) => index.find(&p).map(Target::Node),
            Some(SavedFocus::Other(ids)) => Some(Target::Other(ids)),
            Some(SavedFocus::Empty(ids)) => Some(Target::Empty(ids)),
            None => None,
        };
        let groups = saved.location.groups.clone();
        let empty_group = saved.location.empty_group;
        self.location = saved.location;
        self.reconcile(index);
        self.location.groups = groups;
        self.location.empty_group = empty_group;
        self.history = saved
            .history
            .into_iter()
            .filter(|(l, _)| index.find(&l.path).is_some())
            .map(|(l, t)| (l, focus(t)))
            .collect();
        self.focus = focus(saved.focus).or_else(|| {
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
}
