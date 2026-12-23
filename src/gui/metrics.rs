use retrotree::filesystem::index::{Index, NONE, NodeId};
use retrotree::storage::EntryKind;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Metric {
    #[default]
    Logical,
    Physical,
    Difference,
}

impl Metric {
    pub fn label(self) -> &'static str {
        match self {
            Self::Logical => "Lógico",
            Self::Physical => "Físico",
            Self::Difference => "Diferencia absoluta",
        }
    }
}

#[derive(Default)]
pub struct Metrics {
    pub metric: Metric,
    differences: Vec<u64>,
}

impl Metrics {
    pub fn select(&mut self, metric: Metric, index: &Index) -> bool {
        if metric != Metric::Logical
            && (index.nodes()[0].allocated.is_none() || !index.nodes()[0].complete)
        {
            return false;
        }
        let differences = if metric == Metric::Difference {
            let Some(values) = differences(index) else {
                return false;
            };
            values
        } else {
            Vec::new()
        };
        self.metric = metric;
        self.differences = differences;
        true
    }

    pub fn weight(&self, index: &Index, id: NodeId) -> u64 {
        let node = &index.nodes()[id as usize];
        if !node.counted {
            return 0;
        }
        match self.metric {
            Metric::Logical => node.logical,
            Metric::Physical => node.allocated.unwrap_or(0),
            Metric::Difference => self.differences.get(id as usize).copied().unwrap_or(0),
        }
    }
}

/// Sum absolute per-file differences so positive and negative differences cannot
/// cancel in a directory's area. Follow active links because slots can be reused.
fn differences(index: &Index) -> Option<Vec<u64>> {
    let nodes = index.nodes();
    let mut order = vec![0];
    let mut cursor = 0;
    while cursor < order.len() {
        let mut child = nodes[order[cursor] as usize].first_child;
        while child != NONE {
            order.push(child);
            child = nodes[child as usize].next_sibling;
        }
        cursor += 1;
    }
    let mut values = vec![0u64; nodes.len()];
    for id in order.into_iter().rev() {
        let n = &nodes[id as usize];
        if !n.counted {
            continue;
        }
        if n.kind == EntryKind::File {
            values[id as usize] = n.allocated?.abs_diff(n.logical);
        }
        if n.parent != NONE {
            let value = values[id as usize];
            let parent = &mut values[n.parent as usize];
            *parent = parent.checked_add(value)?;
        }
    }
    Some(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use retrotree::filesystem::scanner::{ScanLimits, spawn_scan};
    use retrotree::storage::{DirectoryReader, Entry, StorageAdapter};
    use std::{io, path::Path};

    struct Fixture(bool);
    struct Reader(std::vec::IntoIter<Entry>);
    impl DirectoryReader for Reader {
        fn next_entry(&mut self) -> io::Result<Option<Entry>> {
            Ok(self.0.next())
        }
    }
    impl StorageAdapter for Fixture {
        fn open_directory(&self, _: &Path) -> io::Result<Box<dyn DirectoryReader>> {
            let entries = [("a", 128), ("b", 72)]
                .into_iter()
                .map(|(name, allocated)| Entry {
                    name: name.into(),
                    kind: EntryKind::File,
                    logical: Some(100),
                    allocated: self.0.then_some(allocated),
                    identity: None,
                    links: None,
                    modified_ns: None,
                })
                .collect::<Vec<_>>();
            Ok(Box::new(Reader(entries.into_iter())))
        }
    }
    fn index(physical: bool) -> Index {
        spawn_scan("fixture".into(), ScanLimits::default(), move || {
            Ok(Box::new(Fixture(physical)))
        })
        .unwrap()
        .wait()
        .unwrap()
        .index
    }
    #[test]
    fn differences_do_not_cancel_and_unknown_is_rejected() {
        let index = index(true);
        let mut metrics = Metrics::default();
        assert!(metrics.select(Metric::Difference, &index));
        assert_eq!(metrics.weight(&index, 0), 56);
        assert!(metrics.select(Metric::Physical, &index));
        assert_eq!(metrics.weight(&index, 0), 200);
        let unknown = self::index(false);
        assert!(!metrics.select(Metric::Difference, &unknown));
        assert!(!metrics.select(Metric::Physical, &unknown));
    }
}
