//! Fixture generator and scan worker for scripts/scan-bench.ps1.
use retrotree::filesystem::scanner::{ScanLimits, start_scan};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

fn prepare(base: &Path) -> io::Result<()> {
    // The caller creates a fresh, unique base directory.
    for count in [1_000, 10_000, 100_000] {
        let root = base.join(count.to_string());
        fs::create_dir(&root)?;
        let mut deep = root.clone();
        for i in 0..24 {
            deep.push(format!("level_{i:02}"));
            fs::create_dir(&deep)?;
        }
        for group in 0..100 {
            let dir = if group % 2 == 0 { &root } else { &deep }.join(format!("group_{group:03}"));
            fs::create_dir(&dir)?;
            for i in (group..count).step_by(100) {
                let name = format!("game_{i:08}_{}_{}.rom", "long_name_".repeat(8), i % 17);
                let file = fs::File::create_new(dir.join(name))?;
                file.set_len([0, 1, 512, 4096, 16384][i % 5])?;
            }
        }
    }
    Ok(())
}

fn run(root: PathBuf) -> io::Result<()> {
    for phase in ["initial", "repeat_1", "repeat_2", "cancel"] {
        println!("READY {phase}");
        io::stdout().flush()?;
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        if line.trim() != "go" {
            return Err(io::Error::other("missing benchmark handshake"));
        }
        let start = Instant::now();
        let handle = start_scan(root.clone(), ScanLimits::default())?;
        let cancel_start = if phase == "cancel" {
            thread::sleep(Duration::from_millis(2));
            let at = Instant::now();
            handle.cancel();
            Some(at)
        } else {
            None
        };
        let result = handle.wait()?;
        let cancel_ms = cancel_start.map_or(0.0, |at| at.elapsed().as_secs_f64() * 1000.0);
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        let memory = result.index.memory_usage();
        println!(
            "{{\"phase\":\"{phase}\",\"status\":\"{:?}\",\"elapsed_ms\":{ms:.3},\"cancel_ms\":{cancel_ms:.3},\"entries\":{},\"node_bytes\":{},\"name_bytes\":{}}}",
            result.status,
            result.progress.entries,
            memory.node_capacity_bytes,
            memory.name_capacity_bytes
        );
        io::stdout().flush()?;
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mode = args.next().unwrap_or_default();
    let path = PathBuf::from(
        args.next()
            .ok_or_else(|| io::Error::other("missing path"))?,
    );
    if mode == "prepare" {
        prepare(&path)
    } else if mode == "run" {
        run(path)
    } else {
        Err(io::Error::other("expected prepare or run"))
    }
}
