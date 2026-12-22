//! One process per scenario so the OS peak working set belongs to that scenario.
use retrotree::filesystem::cache;
use retrotree::filesystem::scanner::{ScanLimits, ScanProgress, start_scan};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, atomic::AtomicBool};
use std::time::{Duration, Instant};

#[cfg(windows)]
fn memory_bytes() -> io::Result<(usize, usize)> {
    use windows_sys::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // The pseudo-handle is valid for this process and the output has the declared size.
    if unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((counters.WorkingSetSize, counters.PeakWorkingSetSize))
}
#[cfg(target_os = "linux")]
fn memory_bytes() -> io::Result<(usize, usize)> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    let read = |key| {
        status
            .lines()
            .find_map(|l| l.strip_prefix(key))
            .and_then(|l| l.split_whitespace().next())
            .and_then(|s| s.parse::<usize>().ok())
            .map(|kb| kb * 1024)
            .ok_or_else(|| io::Error::other("memory unavailable"))
    };
    Ok((read("VmRSS:")?, read("VmHWM:")?))
}
#[cfg(not(any(windows, target_os = "linux")))]
fn memory_bytes() -> io::Result<(usize, usize)> {
    Err(io::Error::other("peak memory unavailable"))
}

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let scenario = args
        .next()
        .ok_or_else(|| io::Error::other("missing scenario"))?
        .to_string_lossy()
        .into_owned();
    let root = PathBuf::from(
        args.next()
            .ok_or_else(|| io::Error::other("missing root"))?,
    );
    let dir = PathBuf::from(
        args.next()
            .ok_or_else(|| io::Error::other("missing cache directory"))?,
    );
    let cancel = AtomicBool::new(false);
    let initial_bytes = memory_bytes()?.0;
    let resident_bytes;
    let progress = Mutex::<ScanProgress>::default();
    let elapsed;
    let mut cancel_ms = 0.0;
    let mut scan_ms = 0;
    let mut save_ms = 0;
    let mut bytes = 0;
    let mut written = 0;
    let entries;
    let node_bytes;
    let name_bytes;
    let mut status = String::from("complete");
    match scenario.as_str() {
        "initial" | "load" | "incremental" | "journal_load" | "journal_compacted" | "compact" => {
            let mut session = if matches!(scenario.as_str(), "incremental" | "compact") {
                Some(cache::open(&root, &dir, false, &cancel, &progress)?)
            } else {
                None
            };
            let start = Instant::now();
            let s = if let Some(s) = session.as_mut() {
                if scenario == "compact" {
                    s.compact(&cancel)?;
                } else {
                    s.update(Path::new("group_000"), false, &cancel, &progress)?;
                }
                s
            } else {
                session.insert(cache::open(&root, &dir, false, &cancel, &progress)?)
            };
            elapsed = start.elapsed().as_secs_f64() * 1000.0;
            scan_ms = s.scan_ms;
            save_ms = s.save_ms;
            bytes = s.disk_bytes;
            written = s.written_bytes;
            entries = s.consulted;
            let mem = s.index.memory_usage();
            node_bytes = mem.node_capacity_bytes;
            name_bytes = mem.name_capacity_bytes;
            resident_bytes = memory_bytes()?.0;
        }
        "journal_build" => {
            // The script creates this marker only inside its unique fixture.
            let marker = std::fs::read_to_string(root.join(".retrotree-journal-fixture"))?;
            if marker != root.to_string_lossy() {
                return Err(io::Error::other("invalid fixture marker"));
            }
            let owned = std::fs::File::create_new(root.join("owned-fixture.rom"))?;
            let mut s = cache::open(&root, &dir, false, &cancel, &progress)?;
            let start = Instant::now();
            for size in 1..=1000 {
                owned.set_len(size)?;
                s.update(Path::new(""), false, &cancel, &progress)?;
                written += s.written_bytes;
            }
            elapsed = start.elapsed().as_secs_f64() * 1000.0;
            bytes = s.disk_bytes;
            entries = s.consulted;
            let mem = s.index.memory_usage();
            node_bytes = mem.node_capacity_bytes;
            name_bytes = mem.name_capacity_bytes;
            resident_bytes = memory_bytes()?.0;
        }
        "full_root" | "full_branch" | "cancel" => {
            let path = if scenario == "full_branch" {
                root.join("group_000")
            } else {
                root
            };
            let start = Instant::now();
            let handle = start_scan(path, ScanLimits::default())?;
            let at = if scenario == "cancel" {
                std::thread::sleep(Duration::from_millis(2));
                let at = Instant::now();
                handle.cancel();
                Some(at)
            } else {
                None
            };
            let result = handle.wait()?;
            cancel_ms = at.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
            elapsed = start.elapsed().as_secs_f64() * 1000.0;
            entries = result.progress.entries;
            status = format!("{:?}", result.status);
            let mem = result.index.memory_usage();
            node_bytes = mem.node_capacity_bytes;
            name_bytes = mem.name_capacity_bytes;
            resident_bytes = memory_bytes()?.0;
        }
        _ => return Err(io::Error::other("unknown scenario")),
    }
    println!(
        "{{\"scenario\":\"{scenario}\",\"status\":\"{status}\",\"elapsed_ms\":{elapsed:.3},\"scan_ms\":{scan_ms},\"save_ms\":{save_ms},\"cancel_ms\":{cancel_ms:.3},\"cache_bytes\":{bytes},\"written_bytes\":{written},\"entries\":{entries},\"initial_bytes\":{initial_bytes},\"resident_bytes\":{resident_bytes},\"peak_bytes\":{},\"node_bytes\":{node_bytes},\"name_bytes\":{name_bytes}}}",
        memory_bytes()?.1
    );
    Ok(())
}
