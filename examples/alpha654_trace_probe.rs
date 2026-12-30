//! Local-only diagnostic probe for Alpha 6.5.5. All filesystem fixtures are
//! constrained to a fresh `target/*/roms` directory under this workspace.
use retrotree::filesystem::cache;
use retrotree::filesystem::scanner::ScanProgress;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn main() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(args.next().expect("root argument"));
    let count: usize = args
        .next()
        .expect("node-count argument")
        .to_string_lossy()
        .parse()
        .expect("node count must be an integer");
    let deep_ports = args
        .next()
        .expect("deep-ports argument")
        .to_string_lossy()
        .parse::<bool>()
        .expect("deep-ports must be true or false");
    let scenario = args
        .next()
        .expect("scenario argument")
        .to_string_lossy()
        .into_owned();
    let iterations: usize = args
        .next()
        .expect("iterations argument")
        .to_string_lossy()
        .parse()
        .expect("iterations must be an integer");
    if iterations == 0 || iterations > 100 {
        return Err(std::io::Error::other("iterations must be in 1..=100"));
    }

    let workspace_target = normalized_path(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .canonicalize()?,
    );
    let root = if root.is_absolute() {
        root
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(root)
    };
    let root = normalized_path(&root);
    if root
        .components()
        .any(|part| part == std::path::Component::ParentDir)
        || !root.starts_with(&workspace_target)
        || !root.file_name().is_some_and(|name| name == "roms")
    {
        return Err(std::io::Error::other(
            "benchmark fixtures must be under workspace target/*/roms",
        ));
    }
    if !matches!(scenario.as_str(), "unchanged" | "metadata" | "incomplete") {
        return Err(std::io::Error::other(
            "scenario must be unchanged, metadata, or incomplete",
        ));
    }

    let library = root.join("library");
    let package = root.join("ports").join("trace-probe");
    fs::create_dir_all(&library)?;
    fs::create_dir_all(package.join("save"))?;
    fs::create_dir_all(package.join("assets"))?;
    let existing = fs::read_dir(&library)?.count();
    if existing == 0 {
        for i in 0..count {
            fs::write(library.join(format!("entry-{i:06}.dat")), b"x")?;
        }
        fs::write(
            package.join("save").join("4m.dat"),
            vec![0_u8; 4 * 1024 * 1024],
        )?;
        fs::write(
            package.join("assets").join("8m.dat"),
            vec![0_u8; 8 * 1024 * 1024],
        )?;
        fs::write(root.join("trigger.dat"), b"x")?;
    } else if existing != count || !root.join("trigger.dat").is_file() {
        return Err(std::io::Error::other(
            "fixture is partial or has a different node count; use a fresh target directory",
        ));
    }
    let cache_dir = root.parent().expect("parent").join("cache");
    let cancel = AtomicBool::new(false);
    let progress = Mutex::new(ScanProgress::default());
    let open_started = Instant::now();
    let mut session = cache::open_with_options(
        Path::new(&root),
        Path::new(&cache_dir),
        false,
        deep_ports,
        &cancel,
        &progress,
    )?;
    let open_ms = open_started.elapsed().as_millis();
    eprintln!(
        "BENCH_OPEN nodes={} open_ms={} deep_ports={} trace={}",
        session.index.nodes().len(),
        open_ms,
        deep_ports,
        cache::smart_trace_enabled()
    );

    let trigger = root.join("trigger.dat");
    for sample in 0..iterations {
        match scenario.as_str() {
            "metadata" => {
                let next = if fs::metadata(&trigger)?.len() == 1 {
                    b"xx".as_slice()
                } else {
                    b"x".as_slice()
                };
                fs::write(&trigger, next)?;
            }
            "incomplete" => {
                std::sync::Arc::make_mut(&mut session.index).invalidate(Path::new("library"));
            }
            _ => {}
        }
        let started = Instant::now();
        let stats = session.smart_refresh(&cancel, &progress)?;
        let elapsed_us = started.elapsed().as_micros();
        println!(
            "BENCH scenario={} sample={} nodes={} refresh_us={} dirs={} entries={} changed={} bytes={} deep_ports={} trace={}",
            scenario,
            sample + 1,
            session.index.nodes().len(),
            elapsed_us,
            stats.directories_checked,
            stats.entries_checked,
            stats.directories_changed,
            stats.written_bytes,
            deep_ports,
            cache::smart_trace_enabled()
        );
    }
    Ok(())
}

fn normalized_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
}
