//! Geometry and navigation benchmark over the real cached index.
use retrotree::browser::Browser;
use retrotree::filesystem::cache;
use retrotree::filesystem::scanner::ScanProgress;
use retrotree::storage::EntryKind;
use retrotree::treemap::{self, Direction, Rect, Target};
use std::path::PathBuf;
use std::sync::{Mutex, atomic::AtomicBool};
use std::time::Instant;

#[cfg(windows)]
fn memory() -> (usize, usize) {
    use windows_sys::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    // Current-process pseudo-handle and a correctly sized output buffer.
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut m,
            size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
    };
    assert_ne!(ok, 0);
    (m.WorkingSetSize, m.PeakWorkingSetSize)
}
#[cfg(target_os = "linux")]
fn memory() -> (usize, usize) {
    let s = std::fs::read_to_string("/proc/self/status").expect("process status");
    let read = |key| {
        s.lines()
            .find_map(|l| l.strip_prefix(key))
            .and_then(|s| s.split_whitespace().next())
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0)
            * 1024
    };
    (read("VmRSS:"), read("VmHWM:"))
}
#[cfg(not(any(windows, target_os = "linux")))]
fn memory() -> (usize, usize) {
    (0, 0)
}
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(args.next().ok_or("root")?);
    let dir = PathBuf::from(args.next().ok_or("cache")?);
    let session = cache::open(
        &root,
        &dir,
        false,
        &AtomicBool::new(false),
        &Mutex::<ScanProgress>::default(),
    )?;
    let (baseline, _) = memory();
    let index = &session.index;
    let index_memory = index.memory_usage();
    let estimated_index_bytes = index_memory
        .node_capacity_bytes
        .saturating_add(index_memory.name_capacity_bytes);
    // Arc snapshots share the cached index. A writer clones it once on the first
    // COW mutation while the UI retains the previous generation.
    let cow_copy_bytes = estimated_index_bytes;
    let ids = treemap::children(index, 0);
    let bounds = Rect {
        x: 0,
        y: 0,
        w: 634,
        h: 310,
    };
    let start = Instant::now();
    let blocks = treemap::layout(index, &ids, bounds, 2);
    let initial = ms(start);
    let (resident, peak) = memory();
    let start = Instant::now();
    let deeper = treemap::layout(index, &ids, bounds, 3);
    let depth = ms(start);
    let start = Instant::now();
    let mut current = 0;
    for i in 0..1000 {
        if let Some(n) = treemap::neighbor(
            &blocks,
            current,
            if i % 2 == 0 {
                Direction::Right
            } else {
                Direction::Left
            },
        ) {
            current = n;
        }
    }
    let nav = ms(start) / 1000.0;
    let group = blocks
        .iter()
        .find_map(|b| match &b.target {
            Target::Other(ids) => Some(ids.as_slice()),
            _ => None,
        })
        .unwrap_or(&[]);
    let start = Instant::now();
    let expanded = treemap::layout_view(index, group, bounds, 2, true);
    let expand = ms(start);
    let mut browser = Browser::default();
    let folder = ids
        .iter()
        .copied()
        .find(|&id| index.nodes()[id as usize].kind == EntryKind::Directory);
    let start = Instant::now();
    if let Some(id) = folder {
        for _ in 0..100 {
            browser.enter(index, Target::Node(id));
            browser.back();
        }
    }
    let browse = ms(start) / 100.0;
    let flat: Vec<_> = index
        .nodes()
        .iter()
        .enumerate()
        .filter(|(_, n)| n.kind == EntryKind::File)
        .map(|(id, _)| id as u32)
        .collect();
    let start = Instant::now();
    let flat_blocks = treemap::layout(index, &flat, bounds, 2);
    let flat_ms = ms(start);
    let group = flat_blocks
        .iter()
        .find_map(|b| match &b.target {
            Target::Other(ids) => Some(ids.as_slice()),
            _ => None,
        })
        .unwrap_or(&[]);
    let start = Instant::now();
    let flat_expanded = treemap::layout_view(index, group, bounds, 2, true);
    let flat_expand_ms = ms(start);
    let (after, peak_after) = memory();
    println!(
        "{{\"flat_ms\":{flat_ms:.4},\"flat_expand_ms\":{flat_expand_ms:.4},\"flat_blocks\":{},\"flat_expanded_blocks\":{},\"initial_ms\":{initial:.4},\"depth_ms\":{depth:.4},\"navigation_ms\":{nav:.6},\"browse_ms\":{browse:.6},\"expand_ms\":{expand:.4},\"blocks\":{},\"depth_blocks\":{},\"expanded_blocks\":{},\"index_bytes_estimate\":{estimated_index_bytes},\"cow_copy_bytes_estimate\":{cow_copy_bytes},\"baseline_bytes\":{baseline},\"resident_bytes\":{resident},\"after_bytes\":{after},\"peak_bytes\":{},\"peak_after_bytes\":{peak_after}}}",
        flat_blocks.len(),
        flat_expanded.len(),
        blocks.len(),
        deeper.len(),
        expanded.len(),
        peak.max(peak_after)
    );
    Ok(())
}
