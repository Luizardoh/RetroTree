use super::{IDENTITY_EPOCH_REBOUND, Index, NONE, Node, NodeId};
use crate::storage::{Entry, EntryKind};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io;
use std::path::Path;

#[derive(Debug, Default, Clone, Copy)]
pub struct Changes {
    pub added: u64,
    pub removed: u64,
    pub modified: u64,
}

impl Index {
    pub(crate) fn compact_storage(&mut self) {
        if self.free.is_empty() {
            return;
        }
        let active = self.active_len();
        let mut compacted = Index::new(self.nodes[0].name.clone());
        compacted.nodes.reserve(active.saturating_sub(1));
        compacted.nodes[0] = self.nodes[0].clone();
        compacted.nodes[0].parent = NONE;
        compacted.nodes[0].first_child = NONE;
        compacted.nodes[0].next_sibling = NONE;
        let mut pending = vec![(0, 0)];
        while let Some((old_parent, new_parent)) = pending.pop() {
            let mut children = Vec::new();
            let mut child = self.nodes[old_parent as usize].first_child;
            while child != NONE {
                children.push(child);
                child = self.nodes[child as usize].next_sibling;
            }
            for old_child in children.into_iter().rev() {
                let new_child =
                    compacted.insert_node(new_parent, self.nodes[old_child as usize].clone());
                pending.push((old_child, new_child));
            }
        }
        debug_assert_eq!(compacted.nodes.len(), active);
        *self = compacted;
    }

    pub(crate) fn aggregate_directory(&mut self, path: &Path, generation: u64) -> io::Result<()> {
        let id = self
            .find(path)
            .ok_or_else(|| io::Error::other("unknown aggregate directory"))?;
        if self.nodes[id as usize].kind != EntryKind::Directory {
            return Err(io::Error::other("aggregate target is not a directory"));
        }
        let mut child = self.nodes[id as usize].first_child;
        self.nodes[id as usize].first_child = NONE;
        while child != NONE {
            let next = self.nodes[child as usize].next_sibling;
            self.remove_subtree(child);
            child = next;
        }
        self.nodes[id as usize].aggregate_generation = Some(generation);
        self.recompute_ancestors(self.nodes[id as usize].parent);
        Ok(())
    }

    /// Replay small journal deltas without cloning every sibling name.
    pub(crate) fn apply_small_delta_preserving_identity_only_changes(
        &mut self,
        path: &Path,
        removed: &[OsString],
        entries: &[Entry],
        at: u64,
        historical_identity_only: &HashSet<OsString>,
        current_epoch: u32,
    ) -> io::Result<()> {
        let parent = self
            .find(path)
            .ok_or_else(|| io::Error::other("unknown directory"))?;
        if self.nodes[parent as usize].kind != EntryKind::Directory {
            return Err(io::Error::other("not a directory"));
        }
        let mut names = HashSet::new();
        let mut removals = Vec::new();
        let mut updates = Vec::new();
        let mut projected = self.active_len();
        for name in removed {
            let p = Path::new(name);
            if p.components().count() != 1
                || !matches!(p.components().next(), Some(std::path::Component::Normal(_)))
                || !names.insert(name.clone())
            {
                return Err(io::Error::other("invalid removal"));
            }
            let id = self
                .find(&path.join(name))
                .ok_or_else(|| io::Error::other("unknown removal"))?;
            removals.push(id);
            projected -= self.subtree_count(id);
        }
        for e in entries {
            let p = Path::new(&e.name);
            if p.components().count() != 1
                || !matches!(p.components().next(), Some(std::path::Component::Normal(_)))
                || !names.insert(e.name.clone())
                || matches!(e.kind, EntryKind::Unknown | EntryKind::Boundary)
                || (e.kind == EntryKind::File && e.logical.is_none())
            {
                return Err(io::Error::other("invalid delta"));
            }
            let old = self.find(&path.join(&e.name));
            if old.is_none_or(|id| self.nodes[id as usize].kind != e.kind) {
                if let Some(id) = old {
                    projected -= self.subtree_count(id);
                }
                projected += 1;
            }
            updates.push((old, e));
        }
        if projected > 2_000_000 || (!entries.is_empty() && path.components().count() >= 256) {
            return Err(io::Error::other("index limit"));
        }
        for id in removals {
            self.unlink_child(parent, id);
        }
        for (old, e) in updates {
            let link_identity = if e.kind == EntryKind::File {
                e.links.filter(|n| *n > 1).and(e.identity)
            } else {
                None
            };
            self.has_links |= link_identity.is_some();
            if let Some(id) = old
                && self.nodes[id as usize].kind == e.kind
            {
                let n = &mut self.nodes[id as usize];
                let was_complete = n.complete;
                let was_own_complete = n.own_complete;
                let preserve_identity_only = e.kind == EntryKind::Directory
                    && n.identity != e.identity
                    && n.modified_ns == e.modified_ns
                    && n.identity
                        .zip(e.identity)
                        .is_some_and(|(previous, current)| previous.volume == current.volume)
                    && historical_identity_only.contains(&e.name);
                let changed_directory_stamp = e.kind == EntryKind::Directory
                    && (n.modified_ns != e.modified_ns
                        || (n.identity != e.identity && !preserve_identity_only));
                if changed_directory_stamp {
                    n.own_complete = false;
                    n.complete = false;
                    if n.aggregate_generation.take().is_some() {
                        n.logical = 0;
                        n.allocated = Some(0);
                    }
                }
                n.modified_ns = e.modified_ns;
                n.identity = e.identity;
                if e.kind == EntryKind::Directory {
                    n.identity_epoch = if preserve_identity_only {
                        IDENTITY_EPOCH_REBOUND
                    } else {
                        current_epoch
                    };
                }
                if e.kind == EntryKind::File {
                    n.logical = e.logical.unwrap_or(0);
                    n.allocated = e.allocated;
                    n.link_identity = link_identity;
                }
                let _ = n;
                if changed_directory_stamp {
                    self.trace_complete_transition(
                        id,
                        was_complete,
                        was_own_complete,
                        "Index::apply_small_delta",
                        "directory_identity_or_modified_time_changed",
                    );
                }
            } else {
                if let Some(id) = old {
                    self.unlink_child(parent, id);
                }
                let node = Node {
                    name: e.name.clone(),
                    parent,
                    first_child: NONE,
                    next_sibling: NONE,
                    kind: e.kind,
                    logical: if e.kind == EntryKind::File {
                        e.logical.unwrap_or(0)
                    } else {
                        0
                    },
                    allocated: if e.kind == EntryKind::Directory {
                        Some(0)
                    } else {
                        e.allocated
                    },
                    modified_ns: e.modified_ns,
                    counted: true,
                    complete: e.kind != EntryKind::Directory,
                    own_complete: e.kind != EntryKind::Directory,
                    verified_at: None,
                    aggregate_generation: None,
                    link_identity,
                    identity: e.identity,
                    identity_epoch: if e.kind == EntryKind::Directory {
                        current_epoch
                    } else {
                        0
                    },
                };
                self.insert_node(parent, node);
            }
        }
        self.nodes[parent as usize].own_complete = true;
        self.nodes[parent as usize].verified_at = Some(at);
        self.recompute_ancestors(parent);
        Ok(())
    }

    fn unlink_child(&mut self, parent: NodeId, id: NodeId) {
        let mut previous = NONE;
        let mut child = self.nodes[parent as usize].first_child;
        while child != id && child != NONE {
            previous = child;
            child = self.nodes[child as usize].next_sibling;
        }
        if child == NONE {
            return;
        }
        let next = self.nodes[id as usize].next_sibling;
        if previous == NONE {
            self.nodes[parent as usize].first_child = next;
        } else {
            self.nodes[previous as usize].next_sibling = next;
        }
        self.remove_subtree(id);
    }
    /// Decoding inserts parents before children, so ordinary trees can be
    /// aggregated in reverse order without a traversal buffer.
    pub(crate) fn finish_decoding(&mut self) {
        if self.has_links {
            let mut seen = HashSet::new();
            for node in &mut self.nodes {
                node.counted = node.link_identity.is_none_or(|id| seen.insert(id));
            }
        }
        self.aggregate();
    }
    pub fn invalidate(&mut self, path: &Path) {
        if let Some(id) = self.find(path) {
            let was_complete = self.nodes[id as usize].complete;
            let was_own_complete = self.nodes[id as usize].own_complete;
            self.nodes[id as usize].own_complete = false;
            self.trace_complete_transition(
                id,
                was_complete,
                was_own_complete,
                "Index::invalidate",
                "explicit_invalidation",
            );
            self.recompute_ancestors(id);
        }
    }
    /// Materialize only the immediate children for journal replay.
    pub(crate) fn listing(&self, path: &Path) -> io::Result<Vec<Entry>> {
        let id = self
            .find(path)
            .ok_or_else(|| io::Error::other("unknown directory"))?;
        if self.nodes[id as usize].kind != EntryKind::Directory {
            return Err(io::Error::other("not a directory"));
        }
        let mut entries = Vec::new();
        let mut child = self.nodes[id as usize].first_child;
        while child != NONE {
            let n = &self.nodes[child as usize];
            entries.push(Entry {
                name: n.name.clone(),
                kind: n.kind,
                logical: (n.kind == EntryKind::File).then_some(n.logical),
                allocated: if n.kind == EntryKind::File {
                    n.allocated
                } else {
                    None
                },
                identity: n.identity,
                links: n.link_identity.map(|_| 2),
                modified_ns: n.modified_ns,
            });
            child = n.next_sibling;
        }
        Ok(entries)
    }
    pub fn find(&self, path: &Path) -> Option<NodeId> {
        if !path
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            return None;
        }
        let mut id = 0;
        for part in path.components() {
            let mut child = self.nodes.get(id as usize)?.first_child;
            let mut remaining = self.nodes.len();
            while child != NONE {
                if remaining == 0 {
                    return None;
                }
                let node = self.nodes.get(child as usize)?;
                if node.parent != id {
                    return None;
                }
                if node.name == part.as_os_str() {
                    break;
                }
                child = node.next_sibling;
                remaining -= 1;
            }
            if child == NONE {
                return None;
            }
            id = child;
        }
        Some(id)
    }

    pub fn active_len(&self) -> usize {
        self.nodes.len() - self.free.len()
    }

    fn insert_node(&mut self, parent: NodeId, mut node: Node) -> NodeId {
        self.has_links |= node.link_identity.is_some();
        node.parent = parent;
        node.first_child = NONE;
        node.next_sibling = self.nodes[parent as usize].first_child;
        let id = if let Some(id) = self.free.pop() {
            self.nodes[id as usize] = node;
            id
        } else {
            let id = self.nodes.len() as NodeId;
            self.nodes.push(node);
            id
        };
        self.nodes[parent as usize].first_child = id;
        id
    }

    fn remove_subtree(&mut self, id: NodeId) -> u64 {
        let mut pending = vec![id];
        let mut count = 0;
        while let Some(id) = pending.pop() {
            let mut child = self.nodes[id as usize].first_child;
            while child != NONE {
                pending.push(child);
                child = self.nodes[child as usize].next_sibling;
            }
            let node = &mut self.nodes[id as usize];
            node.name = OsString::new();
            node.parent = NONE;
            node.first_child = NONE;
            node.next_sibling = NONE;
            self.free.push(id);
            count += 1;
        }
        count
    }

    /// Apply a fully collected immediate listing. No mutation occurs before validation.
    pub fn refresh_listing(
        &mut self,
        path: &Path,
        entries: &[Entry],
        at: u64,
        limit: usize,
    ) -> io::Result<Changes> {
        self.refresh_listing_preserving_identity_only_changes(
            path,
            entries,
            at,
            limit,
            &HashSet::new(),
            0,
        )
    }

    /// A caller may preserve an aggregate only for explicitly approved names
    /// whose historical IDs are known to be volatile across mount sessions.
    /// Metadata other than identity continues to use normal invalidation.
    pub(crate) fn refresh_listing_preserving_identity_only_changes(
        &mut self,
        path: &Path,
        entries: &[Entry],
        at: u64,
        limit: usize,
        historical_identity_only: &HashSet<OsString>,
        current_epoch: u32,
    ) -> io::Result<Changes> {
        let id = self
            .find(path)
            .ok_or_else(|| io::Error::other("unknown directory"))?;
        if self.nodes[id as usize].kind != EntryKind::Directory {
            return Err(io::Error::other("not a directory"));
        }
        if !entries.is_empty() && path.components().count() >= 256 {
            return Err(io::Error::other("depth limit"));
        }
        let mut names = HashSet::new();
        for e in entries {
            let p = Path::new(&e.name);
            if p.components().count() != 1
                || !matches!(p.components().next(), Some(std::path::Component::Normal(_)))
                || !names.insert(e.name.clone())
                || matches!(e.kind, EntryKind::Unknown | EntryKind::Boundary)
                || (e.kind == EntryKind::File && e.logical.is_none())
            {
                return Err(io::Error::other("invalid or incomplete listing"));
            }
        }
        let mut existing = HashMap::new();
        let mut child = self.nodes[id as usize].first_child;
        while child != NONE {
            existing.insert(self.nodes[child as usize].name.clone(), child);
            child = self.nodes[child as usize].next_sibling;
        }
        let mut projected = self.active_len();
        let kinds: HashMap<_, _> = entries.iter().map(|e| (&e.name, e.kind)).collect();
        for (name, &old) in &existing {
            if kinds.get(name).copied() != Some(self.nodes[old as usize].kind) {
                projected = projected.saturating_sub(self.subtree_count(old));
            }
        }
        for e in entries {
            if existing
                .get(&e.name)
                .is_none_or(|&old| self.nodes[old as usize].kind != e.kind)
            {
                projected += 1;
            }
        }
        if projected > limit {
            return Err(io::Error::other("index limit"));
        }
        self.has_links |= entries.iter().any(|e| {
            e.kind == EntryKind::File && e.links.is_some_and(|n| n > 1) && e.identity.is_some()
        });
        let mut changes = Changes::default();
        // Rebuild only the sibling links for this directory.
        self.nodes[id as usize].first_child = NONE;
        for e in entries {
            let old = existing.remove(&e.name);
            if let Some(old) = old
                && self.nodes[old as usize].kind == e.kind
            {
                let head = self.nodes[id as usize].first_child;
                let (was_complete, was_own_complete, changed_directory_stamp) = {
                    let n = &mut self.nodes[old as usize];
                    let was_complete = n.complete;
                    let was_own_complete = n.own_complete;
                    let identity_changed = n.identity != e.identity;
                    let preserve_identity_only = identity_changed
                        && n.modified_ns == e.modified_ns
                        && historical_identity_only.contains(&e.name);
                    let changed_directory_stamp = e.kind == EntryKind::Directory
                        && (n.modified_ns != e.modified_ns
                            || (identity_changed && !preserve_identity_only));
                    let changed = n.modified_ns != e.modified_ns
                        || identity_changed
                        || (e.kind == EntryKind::File
                            && (Some(n.logical) != e.logical
                                || n.allocated != e.allocated
                                || n.link_identity != e.links.filter(|v| *v > 1).and(e.identity)));
                    if changed {
                        changes.modified += 1;
                    }
                    if changed_directory_stamp {
                        n.own_complete = false;
                        n.complete = false;
                        if n.aggregate_generation.take().is_some() {
                            n.logical = 0;
                            n.allocated = Some(0);
                        }
                    }
                    if e.kind == EntryKind::File {
                        n.logical = e.logical.unwrap_or(0);
                        n.allocated = e.allocated;
                        n.link_identity = if e.links.is_some_and(|v| v > 1) {
                            e.identity
                        } else {
                            None
                        };
                    }
                    n.identity = e.identity;
                    n.modified_ns = e.modified_ns;
                    if e.kind == EntryKind::Directory {
                        if preserve_identity_only {
                            n.identity_epoch = IDENTITY_EPOCH_REBOUND;
                        } else if n.identity_epoch != IDENTITY_EPOCH_REBOUND {
                            n.identity_epoch = current_epoch;
                        }
                    }
                    n.next_sibling = head;
                    (was_complete, was_own_complete, changed_directory_stamp)
                };
                self.nodes[id as usize].first_child = old;
                if changed_directory_stamp {
                    self.trace_complete_transition(
                        old,
                        was_complete,
                        was_own_complete,
                        "Index::refresh_listing",
                        "directory_identity_or_modified_time_changed",
                    );
                }
            } else {
                if let Some(old) = old {
                    changes.removed += self.remove_subtree(old);
                }
                let node = Node {
                    name: e.name.clone(),
                    parent: id,
                    first_child: NONE,
                    next_sibling: NONE,
                    kind: e.kind,
                    logical: if e.kind == EntryKind::File {
                        e.logical.unwrap_or(0)
                    } else {
                        0
                    },
                    allocated: if e.kind == EntryKind::Directory {
                        Some(0)
                    } else {
                        e.allocated
                    },
                    modified_ns: e.modified_ns,
                    counted: true,
                    complete: e.kind != EntryKind::Directory,
                    own_complete: e.kind != EntryKind::Directory,
                    verified_at: None,
                    aggregate_generation: None,
                    link_identity: if e.links.is_some_and(|v| v > 1) {
                        e.identity
                    } else {
                        None
                    },
                    identity: e.identity,
                    identity_epoch: if e.kind == EntryKind::Directory {
                        current_epoch
                    } else {
                        0
                    },
                };
                self.insert_node(id, node);
                changes.added += 1;
            }
        }
        for old in existing.into_values() {
            changes.removed += self.remove_subtree(old);
        }
        self.nodes[id as usize].own_complete = true;
        self.nodes[id as usize].verified_at = Some(at);
        self.recompute_ancestors(id);
        Ok(changes)
    }

    pub fn replace_branch(
        &mut self,
        path: &Path,
        branch: &Index,
        at: u64,
        limit: usize,
    ) -> io::Result<Changes> {
        let id = self
            .find(path)
            .ok_or_else(|| io::Error::other("unknown directory"))?;
        if self.nodes[id as usize].kind != EntryKind::Directory {
            return Err(io::Error::other("not a directory"));
        }
        let mut depths = vec![(0, path.components().count())];
        while let Some((node, depth)) = depths.pop() {
            if depth > 256 {
                return Err(io::Error::other("depth limit"));
            }
            let mut child = branch.nodes[node as usize].first_child;
            while child != NONE {
                depths.push((child, depth + 1));
                child = branch.nodes[child as usize].next_sibling;
            }
        }
        let old_count = self.subtree_count(id) - 1;
        if self.active_len() - old_count + branch.active_len() - 1 > limit {
            return Err(io::Error::other("index limit"));
        }
        let changes = self.compare_branch(id, branch);
        let mut child = self.nodes[id as usize].first_child;
        self.nodes[id as usize].first_child = NONE;
        while child != NONE {
            let next = self.nodes[child as usize].next_sibling;
            self.remove_subtree(child);
            child = next;
        }
        let was_complete = self.nodes[id as usize].complete;
        let was_own_complete = self.nodes[id as usize].own_complete;
        self.nodes[id as usize].logical = branch.nodes[0].logical;
        self.nodes[id as usize].allocated = branch.nodes[0].allocated;
        self.nodes[id as usize].complete = branch.nodes[0].complete;
        self.nodes[id as usize].own_complete = branch.nodes[0].own_complete;
        self.nodes[id as usize].aggregate_generation = branch.nodes[0].aggregate_generation;
        self.nodes[id as usize].verified_at = Some(at);
        self.trace_complete_transition(
            id,
            was_complete,
            was_own_complete,
            "Index::replace_branch",
            "replacement_branch_incomplete",
        );
        let mut pending = vec![(0, id)];
        while let Some((old, new)) = pending.pop() {
            let mut c = branch.nodes[old as usize].first_child;
            while c != NONE {
                let n = &branch.nodes[c as usize];
                let mut copy = n.clone();
                copy.verified_at = (copy.kind == EntryKind::Directory).then_some(at);
                let added = self.insert_node(new, copy);
                pending.push((c, added));
                c = n.next_sibling;
            }
        }
        self.recompute_ancestors(id);
        Ok(changes)
    }

    fn compare_branch(&self, root: NodeId, branch: &Index) -> Changes {
        let mut changes = Changes::default();
        let mut pending = vec![(root, 0)];
        while let Some((old, new)) = pending.pop() {
            let mut children = HashMap::new();
            let mut c = self.nodes[old as usize].first_child;
            while c != NONE {
                children.insert(&self.nodes[c as usize].name, c);
                c = self.nodes[c as usize].next_sibling;
            }
            let mut c = branch.nodes[new as usize].first_child;
            while c != NONE {
                let n = &branch.nodes[c as usize];
                if let Some(id) = children.remove(&n.name) {
                    let previous = &self.nodes[id as usize];
                    if previous.kind == n.kind {
                        if previous.modified_ns != n.modified_ns
                            || previous.identity != n.identity
                            || (n.kind == EntryKind::File
                                && (previous.logical != n.logical
                                    || previous.allocated != n.allocated
                                    || previous.link_identity != n.link_identity))
                        {
                            changes.modified += 1;
                        }
                        if n.kind == EntryKind::Directory {
                            pending.push((id, c));
                        }
                    } else {
                        changes.removed += self.subtree_count(id) as u64;
                        changes.added += branch.subtree_count(c) as u64;
                    }
                } else {
                    changes.added += branch.subtree_count(c) as u64;
                }
                c = n.next_sibling;
            }
            for id in children.into_values() {
                changes.removed += self.subtree_count(id) as u64;
            }
        }
        changes
    }

    fn subtree_count(&self, id: NodeId) -> usize {
        let mut count = 0;
        let mut pending = vec![id];
        while let Some(id) = pending.pop() {
            count += 1;
            let mut c = self.nodes[id as usize].first_child;
            while c != NONE {
                pending.push(c);
                c = self.nodes[c as usize].next_sibling;
            }
        }
        count
    }

    pub(crate) fn recompute(&mut self) {
        let mut order = vec![0];
        let mut seen = HashSet::new();
        let mut pos = 0;
        while pos < order.len() {
            let id = order[pos];
            let (was_complete, was_own_complete, mut c) = {
                let n = &mut self.nodes[id as usize];
                let was_complete = n.complete;
                let was_own_complete = n.own_complete;
                n.complete = n.own_complete;
                if n.kind == EntryKind::Directory && n.aggregate_generation.is_none() {
                    n.logical = 0;
                    n.allocated = Some(0);
                }
                n.counted = n.link_identity.is_none_or(|identity| seen.insert(identity));
                (was_complete, was_own_complete, n.first_child)
            };
            while c != NONE {
                order.push(c);
                c = self.nodes[c as usize].next_sibling;
            }
            self.trace_complete_transition(
                id,
                was_complete,
                was_own_complete,
                "Index::recompute",
                "own_directory_incomplete",
            );
            pos += 1;
        }
        for &id in order.iter().skip(1).rev() {
            let n = &self.nodes[id as usize];
            let (parent, logical, allocated, complete, counted) =
                (n.parent, n.logical, n.allocated, n.complete, n.counted);
            let parent_id = parent;
            let p = &mut self.nodes[parent as usize];
            let was_complete = p.complete;
            let was_own_complete = p.own_complete;
            if counted {
                if let Some(sum) = p.logical.checked_add(logical) {
                    p.logical = sum;
                } else {
                    p.logical = u64::MAX;
                    p.complete = false;
                }
                p.allocated = p
                    .allocated
                    .and_then(|a| allocated.and_then(|b| a.checked_add(b)));
            }
            p.complete &= complete;
            let _ = p;
            self.trace_complete_transition(
                parent_id,
                was_complete,
                was_own_complete,
                "Index::recompute",
                "incomplete_descendant_or_size_overflow",
            );
        }
    }

    fn recompute_ancestors(&mut self, mut id: NodeId) {
        let aggregate_started =
            crate::filesystem::cache::performance_trace_enabled().then(std::time::Instant::now);
        // Hardlinks can move accounting between unrelated branches.
        if self.has_links {
            self.recompute();
            if let Some(started) = aggregate_started {
                crate::filesystem::cache::performance_trace_event(
                    "aggregate_recompute",
                    format_args!(
                        "strategy=hardlinks_global duration_us={}",
                        started.elapsed().as_micros()
                    ),
                );
            }
            return;
        }
        while id != NONE {
            let n = &self.nodes[id as usize];
            let (mut logical, mut allocated) = if n.aggregate_generation.is_some() {
                (n.logical, n.allocated)
            } else {
                (0, Some(0))
            };
            let mut complete = n.own_complete;
            let mut child = n.first_child;
            while child != NONE {
                let c = &self.nodes[child as usize];
                if c.counted {
                    if let Some(sum) = logical.checked_add(c.logical) {
                        logical = sum;
                    } else {
                        logical = u64::MAX;
                        complete = false;
                    }
                    allocated = allocated.and_then(|a| c.allocated.and_then(|b| a.checked_add(b)));
                }
                complete &= c.complete;
                child = c.next_sibling;
            }
            let n = &mut self.nodes[id as usize];
            let was_complete = n.complete;
            let was_own_complete = n.own_complete;
            n.logical = logical;
            n.allocated = allocated;
            n.complete = complete;
            let parent = n.parent;
            let _ = n;
            self.trace_complete_transition(
                id,
                was_complete,
                was_own_complete,
                "Index::recompute_ancestors",
                "incomplete_descendant_or_size_overflow",
            );
            id = parent;
        }
        if let Some(started) = aggregate_started {
            crate::filesystem::cache::performance_trace_event(
                "aggregate_recompute",
                format_args!(
                    "strategy=ancestor_chain duration_us={}",
                    started.elapsed().as_micros()
                ),
            );
        }
    }

    pub(crate) fn mark_verified(&mut self, at: u64) {
        for n in &mut self.nodes {
            if n.kind == EntryKind::Directory && n.own_complete {
                n.verified_at = Some(at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::FileIdentity;

    fn file(name: &str, size: u64) -> Entry {
        Entry {
            name: name.into(),
            kind: EntryKind::File,
            logical: Some(size),
            allocated: Some(size),
            identity: Some(FileIdentity { volume: 1, file: 7 }),
            links: Some(2),
            modified_ns: Some(1),
        }
    }

    #[test]
    fn rejects_duplicates_and_limits_before_mutating() {
        let mut index = Index::new("root".into());
        let path = Path::new("");
        assert!(
            index
                .refresh_listing(path, &[file("a", 5), file("a", 5)], 1, 10)
                .is_err()
        );
        assert!(index.refresh_listing(path, &[file("a", 5)], 1, 1).is_err());
        assert!(
            index
                .refresh_listing(Path::new("../escape"), &[], 1, 10)
                .is_err()
        );
        assert_eq!(index.active_len(), 1);
    }

    #[test]
    fn hardlinks_remain_deduplicated_after_removal() {
        let mut index = Index::new("root".into());
        index
            .refresh_listing(Path::new(""), &[file("a", 5), file("b", 5)], 1, 10)
            .unwrap();
        assert_eq!(index.nodes[0].logical, 5);
        index
            .refresh_listing(Path::new(""), &[file("b", 5)], 2, 10)
            .unwrap();
        assert_eq!(index.nodes[0].logical, 5);
    }

    #[test]
    fn small_delta_matches_full_listing() {
        let mut index = Index::new("root".into());
        let root = Path::new("");
        index
            .refresh_listing(root, &[file("a", 5), file("b", 5)], 1, 10)
            .unwrap();
        let mut replacement = file("c", 9);
        replacement.links = None;
        replacement.identity = None;
        index
            .apply_small_delta_preserving_identity_only_changes(
                root,
                &["a".into()],
                &[replacement],
                2,
                &HashSet::new(),
                0,
            )
            .unwrap();
        assert_eq!(index.nodes[0].logical, 14);
        assert!(index.find(Path::new("a")).is_none());
        assert!(index.find(Path::new("c")).is_some());
        assert!(
            index
                .apply_small_delta_preserving_identity_only_changes(
                    root,
                    &["..".into()],
                    &[],
                    3,
                    &HashSet::new(),
                    0,
                )
                .is_err()
        );
        assert_eq!(index.nodes[0].logical, 14);
    }

    fn directory(name: &str, modified_ns: u64) -> Entry {
        Entry {
            name: name.into(),
            kind: EntryKind::Directory,
            logical: None,
            allocated: None,
            identity: Some(FileIdentity {
                volume: 1,
                file: modified_ns,
            }),
            links: None,
            modified_ns: Some(modified_ns),
        }
    }

    #[test]
    fn changed_child_directory_invalidates_aggregate_completion() {
        let root = Path::new("");
        let mut index = Index::new("root".into());
        index
            .refresh_listing(root, &[directory("child", 1)], 1, 10)
            .unwrap();
        let child = index.find(Path::new("child")).unwrap();
        index.nodes[child as usize].own_complete = true;
        index.nodes[child as usize].complete = true;
        index.nodes[0].complete = true;

        index
            .apply_small_delta_preserving_identity_only_changes(
                root,
                &[],
                &[directory("child", 2)],
                2,
                &HashSet::new(),
                0,
            )
            .unwrap();
        assert!(!index.nodes[child as usize].own_complete);
        assert!(!index.nodes[child as usize].complete);
        assert!(!index.nodes[0].complete);

        index.nodes[child as usize].own_complete = true;
        index.nodes[child as usize].complete = true;
        index.nodes[0].complete = true;
        index
            .refresh_listing(root, &[directory("child", 3)], 3, 10)
            .unwrap();
        assert!(!index.nodes[child as usize].own_complete);
        assert!(!index.nodes[child as usize].complete);
        assert!(!index.nodes[0].complete);
    }

    #[test]
    fn diagnostic_identity_only_change_clears_a_persisted_aggregate() {
        let root = Path::new("");
        let mut index = Index::new("root".into());
        index
            .refresh_listing(root, &[directory("game", 1)], 1, 10)
            .unwrap();
        let game = index.find(Path::new("game")).unwrap();
        index.nodes[game as usize].own_complete = true;
        index.nodes[game as usize].complete = true;
        index.nodes[game as usize].aggregate_generation = Some(7);
        index.nodes[game as usize].logical = 28 * 1024 * 1024;
        index.nodes[game as usize].allocated = Some(29_056 * 1024);
        index.nodes[0].complete = true;

        let mut same_metadata_new_identity = directory("game", 1);
        same_metadata_new_identity.identity = Some(FileIdentity { volume: 1, file: 2 });
        index
            .refresh_listing(root, &[same_metadata_new_identity], 2, 10)
            .unwrap();

        let game = &index.nodes[game as usize];
        assert!(!game.own_complete);
        assert!(!game.complete);
        assert_eq!(game.aggregate_generation, None);
        assert_eq!(game.logical, 0);
        assert_eq!(game.allocated, Some(0));
        assert!(!index.nodes[0].complete);
    }

    #[test]
    fn explicitly_approved_historical_identity_reassignment_preserves_aggregate() {
        let root = Path::new("");
        let mut index = Index::new("root".into());
        index
            .refresh_listing(root, &[directory("game", 1)], 1, 10)
            .unwrap();
        let game_id = index.find(Path::new("game")).unwrap();
        {
            let game = &mut index.nodes[game_id as usize];
            game.own_complete = false;
            game.complete = false;
            game.aggregate_generation = Some(42);
            game.logical = 28 * 1024 * 1024;
            game.allocated = Some(29_056 * 1024);
        }
        let mut observed = directory("game", 1);
        observed.identity = Some(FileIdentity {
            volume: 1,
            file: 99,
        });
        let approved = [OsString::from("game")].into_iter().collect();
        index
            .refresh_listing_preserving_identity_only_changes(
                root,
                &[observed],
                2,
                10,
                &approved,
                7,
            )
            .unwrap();

        let game = &index.nodes[game_id as usize];
        assert_eq!(
            game.identity,
            Some(FileIdentity {
                volume: 1,
                file: 99
            })
        );
        assert_eq!(game.identity_epoch, super::super::IDENTITY_EPOCH_REBOUND);
        assert!(!game.own_complete);
        assert!(!game.complete);
        assert_eq!(game.aggregate_generation, Some(42));
        assert_eq!(game.logical, 28 * 1024 * 1024);
        assert_eq!(game.allocated, Some(29_056 * 1024));

        let same_observation = index.observed_entry(Path::new("game")).unwrap();
        index
            .refresh_listing_preserving_identity_only_changes(
                root,
                &[same_observation],
                3,
                10,
                &HashSet::new(),
                1,
            )
            .unwrap();
        let game = &index.nodes[game_id as usize];
        assert_eq!(game.identity_epoch, super::super::IDENTITY_EPOCH_REBOUND);
        assert_eq!(game.aggregate_generation, Some(42));

        let mut changed_again = directory("game", 1);
        changed_again.identity = Some(FileIdentity {
            volume: 1,
            file: 100,
        });
        index
            .refresh_listing_preserving_identity_only_changes(
                root,
                &[changed_again],
                4,
                10,
                &HashSet::new(),
                1,
            )
            .unwrap();
        assert_eq!(index.nodes[game_id as usize].aggregate_generation, None);
        assert_eq!(index.nodes[game_id as usize].logical, 0);
    }

    #[test]
    fn diagnostic_identity_offsets_do_not_preserve_aggregate_by_arithmetic_pattern() {
        let root = Path::new("");
        let mut index = Index::new("root".into());
        index
            .refresh_listing(
                root,
                &[directory("ports", 1), directory("bezels", 1)],
                1,
                16,
            )
            .unwrap();
        for (path, identity) in [
            (
                Path::new("ports"),
                FileIdentity {
                    volume: 1,
                    file: 17_436,
                },
            ),
            (
                Path::new("bezels"),
                FileIdentity {
                    volume: 1,
                    file: 11_745,
                },
            ),
        ] {
            let id = index.find(path).unwrap();
            index.nodes[id as usize].own_complete = true;
            index.nodes[id as usize].complete = true;
            index.nodes[id as usize].aggregate_generation = Some(9);
            index.nodes[id as usize].logical = 12 * 1024 * 1024;
            index.nodes[id as usize].allocated = Some(13 * 1024 * 1024);
            index.nodes[id as usize].identity = Some(identity);
        }
        index.nodes[0].complete = true;

        // Distinct observed offsets are evidence of volatility, not a rule for
        // translating one session's identity into another session's identity.
        let mut entries = vec![directory("ports", 1), directory("bezels", 1)];
        entries[0].identity = Some(FileIdentity {
            volume: 1,
            file: 34_872,
        });
        entries[1].identity = Some(FileIdentity {
            volume: 1,
            file: 6_059,
        });
        index.refresh_listing(root, &entries, 3, 16).unwrap();
        for name in ["ports", "bezels"] {
            let id = index.find(Path::new(name)).unwrap();
            assert!(!index.nodes[id as usize].complete);
            assert_eq!(index.nodes[id as usize].aggregate_generation, None);
            assert_eq!(index.nodes[id as usize].logical, 0);
        }
    }

    #[test]
    fn diagnostic_real_file_size_change_is_applied_even_with_identity_change() {
        let root = Path::new("");
        let mut index = Index::new("root".into());
        index
            .refresh_listing(root, &[directory("game", 1)], 1, 16)
            .unwrap();
        index
            .refresh_listing(Path::new("game"), &[file("data.bin", 4)], 2, 16)
            .unwrap();
        let game = index.find(Path::new("game")).unwrap();
        index.nodes[game as usize].own_complete = true;
        index.nodes[game as usize].complete = true;
        index.nodes[0].complete = true;

        let mut changed_file = file("data.bin", 8);
        changed_file.identity = Some(FileIdentity {
            volume: 1,
            file: 99,
        });
        index
            .refresh_listing(Path::new("game"), &[changed_file], 4, 16)
            .unwrap();

        let file_id = index.find(Path::new("game/data.bin")).unwrap();
        assert_eq!(index.nodes[file_id as usize].logical, 8);
        assert_eq!(index.nodes[file_id as usize].allocated, Some(8));
        assert_eq!(index.nodes[game as usize].logical, 8);
        assert!(index.nodes[game as usize].complete);
        assert_eq!(index.nodes[game as usize].aggregate_generation, None);
    }

    #[test]
    fn diagnostic_identity_change_does_not_hide_a_real_type_replacement() {
        let root = Path::new("");
        let mut index = Index::new("root".into());
        index
            .refresh_listing(root, &[directory("slot", 1)], 1, 16)
            .unwrap();
        index
            .refresh_listing(Path::new("slot"), &[file("old.bin", 4)], 2, 16)
            .unwrap();

        let mut replacement = file("slot", 7);
        replacement.identity = Some(FileIdentity {
            volume: 1,
            file: 44,
        });
        index.refresh_listing(root, &[replacement], 3, 16).unwrap();

        let slot = index.find(Path::new("slot")).unwrap();
        assert_eq!(index.nodes[slot as usize].kind, EntryKind::File);
        assert_eq!(index.nodes[slot as usize].logical, 7);
        assert_eq!(index.nodes[0].logical, 7);
        assert!(index.find(Path::new("slot/old.bin")).is_none());
        assert!(index.validate_structure());
    }

    #[test]
    #[ignore = "diagnostic benchmark, run explicitly with --release -- --ignored --nocapture"]
    fn diagnostic_benchmark_identity_only_listing_refresh() {
        use std::time::Instant;

        for count in [1_000_usize, 10_000, 75_000, 100_000] {
            let mut index = Index::new("root".into());
            let entries = |offset: u64| {
                (0..count)
                    .map(|i| Entry {
                        name: format!("entry-{i:06}.dat").into(),
                        kind: EntryKind::Directory,
                        logical: None,
                        allocated: None,
                        identity: Some(FileIdentity {
                            volume: 1,
                            file: i as u64 + offset,
                        }),
                        links: None,
                        modified_ns: Some(1),
                    })
                    .collect::<Vec<_>>()
            };
            let first = entries(1);
            let second = entries(count as u64 + 1);
            index
                .refresh_listing(Path::new(""), &first, 1, count + 10)
                .unwrap();
            for node in index.nodes.iter_mut().skip(1) {
                node.own_complete = true;
                node.complete = true;
                node.aggregate_generation = Some(5);
                node.logical = 28 * 1024 * 1024;
                node.allocated = Some(29_056 * 1024);
            }
            let approved: HashSet<_> = second.iter().map(|entry| entry.name.clone()).collect();
            for sample in 0..5 {
                let mut regular = index.clone();
                let started = Instant::now();
                regular
                    .refresh_listing(Path::new(""), &second, sample + 2, count + 10)
                    .unwrap();
                println!(
                    "BENCH scenario=identity-regular nodes={} sample={} refresh_us={}",
                    regular.nodes.len(),
                    sample + 1,
                    started.elapsed().as_micros()
                );

                let mut policy = index.clone();
                let started = Instant::now();
                policy
                    .refresh_listing_preserving_identity_only_changes(
                        Path::new(""),
                        &second,
                        sample + 2,
                        count + 10,
                        &approved,
                        1,
                    )
                    .unwrap();
                println!(
                    "BENCH scenario=identity-volatile-policy nodes={} sample={} refresh_us={}",
                    policy.nodes.len(),
                    sample + 1,
                    started.elapsed().as_micros()
                );
            }
        }
    }

    #[test]
    fn ports_view_recompute_isolated_from_persistent_sibling_state() {
        let mut persistent = Index::new("root".into());
        persistent
            .refresh_listing(Path::new(""), &[directory("ports", 1)], 1, 32)
            .unwrap();
        persistent
            .refresh_listing(
                Path::new("ports"),
                &[directory("game", 2), directory("unvisited", 3)],
                2,
                32,
            )
            .unwrap();
        persistent
            .refresh_listing(Path::new("ports/game"), &[file("data.rom", 10)], 3, 32)
            .unwrap();
        persistent
            .refresh_listing(
                Path::new("ports/unvisited"),
                &[file("other.rom", 20)],
                4,
                32,
            )
            .unwrap();
        let sibling = persistent.find(Path::new("ports/unvisited")).unwrap();
        let sibling_before = (
            persistent.nodes[sibling as usize].logical,
            persistent.nodes[sibling as usize].complete,
            persistent.nodes[sibling as usize].aggregate_generation,
        );

        let mut detailed = Index::new("game".into());
        detailed
            .refresh_listing(Path::new(""), &[file("data.rom", 11)], 5, 32)
            .unwrap();
        let mut composite = persistent.clone();
        composite
            .replace_branch(Path::new("ports/game"), &detailed, 6, 32)
            .unwrap();

        let persistent_sibling = persistent.find(Path::new("ports/unvisited")).unwrap();
        let composite_sibling = composite.find(Path::new("ports/unvisited")).unwrap();
        assert_eq!(
            (
                persistent.nodes[persistent_sibling as usize].logical,
                persistent.nodes[persistent_sibling as usize].complete,
                persistent.nodes[persistent_sibling as usize].aggregate_generation,
            ),
            sibling_before
        );
        assert_eq!(
            (
                composite.nodes[composite_sibling as usize].logical,
                composite.nodes[composite_sibling as usize].complete,
                composite.nodes[composite_sibling as usize].aggregate_generation,
            ),
            sibling_before
        );
        assert!(persistent.validate_structure());
        assert!(composite.validate_structure());
    }

    #[test]
    fn ports_composite_can_recompute_stale_sibling_without_mutating_persistent_index() {
        let mut persistent = Index::new("root".into());
        persistent
            .refresh_listing(Path::new(""), &[directory("ports", 1)], 1, 32)
            .unwrap();
        persistent
            .refresh_listing(
                Path::new("ports"),
                &[directory("game", 2), directory("unvisited", 3)],
                2,
                32,
            )
            .unwrap();
        persistent
            .refresh_listing(Path::new("ports/game"), &[file("data.rom", 10)], 3, 32)
            .unwrap();
        persistent
            .refresh_listing(
                Path::new("ports/unvisited"),
                &[file("other.rom", 20)],
                4,
                32,
            )
            .unwrap();
        let sibling = persistent.find(Path::new("ports/unvisited")).unwrap();
        // Diagnostic fixture for a stale aggregate status that a whole-index
        // hard-link recomputation can resolve while composing a Ports view.
        persistent.nodes[sibling as usize].own_complete = false;
        persistent.nodes[sibling as usize].complete = true;
        persistent.has_links = true;

        let mut detailed = Index::new("game".into());
        detailed
            .refresh_listing(Path::new(""), &[file("data.rom", 11)], 5, 32)
            .unwrap();
        let mut composite = persistent.clone();
        composite
            .replace_branch(Path::new("ports/game"), &detailed, 6, 32)
            .unwrap();

        let persistent_sibling = persistent.find(Path::new("ports/unvisited")).unwrap();
        let composite_sibling = composite.find(Path::new("ports/unvisited")).unwrap();
        assert!(persistent.nodes[persistent_sibling as usize].complete);
        assert!(!composite.nodes[composite_sibling as usize].complete);
        assert!(!composite.nodes[composite_sibling as usize].own_complete);
        assert!(persistent.validate_structure());
        assert!(composite.validate_structure());
    }
}
