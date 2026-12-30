use crate::storage::{Entry, EntryKind, FileIdentity};
use std::ffi::OsString;
use std::mem::size_of;
use std::path::PathBuf;

/// Compact index-local slot. Never retain it across a snapshot replacement.
pub type NodeId = u32;
pub const NONE: NodeId = u32::MAX;
pub(crate) const IDENTITY_EPOCH_HISTORICAL: u32 = 0;
pub(crate) const IDENTITY_EPOCH_CURRENT: u32 = 1;
pub(crate) const IDENTITY_EPOCH_REBOUND: u32 = 2;
mod updates;
pub use updates::Changes;

#[derive(Debug, Clone)]
pub struct Node {
    pub name: OsString,
    pub parent: NodeId,
    pub first_child: NodeId,
    pub next_sibling: NodeId,
    pub kind: EntryKind,
    /// File size or sum of known, uniquely accounted descendants.
    pub logical: u64,
    pub allocated: Option<u64>,
    pub modified_ns: Option<u64>,
    pub complete: bool,
    pub counted: bool,
    pub(crate) link_identity: Option<FileIdentity>,
    /// Last observed identity when the adapter provides it.
    pub(crate) identity: Option<FileIdentity>,
    pub(crate) own_complete: bool,
    pub verified_at: Option<u64>,
    /// Present only when detailed Ports descendants are stored separately.
    pub aggregate_generation: Option<u64>,
    /// Runtime-only epoch for directory identities observed from this mount.
    /// It is intentionally omitted from RTCACHE4 so persisted IDs always load
    /// as historical observations.
    pub(crate) identity_epoch: u32,
}

#[derive(Debug, Clone)]
pub struct Index {
    pub(crate) nodes: Vec<Node>,
    free: Vec<NodeId>,
    has_links: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct MemoryUsage {
    pub node_capacity_bytes: usize,
    pub name_capacity_bytes: usize,
}

#[derive(Debug)]
pub struct DirectorySummary {
    pub name: OsString,
    pub logical: u64,
    pub allocated: Option<u64>,
    pub complete: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct IndexStats {
    pub files: u64,
    pub directories: u64,
    pub logical: u64,
    pub allocated: Option<u64>,
}

impl Index {
    pub(crate) fn trace_complete_transition(
        &self,
        id: NodeId,
        was_complete: bool,
        was_own_complete: bool,
        operation: &str,
        reason: &str,
    ) {
        if !was_complete
            || self.nodes.get(id as usize).is_none_or(|node| node.complete)
            || !crate::filesystem::cache::integrity_trace_enabled()
        {
            return;
        }
        let node = &self.nodes[id as usize];
        let path = self.relative_path(id).map_or_else(
            || "<invalid-node-id>".into(),
            |path| {
                if path.as_os_str().is_empty() {
                    "<root>".into()
                } else {
                    path.display().to_string()
                }
            },
        );
        crate::filesystem::cache::smart_trace_event(
            "node_became_incomplete",
            format_args!(
                "path={path} reason={reason} operation={operation} before_complete=true after_complete=false before_own_complete={was_own_complete} after_own_complete={} identity={:?} aggregate_generation={:?}",
                node.own_complete, node.identity, node.aggregate_generation
            ),
        );
    }

    pub(crate) fn try_add(&mut self, parent: NodeId, entry: Entry) -> std::io::Result<NodeId> {
        self.nodes.try_reserve(1).map_err(std::io::Error::other)?;
        Ok(self.add(parent, entry, true))
    }
    pub fn statistics(&self) -> IndexStats {
        let mut files = 0;
        let mut directories = 0;
        let mut pending = vec![0];
        while let Some(id) = pending.pop() {
            let n = &self.nodes[id as usize];
            match n.kind {
                EntryKind::File => files += 1,
                EntryKind::Directory => directories += 1,
                _ => {}
            }
            let mut child = n.first_child;
            while child != NONE {
                pending.push(child);
                child = self.nodes[child as usize].next_sibling;
            }
        }
        IndexStats {
            files,
            directories,
            logical: self.nodes[0].logical,
            allocated: self.nodes[0].allocated,
        }
    }
    pub fn directories(&self, path: &std::path::Path) -> Vec<DirectorySummary> {
        let Some(id) = self.find(path) else {
            return Vec::new();
        };
        let mut child = self.nodes[id as usize].first_child;
        let mut dirs = Vec::new();
        while child != NONE {
            let n = &self.nodes[child as usize];
            if n.kind == EntryKind::Directory {
                dirs.push(DirectorySummary {
                    name: n.name.clone(),
                    logical: n.logical,
                    allocated: n.allocated,
                    complete: n.complete,
                });
            }
            child = n.next_sibling;
        }
        dirs.sort_unstable_by(|a, b| b.logical.cmp(&a.logical).then_with(|| a.name.cmp(&b.name)));
        dirs
    }
    pub(crate) fn new(name: OsString) -> Self {
        Self {
            nodes: vec![Node {
                name,
                parent: NONE,
                first_child: NONE,
                next_sibling: NONE,
                kind: EntryKind::Directory,
                logical: 0,
                allocated: Some(0),
                modified_ns: None,
                complete: true,
                counted: true,
                link_identity: None,
                identity: None,
                own_complete: true,
                verified_at: None,
                aggregate_generation: None,
                identity_epoch: 0,
            }],
            free: Vec::new(),
            has_links: false,
        }
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub(crate) fn identity_epoch(&self, id: NodeId) -> u32 {
        self.nodes
            .get(id as usize)
            .map_or(0, |node| node.identity_epoch)
    }

    pub(crate) fn replace_root_identity(&mut self, identity: Option<FileIdentity>) {
        if let Some(root) = self.nodes.first_mut() {
            root.identity = identity;
        }
    }

    pub(crate) fn clear_identity_epochs(&mut self) {
        for node in &mut self.nodes {
            if node.kind == EntryKind::Directory {
                node.identity_epoch = 0;
            }
        }
    }

    pub(crate) fn mark_all_directory_identities_current(&mut self, epoch: u32) {
        for node in &mut self.nodes {
            if node.kind == EntryKind::Directory {
                node.identity_epoch = epoch;
            }
        }
    }

    pub(crate) fn mark_child_directory_identities_current(
        &mut self,
        path: &std::path::Path,
        epoch: u32,
    ) {
        let Some(parent) = self.find(path) else {
            return;
        };
        let mut child = self.nodes[parent as usize].first_child;
        while child != NONE {
            let node = &mut self.nodes[child as usize];
            if node.kind == EntryKind::Directory && node.identity_epoch != IDENTITY_EPOCH_REBOUND {
                node.identity_epoch = epoch;
            }
            child = node.next_sibling;
        }
    }

    pub(crate) fn mark_branch_directory_identities_current(
        &mut self,
        path: &std::path::Path,
        epoch: u32,
    ) {
        let Some(root) = self.find(path) else {
            return;
        };
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            let mut child = self.nodes[id as usize].first_child;
            if self.nodes[id as usize].kind == EntryKind::Directory {
                self.nodes[id as usize].identity_epoch = epoch;
            }
            while child != NONE {
                pending.push(child);
                child = self.nodes[child as usize].next_sibling;
            }
        }
    }

    /// Check that every active node is reachable exactly once through its
    /// parent's child chain, and that no free ID remains linked into the tree.
    pub fn validate_structure(&self) -> bool {
        if self.nodes.is_empty()
            || self.nodes[0].parent != NONE
            || self.nodes[0].next_sibling != NONE
            || self.nodes[0].kind != EntryKind::Directory
        {
            return false;
        }
        let free: std::collections::HashSet<_> = self.free.iter().copied().collect();
        if free.len() != self.free.len() || free.contains(&0) {
            return false;
        }
        if free.iter().any(|id| {
            self.nodes
                .get(*id as usize)
                .is_none_or(|node| node.parent != NONE || node.first_child != NONE)
        }) {
            return false;
        }
        let mut seen = vec![false; self.nodes.len()];
        seen[0] = true;
        let mut pending = vec![0];
        while let Some(parent) = pending.pop() {
            let Some(parent_node) = self.nodes.get(parent as usize) else {
                return false;
            };
            let mut child = parent_node.first_child;
            let mut remaining = self.nodes.len();
            while child != NONE {
                if remaining == 0 || free.contains(&child) {
                    return false;
                }
                let Some(node) = self.nodes.get(child as usize) else {
                    return false;
                };
                if node.parent != parent || seen[child as usize] {
                    return false;
                }
                seen[child as usize] = true;
                pending.push(child);
                child = node.next_sibling;
                remaining -= 1;
            }
        }
        seen.iter().filter(|&&reachable| reachable).count() == self.active_len()
    }

    pub fn observed_entry(&self, path: &std::path::Path) -> Option<Entry> {
        let id = self.find(path)?;
        let node = &self.nodes[id as usize];
        Some(Entry {
            name: node.name.clone(),
            kind: node.kind,
            logical: (node.kind == crate::storage::EntryKind::File).then_some(node.logical),
            allocated: (node.kind == crate::storage::EntryKind::File)
                .then_some(node.allocated)
                .flatten(),
            identity: node.identity,
            links: node.link_identity.map(|_| 2),
            modified_ns: node.modified_ns,
        })
    }

    pub fn subtree_entries(&self, id: NodeId) -> u64 {
        let mut count = 0u64;
        let mut pending = vec![id];
        while let Some(current) = pending.pop() {
            count = count.saturating_add(1);
            let mut child = self.nodes[current as usize].first_child;
            while child != NONE {
                pending.push(child);
                child = self.nodes[child as usize].next_sibling;
            }
        }
        count
    }

    /// Reconstruct a relative path only when a directory must be opened.
    /// Reconstruct a path only when the node and its ancestry belong to this
    /// index and form a bounded chain back to its root. Node IDs are local to
    /// one index snapshot and must never be carried across replacements.
    pub fn relative_path(&self, mut id: NodeId) -> Option<PathBuf> {
        self.nodes.get(id as usize)?;
        let mut parts = Vec::new();
        let mut remaining = self.nodes.len();
        while id != 0 {
            let node = self.nodes.get(id as usize)?;
            if remaining == 0 || node.parent == NONE || node.parent == id {
                return None;
            }
            parts.push(&node.name);
            id = node.parent;
            remaining -= 1;
        }
        let root = self.nodes.first()?;
        if root.parent != NONE {
            return None;
        }
        Some(parts.into_iter().rev().collect())
    }

    pub fn memory_usage(&self) -> MemoryUsage {
        MemoryUsage {
            node_capacity_bytes: self.nodes.capacity() * size_of::<Node>(),
            name_capacity_bytes: self.nodes.iter().map(|n| n.name.capacity()).sum(),
        }
    }

    /// Bounded selection, called on the worker after aggregation.
    pub(crate) fn top_directories(&self, limit: usize) -> Vec<DirectorySummary> {
        let mut top: Vec<DirectorySummary> = Vec::new();
        let mut id = self.nodes[0].first_child;
        while id != NONE {
            let node = &self.nodes[id as usize];
            if node.kind == EntryKind::Directory {
                let pos = top.partition_point(|item| item.logical >= node.logical);
                if pos < limit {
                    top.insert(
                        pos,
                        DirectorySummary {
                            name: node.name.clone(),
                            logical: node.logical,
                            allocated: node.allocated,
                            complete: node.complete,
                        },
                    );
                    top.truncate(limit);
                }
            }
            id = node.next_sibling;
        }
        top
    }

    pub(crate) fn add(&mut self, parent: NodeId, entry: Entry, counted: bool) -> NodeId {
        self.has_links |= entry.kind == EntryKind::File
            && entry.links.is_some_and(|n| n > 1)
            && entry.identity.is_some();
        let id = self.nodes.len() as NodeId;
        let next = self.nodes[parent as usize].first_child;
        self.nodes.push(Node {
            name: entry.name,
            parent,
            first_child: NONE,
            next_sibling: next,
            kind: entry.kind,
            logical: if entry.kind == EntryKind::File {
                entry.logical.unwrap_or(0)
            } else {
                0
            },
            allocated: match entry.kind {
                EntryKind::File => entry.allocated,
                EntryKind::Unknown | EntryKind::Boundary => None,
                _ => Some(0),
            },
            modified_ns: entry.modified_ns,
            complete: !matches!(entry.kind, EntryKind::Unknown | EntryKind::Boundary)
                && (entry.kind != EntryKind::File || entry.logical.is_some()),
            counted,
            link_identity: if entry.kind == EntryKind::File && entry.links.is_some_and(|n| n > 1) {
                entry.identity
            } else {
                None
            },
            identity: entry.identity,
            own_complete: !matches!(entry.kind, EntryKind::Unknown | EntryKind::Boundary)
                && (entry.kind != EntryKind::File || entry.logical.is_some()),
            verified_at: None,
            aggregate_generation: None,
            identity_epoch: 0,
        });
        self.nodes[parent as usize].first_child = id;
        id
    }

    pub(crate) fn mark_incomplete(&mut self, id: NodeId, reason: &str) {
        let was_complete = self.nodes[id as usize].complete;
        let was_own_complete = self.nodes[id as usize].own_complete;
        self.nodes[id as usize].complete = false;
        self.nodes[id as usize].own_complete = false;
        self.trace_complete_transition(id, was_complete, was_own_complete, "scanner", reason);
    }

    pub(crate) fn aggregate(&mut self) {
        // Children are always appended after their parents.
        for id in (1..self.nodes.len()).rev() {
            let node = &self.nodes[id];
            let (parent, logical, allocated, complete, counted) = (
                node.parent as usize,
                node.logical,
                node.allocated,
                node.complete,
                node.counted,
            );
            let parent_id = parent as NodeId;
            let parent = &mut self.nodes[parent];
            let was_complete = parent.complete;
            let was_own_complete = parent.own_complete;
            if counted {
                if let Some(sum) = parent.logical.checked_add(logical) {
                    parent.logical = sum;
                } else {
                    parent.logical = u64::MAX;
                    parent.complete = false;
                }
                parent.allocated = parent
                    .allocated
                    .and_then(|a| allocated.and_then(|b| a.checked_add(b)));
            }
            parent.complete &= complete;
            let _ = parent;
            self.trace_complete_transition(
                parent_id,
                was_complete,
                was_own_complete,
                "Index::aggregate",
                "incomplete_descendant_or_size_overflow",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn entry(name: &str, kind: EntryKind, logical: Option<u64>, allocated: Option<u64>) -> Entry {
        Entry {
            name: name.into(),
            kind,
            logical,
            allocated,
            identity: None,
            links: None,
            modified_ns: None,
        }
    }

    #[test]
    fn aggregates_logical_and_allocated_without_inventing_unknown_sizes() {
        let mut index = Index::new("root".into());
        let dir = index.add(0, entry("dir", EntryKind::Directory, None, None), true);
        index.add(
            dir,
            entry("file", EntryKind::File, Some(7), Some(512)),
            true,
        );
        index.aggregate();
        assert_eq!(index.nodes()[0].logical, 7);
        assert_eq!(index.nodes()[0].allocated, Some(512));

        let mut unknown = Index::new("root".into());
        unknown.add(0, entry("file", EntryKind::File, Some(9), None), true);
        unknown.aggregate();
        assert_eq!(unknown.nodes()[0].allocated, None);
    }

    #[test]
    fn top_directories_are_sorted_and_bounded() {
        let mut index = Index::new("root".into());
        let small = index.add(0, entry("small", EntryKind::Directory, None, None), true);
        let large = index.add(0, entry("large", EntryKind::Directory, None, None), true);
        index.add(small, entry("a", EntryKind::File, Some(3), None), true);
        index.add(large, entry("b", EntryKind::File, Some(8), None), true);
        index.aggregate();
        let top = index.top_directories(1);
        assert_eq!(top.len(), 1);
        assert_eq!(top[0].name, "large");
        assert_eq!(top[0].logical, 8);
    }

    #[test]
    fn observed_identity_is_retained_for_delete_revalidation() {
        let mut index = Index::new("root".into());
        let identity = FileIdentity {
            volume: 3,
            file: 17,
        };
        index.add(
            0,
            Entry {
                name: "single.rom".into(),
                kind: EntryKind::File,
                logical: Some(8),
                allocated: Some(8),
                identity: Some(identity),
                links: Some(1),
                modified_ns: Some(5),
            },
            true,
        );
        assert_eq!(
            index
                .observed_entry(Path::new("single.rom"))
                .unwrap()
                .identity,
            Some(identity)
        );
    }

    #[test]
    fn relative_path_rejects_out_of_range_and_cyclic_ancestry() {
        let mut index = Index::new("root".into());
        let child = index.add(0, entry("child", EntryKind::Directory, None, None), true);
        assert_eq!(index.relative_path(child), Some(PathBuf::from("child")));
        assert_eq!(index.relative_path(child + 10), None);
        index.nodes[child as usize].parent = child;
        assert_eq!(index.relative_path(child), None);
        assert!(!index.validate_structure());
    }

    #[test]
    fn structural_validation_rejects_broken_parent_child_links() {
        let mut index = Index::new("root".into());
        let child = index.add(0, entry("child", EntryKind::File, Some(1), Some(1)), true);
        assert!(index.validate_structure());
        index.nodes[0].first_child = NONE;
        assert!(!index.validate_structure());
        assert_eq!(index.relative_path(child), Some(PathBuf::from("child")));
    }
}
