//! Temporary phase 3 diagnostic. Workers own all blocking cache operations.
use retrotree::filesystem::cache::{self, Mode, Origin, Session};
use retrotree::filesystem::index::{DirectorySummary, IndexStats};
use retrotree::filesystem::scanner::ScanProgress;
use sdl2::{controller::Button, keyboard::Keycode, pixels::Color, render::Canvas, video::Window};
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread::{self, JoinHandle};
use std::time::Instant;

enum Job {
    Open(bool),
    Navigate(PathBuf),
    Verify(PathBuf, bool),
    Compact,
}
struct Snapshot {
    dirs: Vec<DirectorySummary>,
    stats: IndexStats,
    origin: Origin,
    full: Option<u64>,
    verified: Option<u64>,
    load_ms: u128,
    update_ms: u128,
    disk: u64,
    written: u64,
    consulted: u64,
    changes: cache::Changes,
    issues: Vec<(PathBuf, String)>,
    complete: bool,
    recovered: bool,
}
struct Outcome {
    session: Option<Session>,
    snapshot: Option<Snapshot>,
    path: PathBuf,
    error: Option<String>,
    secondary: bool,
}
struct Worker {
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<ScanProgress>>,
    rx: mpsc::Receiver<Outcome>,
    join: Option<JoinHandle<()>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

pub struct CacheView {
    root: PathBuf,
    dir: PathBuf,
    mode: Mode,
    path: PathBuf,
    selected: usize,
    session: Option<Session>,
    snapshot: Option<Snapshot>,
    worker: Option<Worker>,
    error: Option<String>,
    started: Instant,
    console_roots: bool,
    secondary: bool,
    auto_verify: bool,
}

impl CacheView {
    pub fn new(root: PathBuf, configured_dir: Option<PathBuf>) -> Self {
        let console_roots = cfg!(all(target_os = "linux", target_arch = "aarch64"))
            && root == std::path::Path::new("/roms");
        let base = std::env::var_os(if cfg!(windows) {
            "LOCALAPPDATA"
        } else {
            "XDG_CACHE_HOME"
        })
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".cache")));
        let dir = configured_dir.unwrap_or_else(|| {
            base.map(|p| p.join("RetroTree").join("cache"))
                .unwrap_or_default()
        });
        let mut view = Self {
            root,
            dir,
            mode: Mode::Smart,
            path: PathBuf::new(),
            selected: 0,
            session: None,
            snapshot: None,
            worker: None,
            error: None,
            started: Instant::now(),
            console_roots,
            secondary: false,
            auto_verify: false,
        };
        view.start(Job::Open(false));
        view
    }

    fn start(&mut self, job: Job) {
        if self.worker.is_some() {
            return;
        }
        self.auto_verify = matches!(job, Job::Open(false)) && self.mode == Mode::Smart;
        let root = self.root.clone();
        let dir = self.dir.clone();
        let mode = self.mode;
        let console_roots = self.console_roots;
        let previous_secondary = self.secondary;
        let old_path = self.path.clone();
        let mut session = self.session.take();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(ScanProgress::default()));
        let c = Arc::clone(&cancel);
        let p = Arc::clone(&progress);
        let (tx, rx) = mpsc::channel();
        self.error = None;
        self.started = Instant::now();
        let join = thread::Builder::new()
            .name("retrotree-cache".into())
            .spawn(move || {
                let had_session = session.is_some();
                let persistent = session.as_ref().is_some_and(Session::is_persistent);
                let failed_branch = match &job {
                    Job::Navigate(path) | Job::Verify(path, _) => Some(path.clone()),
                    Job::Open(_) | Job::Compact => None,
                };
                let secondary = if console_roots && matches!(job, Job::Open(_)) {
                    std::path::Path::new("/roms2").is_dir()
                } else {
                    previous_secondary
                };
                let mut path = old_path;
                let result = (|| -> std::io::Result<()> {
                    match job {
                        Job::Open(rebuild) => {
                            drop(session.take());
                            path.clear();
                            if dir.as_os_str().is_empty() {
                                return Err(std::io::Error::other(
                                    "directorio de caché no configurado",
                                ));
                            }
                            session = Some(cache::open(&root, &dir, rebuild, &c, &p)?);
                        }
                        Job::Navigate(next) => {
                            let s = session
                                .as_mut()
                                .ok_or_else(|| std::io::Error::other("sin índice"))?;
                            if s.index.find(&next).is_none() {
                                return Err(std::io::Error::other("directorio desconocido"));
                            }
                            if mode == Mode::Smart {
                                s.update(&next, false, &c, &p)?;
                            }
                            path = next;
                        }
                        Job::Verify(target, recursive) => {
                            session
                                .as_mut()
                                .ok_or_else(|| std::io::Error::other("sin índice"))?
                                .update(&target, recursive, &c, &p)?;
                        }
                        Job::Compact => session
                            .as_mut()
                            .ok_or_else(|| std::io::Error::other("sin índice"))?
                            .compact(&c)?,
                    }
                    Ok(())
                })();
                let error = result.err().map(|e| e.to_string());
                // A failed update may have changed the in-memory index before an I/O error.
                if error.is_some() {
                    if persistent {
                        drop(session.take());
                        session = cache::open(&root, &dir, false, &AtomicBool::new(false), &p).ok();
                        if !c.load(Ordering::Acquire)
                            && let (Some(s), Some(branch), Some(message)) =
                                (&mut session, &failed_branch, &error)
                        {
                            std::sync::Arc::make_mut(&mut s.index).invalidate(branch);
                            s.issues.push((branch.clone(), message.clone()));
                        }
                    } else if !had_session {
                        session = None;
                    }
                }
                let snapshot = session.as_ref().map(|s| Snapshot {
                    dirs: s.directories(&path),
                    stats: s.index.statistics(),
                    origin: s.origin,
                    full: s.last_full,
                    verified: s.last_verified,
                    load_ms: s.load_ms,
                    update_ms: s.update_ms,
                    disk: s.disk_bytes,
                    written: s.written_bytes,
                    consulted: s.consulted,
                    changes: s.changes,
                    issues: s.issues.clone(),
                    complete: s.index.nodes()[0].complete,
                    recovered: s.recovered_tail,
                });
                let _ = tx.send(Outcome {
                    session,
                    snapshot,
                    path,
                    error,
                    secondary,
                });
            });
        match join {
            Ok(join) => {
                self.worker = Some(Worker {
                    cancel,
                    progress,
                    rx,
                    join: Some(join),
                })
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub fn poll(&mut self) {
        let result = self.worker.as_ref().and_then(|w| match w.rx.try_recv() {
            Ok(o) => Some(Ok(o)),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
        });
        if let Some(result) = result {
            self.worker.take();
            let auto_verify = std::mem::take(&mut self.auto_verify);
            match result {
                Ok(o) => {
                    self.session = o.session;
                    self.snapshot = o.snapshot;
                    self.path = o.path;
                    self.error = o.error;
                    self.secondary = o.secondary;
                    self.selected = 0;
                    if auto_verify
                        && self.error.is_none()
                        && self
                            .snapshot
                            .as_ref()
                            .is_some_and(|s| s.origin == Origin::Cache)
                    {
                        self.start(Job::Verify(self.path.clone(), false));
                    }
                }
                Err(()) => self.error = Some("el trabajador terminó inesperadamente".into()),
            }
        }
    }
    pub fn cancel(&self) {
        if let Some(w) = &self.worker {
            w.cancel.store(true, Ordering::Release);
        }
    }
    pub fn is_running(&self) -> bool {
        self.worker.is_some()
    }

    pub fn key(&mut self, key: Keycode) {
        if self.is_running() {
            if key == Keycode::C {
                self.cancel();
            }
            return;
        }
        let count = self.snapshot.as_ref().map_or(0, |s| s.dirs.len());
        match key {
            Keycode::Num1 if self.console_roots => {
                self.root = PathBuf::from("/roms");
                self.start(Job::Open(false));
            }
            Keycode::Num2 if self.console_roots && self.secondary => {
                self.root = PathBuf::from("/roms2");
                self.start(Job::Open(false));
            }
            Keycode::M => {
                self.mode = match self.mode {
                    Mode::Smart => Mode::Manual,
                    Mode::Manual => Mode::Full,
                    Mode::Full => Mode::Smart,
                }
            }
            Keycode::Up if count > 0 => self.selected = self.selected.saturating_sub(1),
            Keycode::Down if count > 0 => self.selected = (self.selected + 1).min(count - 1),
            Keycode::Return | Keycode::Right => {
                if let Some(dir) = self
                    .snapshot
                    .as_ref()
                    .and_then(|s| s.dirs.get(self.selected))
                {
                    self.start(Job::Navigate(self.path.join(&dir.name)));
                }
            }
            Keycode::Backspace | Keycode::Left => {
                let mut parent = self.path.clone();
                if parent.pop() {
                    self.start(Job::Navigate(parent));
                }
            }
            Keycode::V if self.session.is_some() => {
                self.start(Job::Verify(self.path.clone(), false))
            }
            Keycode::U if self.session.is_some() => {
                let target = self
                    .snapshot
                    .as_ref()
                    .and_then(|s| s.dirs.get(self.selected))
                    .map_or_else(|| self.path.clone(), |d| self.path.join(&d.name));
                self.start(Job::Verify(target, true));
            }
            Keycode::F | Keycode::R => self.start(Job::Open(true)),
            Keycode::L => self.start(Job::Open(false)),
            Keycode::K if self.session.as_ref().is_some_and(Session::is_persistent) => {
                self.start(Job::Compact)
            }
            _ => {}
        }
    }
    pub fn button(&mut self, button: Button) {
        self.key(match button {
            Button::DPadUp => Keycode::Up,
            Button::DPadDown => Keycode::Down,
            Button::DPadLeft | Button::B => Keycode::Left,
            Button::DPadRight | Button::A => Keycode::Return,
            Button::X => Keycode::V,
            Button::Y => Keycode::U,
            Button::LeftShoulder => Keycode::K,
            Button::Start => Keycode::F,
            Button::Back => Keycode::M,
            _ => return,
        });
    }

    pub fn render(&self, canvas: &mut Canvas<Window>, input: &str) {
        let (w, h) = canvas.window().size();
        let scale = retrotree::ui_scale(w, h);
        let ox = (w as f32 - 640.0 * scale) * 0.5;
        let oy = (h as f32 - 360.0 * scale) * 0.5;
        canvas.set_draw_color(Color::RGB(16, 20, 28));
        canvas.clear();
        let bright = Color::RGB(235, 240, 245);
        let muted = Color::RGB(165, 190, 210);
        let accent = Color::RGB(110, 220, 160);
        let mut line = |y, s: String, color| {
            let text = super::scan_diagnostic::display_text(&s, 100);
            super::draw_text(canvas, ox, oy, scale, 12, y, &text, color);
        };
        line(
            8,
            format!(
                "RETROTREE / CACHE / {:?} {}",
                self.mode,
                if self.secondary {
                    "/ 1 ROMS  2 ROMS2"
                } else {
                    ""
                }
            ),
            bright,
        );
        line(24, format!("RAIZ: {}", self.root.display()), muted);
        line(40, format!("RAMA: /{}", self.path.display()), muted);
        if let Some(worker) = &self.worker {
            let p = worker.progress.lock().unwrap_or_else(|e| e.into_inner());
            line(
                56,
                format!(
                    "TRABAJANDO {:.1} S / {} ARCH / {:.0} ARCH/S / {}",
                    self.started.elapsed().as_secs_f64(),
                    p.files,
                    p.files as f64 / self.started.elapsed().as_secs_f64().max(0.001),
                    if worker.cancel.load(Ordering::Acquire) {
                        "CANCELANDO"
                    } else {
                        "C PARA CANCELAR"
                    }
                ),
                accent,
            );
        } else if let Some(s) = &self.snapshot {
            line(
                56,
                format!(
                    "ORIGEN {:?} / CARGA {} MS / CACHE {} B",
                    s.origin, s.load_ms, s.disk
                ),
                accent,
            );
        }
        if let Some(s) = &self.snapshot {
            line(
                72,
                format!(
                    "ARCHIVOS {} / DIRECTORIOS {}",
                    s.stats.files, s.stats.directories
                ),
                bright,
            );
            line(
                88,
                format!(
                    "LOGICO {} B / FISICO {}",
                    s.stats.logical,
                    s.stats
                        .allocated
                        .map_or_else(|| "NO DISPONIBLE".into(), |n| format!("{n} B"))
                ),
                bright,
            );
            line(
                104,
                format!("COMPLETO UNIX {:?} / VERIF {:?}", s.full, s.verified),
                bright,
            );
            line(
                120,
                format!(
                    "INDICE {} / RAMAS NO VERIFICADAS PUEDEN ESTAR ANTIGUAS",
                    if s.complete { "COMPLETO" } else { "PARCIAL" }
                ),
                muted,
            );
            line(
                136,
                format!(
                    "ACT {} MS / +{} -{} ~{} / LEIDOS {} / ESCRITOS {} B",
                    s.update_ms,
                    s.changes.added,
                    s.changes.removed,
                    s.changes.modified,
                    s.consulted,
                    s.written
                ),
                bright,
            );
            line(
                152,
                format!(
                    "ERRORES {} {} {}",
                    s.issues.len(),
                    s.issues.first().map_or("", |i| i.1.as_str()),
                    if s.recovered { "COLA RECUPERADA" } else { "" }
                ),
                muted,
            );
            let start = self.selected.saturating_sub(3);
            for (i, d) in s.dirs.iter().enumerate().skip(start).take(5) {
                line(
                    172 + (i - start) as i32 * 16,
                    format!(
                        "{} {} B {} {}",
                        if i == self.selected { ">" } else { " " },
                        d.logical,
                        d.name.to_string_lossy(),
                        if d.complete { "" } else { "*" }
                    ),
                    if i == self.selected { accent } else { bright },
                );
            }
        }
        if let Some(e) = &self.error {
            line(263, format!("ERROR: {e}"), Color::RGB(255, 140, 100));
        }
        line(281, format!("ENTRADA: {input}"), muted);
        line(
            298,
            "FLECHAS/ENTER NAVEGAR  V VERIFICAR  U ACTUALIZAR RAMA".into(),
            accent,
        );
        line(
            315,
            "M MODO  F/R RECONSTRUIR  L CARGAR  K COMPACTAR  C CANCELAR".into(),
            accent,
        );
        canvas.present();
    }
}

#[derive(Default)]
pub struct CacheSmoke {
    stage: u8,
    observed: Option<Keycode>,
    resized: bool,
    started: Option<Instant>,
}
impl CacheSmoke {
    pub fn finished(&self) -> bool {
        self.stage == 5
    }
    pub fn observe(&mut self, event: &sdl2::event::Event) {
        use sdl2::event::{Event, WindowEvent};
        match event {
            Event::Window {
                win_event: WindowEvent::SizeChanged(800, 450) | WindowEvent::Resized(800, 450),
                ..
            } => self.resized = true,
            Event::KeyDown {
                keycode: Some(k), ..
            } => self.observed = Some(*k),
            _ => {}
        }
    }
    pub fn drive(
        &mut self,
        view: &CacheView,
        canvas: &mut Canvas<Window>,
        events: &sdl2::EventSubsystem,
    ) -> Result<(), String> {
        let started = self.started.get_or_insert_with(Instant::now);
        if started.elapsed().as_secs() > 90 {
            return Err("Tiempo agotado en smoke de caché".into());
        }
        let window_id = canvas.window().id();
        let push = |key| super::scan_diagnostic::Smoke::push_key(events, window_id, key);
        match self.stage {
            0 if !view.is_running() => {
                if view.error.is_some()
                    || !view
                        .snapshot
                        .as_ref()
                        .is_some_and(|s| s.origin == Origin::Scan)
                {
                    return Err("Falló el escaneo inicial de smoke".into());
                }
                canvas
                    .window_mut()
                    .set_size(800, 450)
                    .map_err(|e| e.to_string())?;
                super::scan_diagnostic::Smoke::push_key(events, canvas.window().id(), Keycode::V)?;
                self.stage = 1;
            }
            1 if self.observed == Some(Keycode::V) && !view.is_running() => {
                if view.error.is_some() {
                    return Err("Falló la verificación".into());
                }
                push(Keycode::L)?;
                self.stage = 2;
            }
            2 if self.observed == Some(Keycode::L) && !view.is_running() => {
                if view.error.is_some()
                    || !view
                        .snapshot
                        .as_ref()
                        .is_some_and(|s| s.origin == Origin::Cache)
                {
                    return Err("Falló la carga de caché".into());
                }
                push(Keycode::F)?;
                self.stage = 3;
            }
            3 if self.observed == Some(Keycode::F) && view.is_running() => {
                push(Keycode::C)?;
                self.stage = 4;
            }
            4 if self.observed == Some(Keycode::C) && !view.is_running() => {
                if !self.resized || !view.error.as_ref().is_some_and(|e| e.contains("cancel")) {
                    return Err("No se observó redimensionado o cancelación".into());
                }
                println!("CACHE SMOKE OK: resize, keyboard, verify, load, cancel");
                self.stage = 5;
            }
            _ => {}
        }
        Ok(())
    }
}
