mod metrics;
use retrotree::graphics as render;
mod worker;

use metrics::{Metric, Metrics};
use render::{
    ACCENT, BG, IconName, MUTED, PANEL, Text, WARN, WHITE, fill, format_size, outline, palette,
};
use retrotree::browser::{Browser, Tab};
use retrotree::controller::{Direction as DigitalDirection, NavigationEdges};
use retrotree::filesystem::cache::{Mode, Session};
use retrotree::filesystem::index::NodeId;
use retrotree::storage::{DeleteTarget, EntryKind};
use retrotree::treemap::{self, Block, Direction, Rect, Target};
use sdl2::{
    controller::{Axis, Button},
    event::{Event, WindowEvent},
    keyboard::Keycode,
    pixels::Color,
};
use sdl2::{render::Canvas, video::Window};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use worker::{Job, Worker};

const MAX_DEPTH: u8 = 6;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    X,
    Y,
    L1,
    R1,
    L2,
    R2,
    Start,
    Select,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ChordSource {
    Keyboard,
    Controller(u32),
    Joystick(u32),
}
#[derive(Default)]
struct ChordState {
    start: bool,
    select: bool,
    pending: Option<Action>,
}
#[derive(Default)]
struct ExitChord(HashMap<ChordSource, ChordState>);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChordOutcome {
    Wait,
    Action(Action),
    Exit,
}
impl ExitChord {
    fn update(&mut self, source: ChordSource, action: Action, down: bool) -> ChordOutcome {
        if !matches!(action, Action::Start | Action::Select) {
            return ChordOutcome::Wait;
        }
        let state = self.0.entry(source).or_default();
        if down {
            let held = match action {
                Action::Start => &mut state.start,
                Action::Select => &mut state.select,
                _ => unreachable!(),
            };
            if *held {
                return ChordOutcome::Wait;
            }
            *held = true;
            if state.start && state.select {
                state.pending = None;
                ChordOutcome::Exit
            } else {
                state.pending = Some(action);
                ChordOutcome::Wait
            }
        } else {
            match action {
                Action::Start => state.start = false,
                Action::Select => state.select = false,
                _ => unreachable!(),
            }
            let pending = state.pending == Some(action);
            if pending {
                state.pending = None;
            } else {
                let released = !state.start && !state.select;
                if released {
                    self.0.remove(&source);
                }
            }
            if pending {
                ChordOutcome::Action(action)
            } else {
                ChordOutcome::Wait
            }
        }
    }
    fn remove(&mut self, source: ChordSource) {
        self.0.remove(&source);
    }
}
#[derive(Clone)]
enum Command {
    Status,
    Sort,
    Metric(Metric),
    Info,
    Open,
    Mark,
    ClearSelection,
    Verify(bool),
    DeleteFocused,
    DeleteSelected,
    ModeMenu,
    Mode(Mode),
    DeepPorts,
    Rebuild,
    Reload,
    Compact,
    Cancel,
    Exit,
}
impl Command {
    fn icon(&self) -> IconName {
        match self {
            Self::Status | Self::Info => IconName::Info,
            Self::Sort => IconName::List,
            Self::Metric(_) => IconName::Storage,
            Self::Open => IconName::FolderOpen,
            Self::Mark => IconName::CheckBoxOutlineBlank,
            Self::Verify(false) => IconName::Search,
            Self::Verify(true) | Self::Rebuild => IconName::Refresh,
            Self::DeleteFocused | Self::DeleteSelected => IconName::Delete,
            Self::ClearSelection => IconName::Close,
            Self::ModeMenu => IconName::Settings,
            Self::Mode(_) => IconName::Settings,
            Self::DeepPorts => IconName::Settings,
            Self::Reload | Self::Compact => IconName::Database,
            Self::Cancel => IconName::Close,
            Self::Exit => IconName::ArrowBack,
        }
    }
}
enum Modal {
    Menu(String, Vec<(String, Command)>, usize),
    Info(Vec<String>, usize),
    DeleteConfirm(Vec<DeleteTarget>, Vec<String>, usize),
}
#[derive(Clone)]
struct Visual {
    block: Block,
    label: String,
    kind: EntryKind,
    marked: bool,
    complete: bool,
}
#[derive(Clone)]
struct Row {
    id: NodeId,
    label: String,
    kind: EntryKind,
    size: u64,
    marked: bool,
}
type MapKey = (u64, PathBuf, u64, u8, bool, u32, u32, Metric);
#[derive(Default)]
struct Scene {
    blocks: Vec<Visual>,
    rows: Vec<Row>,
    details: Vec<String>,
    total_rows: usize,
    scope_total: u128,
}
#[derive(Clone, Copy)]
struct Frame {
    header: Rect,
    tabs: Rect,
    path: Rect,
    map: Rect,
    detail: Rect,
    footer: Rect,
    font: u16,
}
fn rect(x: i32, y: i32, w: u32, h: u32) -> Rect {
    Rect { x, y, w, h }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ModalLayout {
    bounds: Rect,
    row_height: u32,
    visible: usize,
    start: usize,
}

// The viewport depends on the full content count, never on the scroll offset.
fn modal_layout(w: u32, h: u32, font: u16, total: usize, offset: usize) -> ModalLayout {
    let row_height = (u32::from(font) + 8).min(h.saturating_sub(8) / 3).max(1);
    let capacity = (h.saturating_sub(8) / row_height).saturating_sub(2).max(1) as usize;
    let visible = total.min(capacity);
    let width = (w.saturating_mul(9) / 10).max(1).min(w);
    let height = ((visible as u32 + 2) * row_height + 8).min(h);
    ModalLayout {
        bounds: rect(
            ((w - width) / 2) as i32,
            ((h - height) / 2) as i32,
            width,
            height,
        ),
        row_height,
        visible,
        start: offset.min(total.saturating_sub(visible)),
    }
}
fn frame(w: u32, h: u32) -> Frame {
    let small = w < 500 || h < 320;
    let (head, tabs, path, detail, foot, font) = if small {
        (20, 20, 26, 42, 42, 11)
    } else if w < 720 {
        (28, 26, 34, 60, 54, 15)
    } else {
        (28, 26, 34, 60, 38, 15)
    };
    let head = head.min(h / 5);
    let tabs = tabs.min(h / 5);
    let path = path.min(h / 5);
    let detail = detail.min(h / 4);
    let foot = foot.min(h / 6);
    let y = head + tabs + path;
    let available = h.saturating_sub(y + detail + foot);
    Frame {
        header: rect(0, 0, w, head),
        tabs: rect(0, head as i32, w, tabs),
        path: rect(0, (head + tabs) as i32, w, path),
        map: rect(
            3,
            y as i32 + 2,
            w.saturating_sub(6),
            available.saturating_sub(4),
        ),
        detail: rect(0, (y + available) as i32, w, detail),
        footer: rect(0, (h - foot) as i32, w, foot),
        font,
    }
}
fn line(r: Rect, n: u32) -> Rect {
    let h = r.h / 3;
    rect(r.x + 5, r.y + (h * n) as i32, r.w.saturating_sub(10), h)
}
fn kind(k: EntryKind) -> &'static str {
    match k {
        EntryKind::Directory => "Carpeta",
        EntryKind::File => "Archivo",
        EntryKind::Link => "Enlace",
        EntryKind::Special => "Especial",
        EntryKind::Boundary => "Límite",
        EntryKind::Unknown => "Desconocido",
    }
}
fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Smart => "Inteligente",
        Mode::Manual => "Manual",
        Mode::Full => "Completo",
    }
}
fn load_mode(dir: &std::path::Path) -> Mode {
    match std::fs::read_to_string(dir.join("scan-mode"))
        .ok()
        .map(|value| value.trim().to_owned())
        .as_deref()
    {
        Some("manual") => Mode::Manual,
        Some("full") => Mode::Full,
        _ => Mode::Smart,
    }
}
fn save_mode(dir: &std::path::Path, mode: Mode) -> std::io::Result<()> {
    if dir.as_os_str().is_empty() {
        return Err(std::io::Error::other(
            "directorio de preferencias no configurado",
        ));
    }
    std::fs::create_dir_all(dir)?;
    let value = match mode {
        Mode::Smart => "smart\n",
        Mode::Manual => "manual\n",
        Mode::Full => "full\n",
    };
    std::fs::write(dir.join("scan-mode"), value)
}
fn load_deep_ports(dir: &std::path::Path) -> bool {
    std::fs::read_to_string(dir.join("deep-ports")).is_ok_and(|value| value.trim() == "enabled")
}
fn save_deep_ports(dir: &std::path::Path, enabled: bool) -> std::io::Result<()> {
    if dir.as_os_str().is_empty() {
        return Err(std::io::Error::other(
            "directorio de preferencias no configurado",
        ));
    }
    std::fs::create_dir_all(dir)?;
    std::fs::write(
        dir.join("deep-ports"),
        if enabled { "enabled\n" } else { "disabled\n" },
    )
}
fn icon_for(k: EntryKind) -> IconName {
    match k {
        EntryKind::Directory => IconName::Folder,
        EntryKind::File => IconName::Description,
        _ => IconName::Warning,
    }
}
fn physical(n: Option<u64>) -> String {
    n.map(|v| format_size(v.into()))
        .unwrap_or_else(|| "no disponible".into())
}
fn difference(logical: u64, allocated: Option<u64>) -> String {
    allocated
        .map(|p| {
            if p >= logical {
                format!("+{}", format_size(u128::from(p - logical)))
            } else {
                format!("-{}", format_size(u128::from(logical - p)))
            }
        })
        .unwrap_or_else(|| "no disponible".into())
}

struct App {
    root: Option<PathBuf>,
    dir: PathBuf,
    roots: Vec<PathBuf>,
    capacity: Option<(u64, u64)>,
    session: Option<Session>,
    view_index: Option<std::sync::Arc<retrotree::filesystem::index::Index>>,
    worker: Option<Worker>,
    startup_cache_check: bool,
    browser: Browser,
    mode: Mode,
    deep_ports: bool,
    pending_ports_open: Option<PathBuf>,
    ports_detail_prefix: Option<PathBuf>,
    scene: Scene,
    modal: Option<Modal>,
    message: String,
    notice: Option<String>,
    dirty: bool,
    width: u32,
    height: u32,
    row: usize,
    list: Vec<NodeId>,
    unit: usize,
    running: bool,
    closing: bool,
    exit_compaction_started: bool,
    started: Instant,
    checkpoint: Option<retrotree::browser::Checkpoint>,
    generation: u64,
    map_key: Option<MapKey>,
    metrics: Metrics,
    metric_chosen: bool,
    activity: &'static str,
    sort_name: bool,
    marked_bytes: u128,
    smart_path: Option<PathBuf>,
}
impl App {
    fn index_snapshot(&self) -> Option<std::sync::Arc<retrotree::filesystem::index::Index>> {
        self.view_index
            .as_ref()
            .map(std::sync::Arc::clone)
            .or_else(|| {
                self.session
                    .as_ref()
                    .map(|session| std::sync::Arc::clone(&session.index))
            })
    }

    fn focused_path(&self) -> Option<PathBuf> {
        let Target::Node(id) = self.browser.focus.as_ref()? else {
            return None;
        };
        self.index_snapshot()?.relative_path(*id)
    }

    fn node_is_marked(&self, id: NodeId) -> bool {
        self.index_snapshot()
            .and_then(|index| index.relative_path(id))
            .is_some_and(|path| self.browser.marks.contains(&path))
    }

    fn smart_running(&self) -> bool {
        self.worker.is_some() && self.activity == "Verificando cambios detectables…"
    }

    fn auto_compacting(&self) -> bool {
        self.worker.is_some() && self.activity == "Compactando caché…"
    }

    fn ports_loading(&self) -> bool {
        self.worker.is_some() && self.activity == "Cargando detalle de Ports…"
    }

    fn ports_configuring(&self) -> bool {
        self.worker.is_some() && self.activity == "Preparando caché detallada de Ports…"
    }

    fn can_navigate_index(&self) -> bool {
        self.session.is_some()
            || self.smart_running()
            || self.auto_compacting()
            || self.ports_loading()
            || self.ports_configuring()
    }

    fn new(root: Option<PathBuf>, dir: Option<PathBuf>, w: u32, h: u32) -> Self {
        let dir = worker::cache_dir(dir);
        let mode = load_mode(&dir);
        let deep_ports = load_deep_ports(&dir);
        let mut app = Self {
            root: root.clone(),
            dir,
            roots: Vec::new(),
            session: None,
            view_index: None,
            worker: None,
            startup_cache_check: false,
            capacity: None,
            browser: Browser::default(),
            mode,
            deep_ports,
            pending_ports_open: None,
            ports_detail_prefix: None,
            scene: Scene::default(),
            modal: None,
            message: String::new(),
            notice: None,
            dirty: true,
            width: w,
            height: h,
            row: 0,
            list: Vec::new(),
            unit: 0,
            running: true,
            closing: false,
            exit_compaction_started: false,
            started: Instant::now(),
            checkpoint: None,
            generation: 0,
            map_key: None,
            metrics: Metrics::default(),
            metric_chosen: false,
            activity: "",
            sort_name: false,
            marked_bytes: 0,
            smart_path: None,
        };
        if let Some(root) = root {
            app.start(Job::Open(root, app.mode == Mode::Full, app.deep_ports));
        } else {
            app.browser.tab = Tab::Units;
            app.message = "Configure una raíz con --scan-root".into();
        }
        app
    }
    fn start(&mut self, job: Job) {
        if self.worker.is_some() {
            self.notice = Some(
                "La operación solicitada espera a que termine o se cancele la verificación Smart"
                    .into(),
            );
            return;
        }
        self.activity = match &job {
            Job::Open(_, true, _) => "Escaneando…",
            Job::Open(_, false, _) => "Cargando o escaneando…",
            Job::Update(_, true) => "Actualizando índice…",
            Job::Update(_, false) => "Comprobando cambios…",
            Job::SmartRefresh => "Verificando cambios detectables…",
            Job::Delete(_) => "Eliminando…",
            Job::Compact | Job::AutoCompact(_) => "Compactando caché…",
            Job::LoadPortsDetails(_, _) => "Cargando detalle de Ports…",
            Job::ConfigureDeepPorts(_) => "Preparando caché detallada de Ports…",
        };
        if matches!(job, Job::Open(..)) {
            self.startup_cache_check = true;
        }
        self.checkpoint = if matches!(
            job,
            Job::Update(..)
                | Job::Compact
                | Job::AutoCompact(_)
                | Job::Delete(..)
                | Job::LoadPortsDetails(..)
        ) {
            self.index_snapshot().map(|index| {
                self.browser.checkpoint(
                    &index,
                    match &job {
                        Job::Update(p, _) => Some(p.as_path()),
                        Job::Delete(_) => Some(std::path::Path::new("")),
                        _ => None,
                    },
                )
            })
        } else {
            None
        };
        self.notice = None;
        self.started = Instant::now();
        self.worker = Some(Worker::start(
            job,
            self.session.take(),
            self.dir.clone(),
            self.roots.clone(),
        ));
        self.message = "Operación en curso".into();
    }
    fn request_exit(&mut self) {
        if let Some(w) = &self.worker {
            w.cancel();
            self.closing = true;
            self.message = "Finalizando el trabajo pendiente…".into();
        } else if self
            .session
            .as_ref()
            .is_some_and(|session| session.automatic_compaction_due())
        {
            self.closing = true;
            self.exit_compaction_started = true;
            self.start(Job::AutoCompact(worker::CompactionTrigger::NormalExit));
            self.message = "Compactando caché antes de cerrar…".into();
        } else {
            self.trace_exit_compaction_skip();
            self.running = false;
        }
    }

    fn trace_exit_compaction_skip(&self) {
        let Some(session) = &self.session else {
            retrotree::startup_trace::event(
                "automatic_cache_compaction_skipped",
                "trigger=normal_exit reason=no_session",
            );
            return;
        };
        let diagnostics = session.cache_diagnostics();
        retrotree::startup_trace::event(
            "automatic_cache_compaction_skipped",
            format_args!(
                "trigger=normal_exit reason={} journal_bytes={} records={}",
                session.automatic_compaction_decision().label(),
                diagnostics.journal_bytes,
                diagnostics.records
            ),
        );
    }
    fn poll(&mut self) {
        if let Some(snapshot) = self.worker.as_mut().and_then(Worker::poll_snapshot) {
            let snapshot_identity = std::sync::Arc::as_ptr(&snapshot.index);
            retrotree::filesystem::cache::smart_trace_event(
                "snapshot_received_by_ui",
                format_args!(
                    "path={} revision={} index_identity={snapshot_identity:p} nodes={} app_generation_before={}",
                    snapshot.path.display(),
                    snapshot.revision,
                    snapshot.index.nodes().len(),
                    self.generation
                ),
            );
            let saved = self
                .index_snapshot()
                .map(|old| self.browser.checkpoint(&old, None));
            self.smart_path = Some(snapshot.path.clone());
            self.view_index = Some(snapshot.index);
            if let Some(index) = self.index_snapshot() {
                if let Some(saved) = saved {
                    self.browser.restore(&index, saved);
                } else {
                    self.browser.reconcile(&index);
                }
                self.marked_bytes = self.browser.marked_total(&index);
            }
            self.generation = self.generation.wrapping_add(1);
            retrotree::filesystem::cache::smart_trace_event(
                "snapshot_applied_to_ui",
                format_args!(
                    "path={} revision={} index_identity={snapshot_identity:p} app_generation={}",
                    snapshot.path.display(),
                    snapshot.revision,
                    self.generation
                ),
            );
            self.map_key = None;
            self.dirty = true;
        }
        let result = self.worker.as_mut().and_then(Worker::poll);
        if let Some(result) = result {
            let was_auto_compacting = self.auto_compacting();
            let operation_failed = result.error.is_some();
            let detail_index = result.view_index;
            if let Some(index) = detail_index.as_ref() {
                retrotree::filesystem::cache::smart_trace_event(
                    "view_index_returned_from_worker",
                    format_args!(
                        "index_identity={:p} nodes={} records={}",
                        std::sync::Arc::as_ptr(index),
                        index.nodes().len(),
                        result
                            .session
                            .as_ref()
                            .map_or(0, |session| session.cache_diagnostics().records)
                    ),
                );
            }
            let pending_detail = self.pending_ports_open.take().filter(|path| {
                self.index_snapshot()
                    .and_then(|index| {
                        let Target::Node(id) = self.browser.focus.as_ref()? else {
                            return None;
                        };
                        index.relative_path(*id)
                    })
                    .is_some_and(|focused| focused == *path)
            });
            let smart_checkpoint = self
                .smart_running()
                .then(|| {
                    self.index_snapshot()
                        .map(|old| self.browser.checkpoint(&old, None))
                })
                .flatten();
            let check_cache = std::mem::take(&mut self.startup_cache_check);
            if check_cache {
                let nodes = result.session.as_ref().map_or(0, |s| s.index.nodes().len());
                let origin = result.session.as_ref().map(|s| s.origin);
                retrotree::startup_trace::event(
                    "open_result_received_by_ui",
                    format_args!("nodes={nodes} origin={origin:?} error={:?}", result.error),
                );
            }
            self.worker = None;
            self.session = result.session;
            self.deep_ports = self.session.as_ref().is_some_and(|s| s.deep_ports);
            self.view_index = detail_index
                .clone()
                .filter(|_| pending_detail.is_some())
                .or_else(|| {
                    self.session
                        .as_ref()
                        .map(|s| std::sync::Arc::clone(&s.index))
                });
            if let Some(index) = self.view_index.as_ref() {
                retrotree::filesystem::cache::smart_trace_event(
                    "view_index_selected",
                    format_args!(
                        "source={} index_identity={:p} nodes={} pending_detail={:?} app_generation={}",
                        if detail_index.is_some() && pending_detail.is_some() {
                            "ports_composite"
                        } else {
                            "persistent_session"
                        },
                        std::sync::Arc::as_ptr(index),
                        index.nodes().len(),
                        pending_detail,
                        self.generation
                    ),
                );
            }
            self.smart_path = None;
            self.roots = result.roots;
            self.capacity = result.capacity;
            self.notice = if result.cancelled {
                None
            } else {
                result.error.clone()
            };
            self.message = if result.cancelled {
                Some("Operación cancelada".into())
            } else {
                result.error
            }
            .unwrap_or_else(|| "Operación completada".into());
            if was_auto_compacting && !operation_failed {
                self.message = "Compactación de caché completada".into();
            } else if was_auto_compacting && operation_failed {
                self.message = "No se pudo compactar la caché".into();
            }
            if result.operation_cancelled {
                self.message = "Cancelada; los elementos ya eliminados son permanentes".into();
            }
            if let Some(stats) = result.smart_stats {
                self.message = format!(
                    "Verificación inteligente: {} directorios · {} entradas · {} ms · {} escritos",
                    stats.directories_checked,
                    stats.entries_checked,
                    self.started.elapsed().as_millis(),
                    format_size(u128::from(stats.written_bytes)),
                );
            }
            if !result.operation_errors.is_empty() {
                self.notice = Some(
                    result
                        .operation_errors
                        .iter()
                        .take(4)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" · "),
                );
                if !result.operation_cancelled {
                    self.message = format!(
                        "Operación parcial · {} error(es)",
                        result.operation_errors.len()
                    );
                }
                let mut lines = vec!["Errores individuales de la operación".into()];
                lines.extend(result.operation_errors.iter().cloned());
                self.modal = Some(Modal::Info(lines, 0));
            }
            if let Some(s) = &self.session {
                if s.regenerated_legacy_cache {
                    self.message = "Caché Alpha 6 incompatible regenerada. El primer escaneo puede tardar varios minutos.".into();
                }
                let metric_started = Instant::now();
                let desired = if self.metric_chosen {
                    self.metrics.metric
                } else if s.index.nodes()[0].allocated.is_some() && s.index.nodes()[0].complete {
                    Metric::Physical
                } else {
                    Metric::Logical
                };
                if !self.metrics.select(desired, &s.index) {
                    self.metrics.select(Metric::Logical, &s.index);
                    self.message = "Métrica física no disponible · usando lógico".into();
                }
                if check_cache {
                    retrotree::startup_trace::event(
                        "initial_metric_selection_complete",
                        format_args!("duration_us={}", metric_started.elapsed().as_micros()),
                    );
                }
                self.root = Some(s.scope.logical_root.clone());
                if let Some(saved) = smart_checkpoint.or_else(|| self.checkpoint.take()) {
                    self.browser.restore(&s.index, saved);
                } else {
                    self.browser.reconcile(&s.index);
                }
                self.marked_bytes = self.browser.marked_total(&s.index);
                self.generation = self.generation.wrapping_add(1);
                self.map_key = None;
                self.row = 0;
            }
            if let (Some(index), Some(path)) = (detail_index, pending_detail)
                && let Some(id) = index.find(&path)
                && self.browser.enter(&index, Target::Node(id))
            {
                self.ports_detail_prefix = Some(path);
                self.view_index = Some(index);
                self.row = 0;
            }
            self.dirty = true;
            if !self.closing
                && check_cache
                && self.mode == Mode::Smart
                && self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.origin == retrotree::filesystem::cache::Origin::Cache)
                && self.notice.is_none()
            {
                self.rebuild_scene();
                self.start(Job::SmartRefresh);
            }
            if self.closing && self.worker.is_none() {
                let pending = self
                    .session
                    .as_ref()
                    .is_some_and(|session| session.automatic_compaction_due());
                if pending && !self.exit_compaction_started {
                    self.exit_compaction_started = true;
                    self.start(Job::AutoCompact(worker::CompactionTrigger::NormalExit));
                    self.message = "Compactando caché antes de cerrar…".into();
                } else {
                    if !self.exit_compaction_started {
                        self.trace_exit_compaction_skip();
                    }
                    self.running = false;
                }
            }
        }
    }
    fn rebuild_scene(&mut self) {
        if !self.dirty {
            return;
        }
        let rebuild_started = Instant::now();
        let f = frame(self.width, self.height);
        let Some(index) = self.index_snapshot() else {
            return;
        };
        let index = index.as_ref();
        if !self.browser.focus_is_valid(index) {
            self.browser.focus = None;
        }
        let mut scene = Scene::default();
        let group_hash = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.browser.location.groups.last().hash(&mut h);
            h.finish()
        };
        let key = (
            self.generation,
            self.browser.location.path.clone(),
            group_hash,
            self.browser.depth,
            self.browser.location.empty_group,
            f.map.w,
            f.map.h,
            self.metrics.metric,
        );
        let ids = if self.browser.tab == Tab::List
            || (self.browser.tab == Tab::Map && self.map_key.as_ref() != Some(&key))
        {
            self.browser.ids(index)
        } else {
            Vec::new()
        };
        scene.scope_total = if let Some(group) = self.browser.location.groups.last() {
            group
                .iter()
                .map(|&id| u128::from(self.metrics.weight(index, id)))
                .sum()
        } else {
            index
                .find(&self.browser.location.path)
                .map_or(0, |id| u128::from(self.metrics.weight(index, id)))
        };
        if self.browser.tab == Tab::Map {
            if self.map_key.as_ref() == Some(&key) {
                scene.blocks = std::mem::take(&mut self.scene.blocks);
            } else {
                for block in treemap::layout_view_by_with_empty(
                    index,
                    &ids,
                    f.map,
                    self.browser.depth,
                    treemap::ViewOptions {
                        expanded: !self.browser.location.groups.is_empty(),
                        show_empty: !self.browser.location.empty_group,
                        zero_metric: match self.metrics.metric {
                            Metric::Logical => treemap::ZeroMetric::Logical,
                            Metric::Physical => treemap::ZeroMetric::Physical,
                            Metric::Difference => treemap::ZeroMetric::Difference,
                        },
                    },
                    |id| self.metrics.weight(index, id),
                ) {
                    let (label, k, marked, complete) = match &block.target {
                        Target::Node(id) => {
                            let n = &index.nodes()[*id as usize];
                            (
                                n.name.to_string_lossy().into_owned(),
                                n.kind,
                                index
                                    .relative_path(*id)
                                    .is_some_and(|path| self.browser.marks.contains(&path)),
                                n.complete,
                            )
                        }
                        Target::Other(ids) => (
                            if self.browser.location.empty_group {
                                format!("Más vacíos ({})", ids.len())
                            } else {
                                format!("Otros ({})", ids.len())
                            },
                            EntryKind::Special,
                            false,
                            false,
                        ),
                        Target::Empty(ids) => (
                            format!("Elementos vacíos ({})", ids.len()),
                            EntryKind::Special,
                            false,
                            true,
                        ),
                    };
                    scene.blocks.push(Visual {
                        block,
                        label,
                        kind: k,
                        marked,
                        complete,
                    });
                }
                self.map_key = Some(key);
            }
            self.browser.focus = reconcile_map_focus(&scene.blocks, self.browser.focus.as_ref());
        }
        if self.browser.tab == Tab::List {
            self.list = ids;
            self.list.sort_unstable_by(|&a, &b| {
                let x = &index.nodes()[a as usize];
                let y = &index.nodes()[b as usize];
                if self.sort_name {
                    x.name
                        .cmp(&y.name)
                        .then(
                            self.metrics
                                .weight(index, b)
                                .cmp(&self.metrics.weight(index, a)),
                        )
                        .then(a.cmp(&b))
                } else {
                    self.metrics
                        .weight(index, b)
                        .cmp(&self.metrics.weight(index, a))
                        .then(x.name.cmp(&y.name))
                        .then(a.cmp(&b))
                }
            });
            self.row = self
                .browser
                .focus
                .as_ref()
                .and_then(|t| match t {
                    Target::Node(id) => self.list.iter().position(|v| v == id),
                    _ => None,
                })
                .unwrap_or(0);
            self.browser.focus = self.list.get(self.row).copied().map(Target::Node);
        }
        if self.browser.tab != Tab::Map {
            scene.blocks = std::mem::take(&mut self.scene.blocks);
        }
        self.scene = scene;
        self.dirty = false;
        self.refresh_details();
        if retrotree::filesystem::cache::smart_trace_enabled() {
            let rendered_incomplete: Vec<_> = if self.browser.tab == Tab::Map {
                self.scene
                    .blocks
                    .iter()
                    .filter_map(|visual| match visual.block.target {
                        Target::Node(id) => {
                            let node = &index.nodes()[id as usize];
                            (!node.complete && node.kind == EntryKind::Directory).then(|| {
                                index
                                    .relative_path(id)
                                    .unwrap_or_default()
                                    .display()
                                    .to_string()
                            })
                        }
                        Target::Other(_) | Target::Empty(_) => None,
                    })
                    .collect()
            } else {
                self.list
                    .iter()
                    .filter_map(|&id| {
                        let node = &index.nodes()[id as usize];
                        (!node.complete && node.kind == EntryKind::Directory).then(|| {
                            index
                                .relative_path(id)
                                .unwrap_or_default()
                                .display()
                                .to_string()
                        })
                    })
                    .collect()
            };
            retrotree::filesystem::cache::smart_trace_event(
                "scene_completeness_rendered",
                format_args!(
                    "tab={:?} scope={} view_identity={:p} app_generation={} incomplete_visible_count={} paths=[{}]",
                    self.browser.tab,
                    self.browser.location.path.display(),
                    index as *const _,
                    self.generation,
                    rendered_incomplete.len(),
                    rendered_incomplete.join(" | ")
                ),
            );
        }
        if self.session.is_some() {
            retrotree::startup_trace::event(
                "scene_rebuilt",
                format_args!(
                    "duration_us={} nodes={} blocks={} tab={:?}",
                    rebuild_started.elapsed().as_micros(),
                    index.nodes().len(),
                    self.scene.blocks.len(),
                    self.browser.tab
                ),
            );
        }
    }
    fn refresh_details(&mut self) {
        let Some(index) = self.index_snapshot() else {
            return;
        };
        let index = index.as_ref();
        self.scene.details = match &self.browser.focus {
            Some(Target::Node(id)) if index.relative_path(*id).is_some() => {
                let n = &index.nodes()[*id as usize];
                let path = self
                    .root
                    .as_ref()
                    .and_then(|root| index.relative_path(*id).map(|path| root.join(path)))
                    .unwrap_or_default();
                let total = self.scene.scope_total;
                let percent = if total == 0 {
                    0.0
                } else {
                    self.metrics.weight(index, *id) as f64 * 100.0 / total as f64
                };
                let count = if n.kind == EntryKind::Directory {
                    let (mut dirs, mut files) = (0usize, 0usize);
                    let mut child = n.first_child;
                    while child != retrotree::filesystem::index::NONE {
                        let entry = &index.nodes()[child as usize];
                        if entry.kind == EntryKind::Directory {
                            dirs += 1;
                        } else {
                            files += 1;
                        }
                        child = entry.next_sibling;
                    }
                    format!(" · {} archivos/otros, {} carpetas", files, dirs)
                } else {
                    String::new()
                };
                vec![
                    format!(
                        "{} · {} {} · {:.1}%{}",
                        kind(n.kind),
                        self.metrics.metric.label(),
                        format_size(u128::from(self.metrics.weight(index, *id))),
                        percent,
                        count
                    ),
                    format!(
                        "L: {} · F: {} · Δ: {} · {}",
                        format_size(n.logical.into()),
                        physical(n.allocated),
                        difference(n.logical, n.allocated),
                        if n.complete { "completo" } else { "incompleto" }
                    ),
                    path.display().to_string(),
                ]
            }
            Some(Target::Other(ids)) if self.browser.location.empty_group => vec![
                format!("Acceso a elementos vacíos · {} elementos", ids.len()),
                "Subgrupo del mismo directorio · sin proporción de tamaño".into(),
                "A expandir · L1/R1 cambia de vista · B regresar".into(),
            ],
            Some(Target::Other(ids)) => vec![
                format!("Otros · {} elementos · agrupación virtual", ids.len()),
                format_size(
                    ids.iter()
                        .map(|&id| u128::from(self.metrics.weight(index, id)))
                        .sum(),
                ),
                "A expandir · B regresar".into(),
            ],
            Some(Target::Empty(ids)) => vec![
                format!(
                    "Elementos vacíos · {} elementos · agrupación virtual",
                    ids.len()
                ),
                "Acceso no proporcional · tamaños reales intactos".into(),
                "A entrar · L1/R1 cambia de vista · B regresar".into(),
            ],
            _ => vec!["Sin selección".into()],
        };
    }
    fn switch_tab(&mut self, forward: bool) {
        let next = self.browser.tab.step(forward);
        if self.browser.tab == Tab::Map
            && next == Tab::List
            && let Some(Target::Other(ids) | Target::Empty(ids)) = &self.browser.focus
            && let Some(&first) = ids.first()
        {
            // Listing the current location must not implicitly expand Otros.
            self.browser.focus = Some(Target::Node(first));
        }
        self.browser.tab = next;
        self.dirty = true;
    }
    fn open(&mut self) {
        if self.worker.is_some()
            && !self.smart_running()
            && !self.auto_compacting()
            && !self.ports_loading()
            && !self.ports_configuring()
        {
            return;
        }
        if self.ports_loading() || self.ports_configuring() {
            return;
        }
        if self.browser.tab == Tab::Units {
            if let Some(root) = self.roots.get(self.unit).cloned() {
                if Some(&root) != self.root.as_ref() {
                    self.browser = Browser::default();
                    self.browser.tab = Tab::Map;
                    self.root = Some(root.clone());
                    self.scene = Scene::default();
                    self.start(Job::Open(root, false, self.deep_ports));
                } else {
                    self.browser.tab = Tab::Map;
                    self.dirty = true;
                }
            }
            return;
        }
        let (Some(index), Some(target)) = (self.index_snapshot(), self.browser.focus.clone())
        else {
            return;
        };
        if !self.browser.focus_is_valid(&index) {
            self.browser.reconcile(&index);
            self.notice =
                Some("Referencia de navegación obsoleta; se restauró un contexto válido".into());
            self.dirty = true;
            return;
        }
        if let Target::Node(id) = &target
            && let Some(node) = index.nodes().get(*id as usize)
            && node.aggregate_generation.is_some()
        {
            if self.worker.is_some() {
                self.notice =
                    Some("Espere a que termine la comprobación actual para abrir Ports".into());
                return;
            }
            let Some(path) = index.relative_path(*id) else {
                self.browser.reconcile(&index);
                self.notice = Some(
                    "Referencia de navegación obsoleta; se restauró el contexto seguro".into(),
                );
                self.dirty = true;
                return;
            };
            self.pending_ports_open = Some(path.clone());
            self.start(Job::LoadPortsDetails(path, self.mode == Mode::Smart));
            return;
        }
        if self.browser.enter(&index, target.clone()) {
            self.row = 0;
            self.dirty = true;
            if self.mode == Mode::Smart
                && !self.smart_running()
                && self.browser.location.groups.is_empty()
            {
                self.rebuild_scene();
                if self.browser.tab == Tab::List {
                    self.refresh_rows(frame(self.width, self.height));
                }
                self.start(Job::Update(self.browser.location.path.clone(), false));
            }
        } else if matches!(target, Target::Node(_)) {
            self.info();
        }
    }
    fn info(&mut self) {
        self.refresh_details();
        self.modal = Some(Modal::Info(self.scene.details.clone(), 0));
    }
    fn mark(&mut self) {
        if !self.can_navigate_index() {
            return;
        }
        if let (Some(index), Some(target)) = (self.index_snapshot(), self.browser.focus.clone()) {
            self.browser.mark(&index, &target);
            self.sync_marks();
        }
    }
    fn sync_marks(&mut self) {
        if let Some(index) = self.index_snapshot() {
            self.marked_bytes = self.browser.marked_total(&index);
            for v in &mut self.scene.blocks {
                if let Target::Node(id) = v.block.target {
                    v.marked = index
                        .relative_path(id)
                        .is_some_and(|path| self.browser.marks.contains(&path));
                }
            }
            for row in &mut self.scene.rows {
                row.marked = index
                    .relative_path(row.id)
                    .is_some_and(|path| self.browser.marks.contains(&path));
            }
            self.refresh_details();
        }
    }
    fn clear_selection(&mut self) {
        if !self.browser.marks.is_empty() {
            self.browser.marks.clear();
            self.sync_marks();
            self.dirty = true;
        }
    }
    fn context(&mut self) {
        let mut items = Vec::new();
        if let Some(index) = self.index_snapshot()
            && !self.browser.focus_is_valid(&index)
        {
            self.browser.reconcile(&index);
            self.notice =
                Some("Referencia de navegación obsoleta; se restauró un contexto válido".into());
            self.dirty = true;
            return;
        }
        if self.can_navigate_index()
            && let Some(index) = self.index_snapshot()
            && let Some(target) = &self.browser.focus
        {
            items.push(("Información".into(), Command::Info));
            match target {
                Target::Node(id) => {
                    let selected = index
                        .relative_path(*id)
                        .is_some_and(|path| self.browser.marks.contains(&path));
                    items.push((
                        if selected {
                            "Deseleccionar"
                        } else {
                            "Seleccionar"
                        }
                        .into(),
                        Command::Mark,
                    ));
                    if index.nodes().get(*id as usize).is_some_and(|node| {
                        node.kind == EntryKind::Directory && index.relative_path(*id).is_some()
                    }) {
                        items.push(("Abrir".into(), Command::Open));
                        items.push(("Actualizar superficialmente".into(), Command::Verify(false)));
                        items.push(("Reescanear directorio".into(), Command::Verify(true)));
                    }
                    if self.smart_running() {
                        items.push(("Eliminar deshabilitado durante Smart".into(), Command::Info));
                    } else if self.auto_compacting() {
                        items.push((
                            "Eliminación deshabilitada durante el mantenimiento de caché".into(),
                            Command::Info,
                        ));
                    } else if self.ports_loading() || self.ports_configuring() {
                        items.push((
                            "Eliminación deshabilitada durante la carga de Ports".into(),
                            Command::Info,
                        ));
                    } else if retrotree::storage::supports_safe_deletion() {
                        items.push(("Eliminar este elemento…".into(), Command::DeleteFocused));
                    }
                }
                Target::Other(_) => items.push(("Abrir".into(), Command::Open)),
                Target::Empty(_) => items.push(("Abrir".into(), Command::Open)),
            }
        }
        if self.browser.tab == Tab::List {
            items.push(("Ordenar por nombre/tamaño".into(), Command::Sort));
        }
        if !self.browser.marks.is_empty() {
            if self.smart_running() {
                items.push((
                    "Eliminación colectiva deshabilitada durante Smart".into(),
                    Command::Info,
                ));
            } else if self.auto_compacting() {
                items.push((
                    "Eliminación colectiva deshabilitada durante el mantenimiento de caché".into(),
                    Command::Info,
                ));
            } else if self.ports_loading() || self.ports_configuring() {
                items.push((
                    "Eliminación colectiva deshabilitada durante la carga de Ports".into(),
                    Command::Info,
                ));
            } else if retrotree::storage::supports_safe_deletion() {
                items.push((
                    format!(
                        "Eliminar {} elementos seleccionados…",
                        self.browser.marks.len()
                    ),
                    Command::DeleteSelected,
                ));
            }
            items.push((
                format!("Limpiar selección ({})", self.browser.marks.len()),
                Command::ClearSelection,
            ));
        }
        self.modal = Some(Modal::Menu("Acciones".into(), items, 0));
    }
    fn confirm_delete(&mut self, selected: bool) {
        if !retrotree::storage::supports_safe_deletion() {
            self.notice =
                Some("La eliminación segura no está disponible en esta plataforma".into());
            return;
        }
        let Some(index) = self.index_snapshot() else {
            return;
        };
        if !index.validate_structure() {
            self.notice = Some(
                "La estructura del índice no es válida; se bloqueó la eliminación por seguridad"
                    .into(),
            );
            return;
        }
        if self.worker.is_some() && !self.smart_running() {
            self.notice = Some("Espere a que termine la operación actual".into());
            return;
        }
        let index = index.as_ref();
        if self.smart_running() {
            self.notice =
                Some("Espere a que finalice la verificación Smart antes de eliminar".into());
            return;
        }
        if !selected && !self.browser.focus_is_valid(index) {
            self.notice = Some(
                "Referencia de navegación obsoleta; se canceló la eliminación por seguridad".into(),
            );
            return;
        }
        let paths = if selected {
            retrotree::browser::normalize_selected_paths(self.browser.marks.iter().cloned())
        } else {
            match &self.browser.focus {
                Some(Target::Node(id)) => index.relative_path(*id).into_iter().collect(),
                _ => Vec::new(),
            }
        };
        if paths.is_empty() {
            self.notice = Some("Seleccione un archivo o una carpeta real".into());
            return;
        }
        if paths.len() > 128 {
            self.notice = Some("Elija como máximo 128 elementos por operación".into());
            return;
        }
        let targets: Vec<_> = paths
            .iter()
            .filter_map(|path| {
                let id = index.find(path)?;
                let entry = index.observed_entry(path)?;
                matches!(entry.kind, EntryKind::File | EntryKind::Directory)
                    .then(|| DeleteTarget {
                        path: path.clone(),
                        kind: entry.kind,
                        identity: entry.identity,
                        modified_ns: entry.modified_ns,
                    })
                    .map(|target| (id, target))
            })
            .collect();
        if targets
            .iter()
            .any(|(id, target)| index.relative_path(*id).as_deref() != Some(target.path.as_path()))
        {
            self.notice = Some(
                "La referencia del índice cambió; se canceló la vista previa por seguridad".into(),
            );
            return;
        }
        if targets.is_empty() {
            self.notice =
                Some("Las agrupaciones virtuales y elementos especiales no se eliminan".into());
            return;
        }
        let mut count = 0u64;
        let mut logical = 0u128;
        let mut allocated = Some(0u128);
        let mut lines = vec![
            if selected {
                format!("Se eliminarán {} elementos seleccionados", targets.len())
            } else {
                format!(
                    "Se eliminará el elemento enfocado · {} objetivo",
                    targets.len()
                )
            },
            "La eliminación es permanente. No hay papelera.".into(),
        ];
        for (id, target) in &targets {
            let node = &index.nodes()[*id as usize];
            count = count.saturating_add(index.subtree_entries(*id));
            logical = logical.saturating_add(u128::from(node.logical));
            allocated =
                allocated.and_then(|sum| node.allocated.map(|n| sum.saturating_add(u128::from(n))));
            lines.push(
                self.root
                    .as_deref()
                    .unwrap_or_else(|| std::path::Path::new(""))
                    .join(&target.path)
                    .display()
                    .to_string(),
            );
        }
        lines.push(format!(
            "Cantidad estimada, incluidos descendientes: {count}"
        ));
        lines.push(format!("Espacio lógico estimado: {}", format_size(logical)));
        lines.push(format!(
            "Espacio físico estimado: {}",
            allocated
                .map(format_size)
                .unwrap_or_else(|| "no disponible".into())
        ));
        lines.push("El espacio libre final se consultará al terminar; puede variar".into());
        self.modal = Some(Modal::DeleteConfirm(
            targets.into_iter().map(|(_, target)| target).collect(),
            lines,
            0,
        ));
    }
    fn menu(&mut self) {
        let mut items = vec![
            ("Estado de índice y caché".into(), Command::Status),
            ("Métrica lógica".into(), Command::Metric(Metric::Logical)),
            ("Métrica física".into(), Command::Metric(Metric::Physical)),
            (
                "Diferencia absoluta".into(),
                Command::Metric(Metric::Difference),
            ),
            (
                format!("Modo de escaneo: {}", mode_name(self.mode)),
                Command::ModeMenu,
            ),
            (
                format!(
                    "Escaneo profundo de Ports: {}",
                    if self.deep_ports {
                        "Activado"
                    } else {
                        "Desactivado"
                    }
                ),
                Command::DeepPorts,
            ),
            ("Cargar caché".into(), Command::Reload),
            ("Escaneo completo".into(), Command::Rebuild),
            ("Compactar caché".into(), Command::Compact),
            (
                if self.smart_running() {
                    "Cancelar verificación Smart"
                } else if self.auto_compacting() {
                    "Cancelar mantenimiento de caché"
                } else {
                    "Cancelar operación"
                }
                .into(),
                Command::Cancel,
            ),
        ];
        if !self.browser.marks.is_empty() {
            items.push((
                format!("Limpiar selección ({})", self.browser.marks.len()),
                Command::ClearSelection,
            ));
        }
        items.push(("Salir".into(), Command::Exit));
        self.modal = Some(Modal::Menu("RetroTree".into(), items, 0));
    }
    fn command(&mut self, c: Command) {
        match c {
            Command::Metric(metric) => {
                if let Some(s) = &self.session {
                    if self.metrics.select(metric, &s.index) {
                        self.metric_chosen = true;
                        self.map_key = None;
                        self.dirty = true;
                        self.message = format!("Métrica: {}", metric.label());
                    } else {
                        self.notice =
                            Some("Espacio físico no disponible para todo el índice".into());
                    }
                }
            }
            Command::Status => {
                let mut lines = vec![
                    format!("Modo {:?} · {}", self.mode, self.message),
                    format!(
                        "Seleccionados: ({}) · {}",
                        self.browser.marks.len(),
                        format_size(self.marked_bytes)
                    ),
                ];
                if let Some(s) = &self.session {
                    lines.push(format!(
                        "Origen {:?} · carga {} ms · caché {}",
                        s.origin,
                        s.load_ms,
                        format_size(s.disk_bytes.into())
                    ));
                    lines.push(format!(
                        "Escaneo completo: {} · {}",
                        date(s.last_full),
                        age(s.last_full)
                    ));
                    lines.push(format!(
                        "Verificación: {} · {}",
                        date(s.last_verified),
                        age(s.last_verified)
                    ));
                    lines.push(format!(
                        "Actualización {} ms · +{} -{} ~{}",
                        s.update_ms, s.changes.added, s.changes.removed, s.changes.modified
                    ));
                    lines.push(format!(
                        "Volumen: {}",
                        self.capacity
                            .map(|(t, f)| format!(
                                "{} usados / {} libres",
                                format_size(t.saturating_sub(f).into()),
                                format_size(f.into())
                            ))
                            .unwrap_or_else(|| "capacidad no disponible".into())
                    ));
                    lines.push("Las ramas no visitadas pueden estar desactualizadas.".into());
                    lines.extend(
                        s.issues
                            .iter()
                            .take(3)
                            .map(|(p, e)| format!("{}: {e}", p.display())),
                    );
                }
                self.modal = Some(Modal::Info(lines, 0));
            }
            Command::Sort => {
                self.sort_name = !self.sort_name;
                self.dirty = true;
                self.message = if self.sort_name {
                    "Orden por nombre"
                } else {
                    "Orden por tamaño"
                }
                .into();
            }
            Command::Info => self.info(),
            Command::Open => self.open(),
            Command::Mark => self.mark(),
            Command::DeleteFocused => self.confirm_delete(false),
            Command::DeleteSelected => self.confirm_delete(true),
            Command::ClearSelection => self.clear_selection(),
            Command::ModeMenu => {
                self.modal = Some(Modal::Menu(
                    "Modo de escaneo".into(),
                    vec![
                        (
                            format!(
                                "{} Inteligente · verifica cambios",
                                if self.mode == Mode::Smart {
                                    "[actual]"
                                } else {
                                    ""
                                }
                            ),
                            Command::Mode(Mode::Smart),
                        ),
                        (
                            format!(
                                "{} Manual · actualiza bajo solicitud",
                                if self.mode == Mode::Manual {
                                    "[actual]"
                                } else {
                                    ""
                                }
                            ),
                            Command::Mode(Mode::Manual),
                        ),
                        (
                            format!(
                                "{} Completo · recorre la raíz",
                                if self.mode == Mode::Full {
                                    "[actual]"
                                } else {
                                    ""
                                }
                            ),
                            Command::Mode(Mode::Full),
                        ),
                    ],
                    0,
                ));
            }
            Command::Cancel => {
                if let Some(w) = &self.worker {
                    w.cancel();
                    self.message = if self.activity == "Eliminando…" {
                        "Cancelando; lo eliminado no se recupera".into()
                    } else {
                        "Cancelando".into()
                    };
                }
            }
            Command::Exit => self.request_exit(),
            Command::Mode(m) => {
                if self.worker.is_some() {
                    self.notice =
                        Some("Espere a que termine la operación antes de cambiar el modo".into());
                    return;
                }
                let previous = self.mode;
                if previous == m {
                    self.message = format!("Modo de escaneo: {}", mode_name(m));
                    return;
                }
                self.mode = m;
                self.message = format!("Modo de escaneo: {}", mode_name(m));
                if let Err(error) = save_mode(&self.dir, m) {
                    self.notice = Some(format!("No se pudo guardar la preferencia: {error}"));
                }
                if m == Mode::Full {
                    self.command(Command::Rebuild);
                } else if m == Mode::Smart
                    && previous != Mode::Smart
                    && self
                        .session
                        .as_ref()
                        .is_some_and(|s| s.origin == retrotree::filesystem::cache::Origin::Cache)
                {
                    self.start(Job::SmartRefresh);
                }
            }
            Command::DeepPorts => {
                if self.worker.is_some() {
                    self.notice = Some("Espere a que termine la operación actual".into());
                    return;
                }
                if self.ports_detail_prefix.is_some() {
                    self.notice =
                        Some("Vuelva al índice de Ports para cambiar esta preferencia".into());
                    return;
                }
                let enabled = !self.deep_ports;
                if let Err(error) = save_deep_ports(&self.dir, enabled) {
                    self.notice = Some(format!("No se pudo guardar la preferencia: {error}"));
                    return;
                }
                self.deep_ports = enabled;
                if self.session.is_some() {
                    self.start(Job::ConfigureDeepPorts(enabled));
                } else {
                    self.message = format!(
                        "Escaneo profundo de Ports {}",
                        if enabled { "activado" } else { "desactivado" }
                    );
                }
                self.dirty = true;
            }
            Command::Rebuild | Command::Reload => {
                let rebuild = matches!(c, Command::Rebuild);
                if let Some(root) = self.root.clone() {
                    self.start(Job::Open(root, rebuild, self.deep_ports));
                }
            }
            Command::Compact => self.start(Job::Compact),
            Command::Verify(recursive) => {
                if let Some(index) = self.index_snapshot() {
                    let path = match &self.browser.focus {
                        Some(Target::Node(id)) => {
                            let Some(target_path) = index.relative_path(*id) else {
                                self.notice = Some(
                                    "Referencia de navegación obsoleta; no se inició la actualización".into(),
                                );
                                return;
                            };
                            if index.nodes()[*id as usize].kind == EntryKind::Directory {
                                target_path
                            } else {
                                target_path
                                    .parent()
                                    .map(std::path::Path::to_owned)
                                    .unwrap_or_default()
                            }
                        }
                        _ => self.browser.location.path.clone(),
                    };
                    self.start(Job::Update(path, recursive));
                }
            }
        }
    }
    fn action(&mut self, a: Action) {
        let font = frame(self.width, self.height).font;
        let (width, height) = (self.width, self.height);
        if let Some(modal) = &mut self.modal {
            match (modal, a) {
                (Modal::Menu(_, items, i), Action::Up) if !items.is_empty() => {
                    *i = (*i + items.len() - 1) % items.len()
                }
                (Modal::Menu(_, items, i), Action::Down) if !items.is_empty() => {
                    *i = (*i + 1) % items.len()
                }
                (Modal::Menu(_, items, i), Action::A) if *i < items.len() => {
                    let command = items[*i].1.clone();
                    self.modal = None;
                    self.command(command);
                }
                (
                    Modal::Info(lines, offset) | Modal::DeleteConfirm(_, lines, offset),
                    Action::Down,
                ) => {
                    let view = modal_layout(width, height, font, lines.len(), *offset);
                    *offset = (view.start + 1).min(lines.len().saturating_sub(view.visible));
                }
                (
                    Modal::Info(lines, offset) | Modal::DeleteConfirm(_, lines, offset),
                    Action::Up,
                ) => {
                    *offset = modal_layout(width, height, font, lines.len(), *offset)
                        .start
                        .saturating_sub(1);
                }
                (Modal::DeleteConfirm(targets, _, _), Action::A) => {
                    let targets = targets.clone();
                    self.modal = None;
                    self.start(Job::Delete(targets));
                }
                (_, Action::B | Action::Start) => self.modal = None,
                _ => {}
            }
            return;
        }
        // SDL may deliver several actions before the next frame is drawn.
        // Resolve navigation against the latest location and depth for each one.
        if self.dirty && self.can_navigate_index() {
            self.rebuild_scene();
            if self.browser.tab == Tab::List {
                self.refresh_rows(frame(self.width, self.height));
            }
        }
        match a {
            Action::Start => self.menu(),
            Action::Y => self.context(),
            Action::A => self.open(),
            Action::B => {
                if self.ports_loading() {
                    self.pending_ports_open = None;
                    if let Some(worker) = &self.worker {
                        worker.cancel();
                    }
                    self.message = "Cancelando carga detallada de Ports".into();
                } else if self.smart_running() || self.auto_compacting() || self.ports_configuring()
                {
                    if self.browser.tab == Tab::Units {
                        self.browser.tab = Tab::Map;
                    } else if !self.browser.back() {
                        self.menu();
                    }
                    self.row = 0;
                    self.dirty = true;
                } else if let Some(w) = &self.worker {
                    w.cancel();
                    self.message = if self.activity == "Eliminando…" {
                        "Cancelando; lo eliminado no se recupera".into()
                    } else {
                        "Cancelando".into()
                    };
                } else if self.browser.tab == Tab::Units {
                    self.browser.tab = Tab::Map;
                    self.dirty = true;
                } else {
                    let was_real = self.browser.location.groups.is_empty();
                    if self.browser.back() {
                        self.row = 0;
                        self.dirty = true;
                        if self.mode == Mode::Smart
                            && was_real
                            && self.browser.location.groups.is_empty()
                            && !self.smart_running()
                            && !self.auto_compacting()
                            && self.can_navigate_index()
                        {
                            self.rebuild_scene();
                            if self.browser.tab == Tab::List {
                                self.refresh_rows(frame(self.width, self.height));
                            }
                            self.start(Job::Update(self.browser.location.path.clone(), false));
                        }
                    } else {
                        self.menu();
                    }
                }
            }
            Action::L1 => self.switch_tab(false),

            Action::R1 => self.switch_tab(true),
            Action::L2 | Action::R2 => {
                self.browser.depth = if matches!(a, Action::L2) {
                    self.browser.depth.saturating_sub(1).max(1)
                } else {
                    (self.browser.depth + 1).min(MAX_DEPTH)
                };
                self.dirty = true;
            }
            Action::X => self.mark(),
            Action::Select => self.clear_selection(),
            Action::Up | Action::Down | Action::Left | Action::Right => {
                if self.browser.tab == Tab::Units {
                    if !self.roots.is_empty() {
                        self.unit = if matches!(a, Action::Up | Action::Left) {
                            self.unit.saturating_sub(1)
                        } else {
                            (self.unit + 1).min(self.roots.len() - 1)
                        };
                    }
                } else if self.can_navigate_index() && self.browser.tab == Tab::List {
                    if !self.list.is_empty() {
                        self.row = if matches!(a, Action::Up | Action::Left) {
                            self.row.saturating_sub(1)
                        } else {
                            (self.row + 1).min(self.list.len() - 1)
                        };
                        self.browser.focus = Some(Target::Node(self.list[self.row]));
                        self.refresh_details();
                    }
                } else if self.can_navigate_index() {
                    let blocks = &self.scene.blocks;
                    let current = blocks
                        .iter()
                        .position(|v| Some(&v.block.target) == self.browser.focus.as_ref())
                        .unwrap_or(0);
                    let dir = match a {
                        Action::Up => Direction::Up,
                        Action::Down => Direction::Down,
                        Action::Left => Direction::Left,
                        _ => Direction::Right,
                    };
                    let next = map_neighbor(blocks, current, dir);
                    if let Some(i) = next {
                        self.browser.focus = Some(blocks[i].block.target.clone());
                        self.refresh_details();
                    }
                }
            }
        }
        self.release_ports_detail_if_outside();
    }
    fn resize(&mut self, w: u32, h: u32) {
        if self.width != w || self.height != h {
            self.width = w;
            self.height = h;
            match &mut self.modal {
                Some(Modal::Info(lines, offset)) | Some(Modal::DeleteConfirm(_, lines, offset)) => {
                    *offset = modal_layout(w, h, frame(w, h).font, lines.len(), *offset).start;
                }
                _ => {}
            }
            self.dirty = true;
        }
    }
}

impl App {
    fn release_ports_detail_if_outside(&mut self) {
        let Some(prefix) = self.ports_detail_prefix.clone() else {
            return;
        };
        if self.browser.location.path.starts_with(&prefix) {
            return;
        }
        let checkpoint = self
            .index_snapshot()
            .map(|index| self.browser.checkpoint(&index, None));
        if let Some(view_index) = self.view_index.as_ref() {
            retrotree::filesystem::cache::smart_trace_event(
                "view_index_discard_started",
                format_args!(
                    "installation={} index_identity={:p} nodes={} app_generation={}",
                    prefix.display(),
                    std::sync::Arc::as_ptr(view_index),
                    view_index.nodes().len(),
                    self.generation
                ),
            );
            retrotree::filesystem::cache::smart_trace_ports_siblings(
                "before_view_index_discard",
                &prefix,
                view_index,
            );
        }
        self.ports_detail_prefix = None;
        if let Some(session) = &self.session {
            self.view_index = Some(std::sync::Arc::clone(&session.index));
            retrotree::filesystem::cache::smart_trace_event(
                "view_index_discarded",
                format_args!(
                    "installation={} base_identity={:p} nodes={} cache_revision={}",
                    prefix.display(),
                    std::sync::Arc::as_ptr(&session.index),
                    session.index.nodes().len(),
                    session.cache_diagnostics().records
                ),
            );
            retrotree::filesystem::cache::smart_trace_ports_siblings(
                "after_view_index_discard",
                &prefix,
                &session.index,
            );
            if let Some(checkpoint) = checkpoint {
                self.browser.restore(&session.index, checkpoint);
            } else {
                self.browser.reconcile(&session.index);
            }
            self.marked_bytes = self.browser.marked_total(&session.index);
        }
        self.generation = self.generation.wrapping_add(1);
        self.map_key = None;
        self.dirty = true;
    }

    fn refresh_rows(&mut self, f: Frame) {
        let Some(index) = self.index_snapshot() else {
            return;
        };
        let index = index.as_ref();
        let row_h = u32::from(f.font) + 8;
        let visible = (f.map.h / row_h).max(1) as usize;
        let start = self
            .row
            .saturating_sub(visible / 2)
            .min(self.list.len().saturating_sub(visible));
        self.scene.rows = self
            .list
            .iter()
            .skip(start)
            .take(visible)
            .map(|&id| {
                let n = &index.nodes()[id as usize];
                Row {
                    id,
                    label: n.name.to_string_lossy().into_owned(),
                    kind: n.kind,
                    size: self.metrics.weight(index, id),
                    marked: index
                        .relative_path(id)
                        .is_some_and(|path| self.browser.marks.contains(&path)),
                }
            })
            .collect();
        self.scene.total_rows = self.list.len();
    }
    fn draw(&self, c: &mut Canvas<Window>, t: &mut Text<'_>) -> Result<(), String> {
        let f = frame(self.width, self.height);
        let active_index = self.index_snapshot();
        c.set_draw_color(BG);
        c.clear();
        fill(c, f.header, PANEL)?;
        fill(c, f.tabs, PANEL)?;
        fill(c, f.detail, PANEL)?;
        fill(c, f.footer, PANEL)?;
        let active = self
            .root
            .as_ref()
            .map(|p| {
                p.file_name()
                    .unwrap_or(p.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_else(|| "Sin unidad".into());
        let title_width = if self.width < 500 {
            self.width.saturating_sub(12)
        } else {
            240
        };
        t.draw(
            c,
            concat!("RetroTree ", env!("CARGO_PKG_VERSION")),
            rect(6, 0, title_width, f.header.h),
            f.font + 1,
            ACCENT,
        )?;
        let active = if self.width >= 500 {
            self.capacity
                .map(|(total, free)| {
                    format!(
                        "{active} · {} usados / {} libres",
                        format_size(total.saturating_sub(free).into()),
                        format_size(free.into())
                    )
                })
                .unwrap_or(active)
        } else {
            active
        };
        if self.width >= 500 {
            t.draw(
                c,
                &active,
                rect(246, 0, self.width.saturating_sub(252), f.header.h),
                f.font,
                MUTED,
            )?;
        }
        for (i, (tab, label, icon)) in [
            (Tab::Map, "Mapa", IconName::GridView),
            (Tab::List, "Lista", IconName::List),
            (Tab::Units, "Unidades", IconName::Storage),
        ]
        .iter()
        .enumerate()
        {
            let w = self.width / 3;
            let r = rect((i as u32 * w) as i32, f.tabs.y, w, f.tabs.h);
            if *tab == self.browser.tab {
                fill(c, r, Color::RGB(39, 55, 72))?;
                fill(c, rect(r.x, r.y + r.h as i32 - 2, r.w, 2), ACCENT)?;
            }
            let icon_size = (u32::from(f.font) + 2).min(r.h.saturating_sub(4));
            t.icon(
                c,
                *icon,
                rect(r.x + 5, r.y + 2, icon_size, icon_size),
                MUTED,
            )?;
            t.draw(
                c,
                label,
                rect(
                    r.x + 9 + icon_size as i32,
                    r.y,
                    r.w.saturating_sub(14 + icon_size),
                    r.h,
                ),
                f.font,
                if *tab == self.browser.tab {
                    WHITE
                } else {
                    MUTED
                },
            )?;
        }
        let path = self
            .root
            .as_ref()
            .map(|p| {
                let path = format!(
                    "{}/{}",
                    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy(),
                    self.browser.location.path.display()
                );
                if self.browser.location.empty_group {
                    let count = self.browser.location.groups.last().map_or(0, Vec::len);
                    format!("{path} · vacíos ({count})")
                } else {
                    path
                }
            })
            .unwrap_or_default();
        let status = if self.notice.is_some() && self.activity == "Comprobando cambios…" {
            "Verificación fallida"
        } else if self.worker.is_some() {
            self.activity
        } else {
            match self.session.as_ref() {
                Some(s) if !s.index.nodes()[0].complete => "Índice global incompleto",
                Some(s)
                    if s.origin == retrotree::filesystem::cache::Origin::Cache
                        || s.last_verified != s.last_full =>
                {
                    "Caché · verificación parcial"
                }
                Some(_) => "Escaneo completo finalizado",
                None => "",
            }
        };
        let current_complete = self.session.as_ref().and_then(|session| {
            session
                .index
                .find(&self.browser.location.path)
                .map(|id| session.index.nodes()[id as usize].complete)
        });
        let status_line = if self.smart_running() {
            let (route, reason, dirs, entries) = self.worker.as_ref().map_or_else(
                || {
                    (
                        "directorio actual".to_owned(),
                        "comprobación superficial".to_owned(),
                        0,
                        0,
                    )
                },
                |worker| {
                    let progress = worker.progress.lock().unwrap_or_else(|e| e.into_inner());
                    (
                        progress.current_directory.display().to_string(),
                        progress.current_reason.clone(),
                        progress.directories,
                        progress.entries,
                    )
                },
            );
            let route = if route.is_empty() {
                self.smart_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "raíz".into())
            } else {
                route
            };
            format!(
                "Smart · {} · {} · {} directorios acumulados / {} entradas acumuladas",
                reason, route, dirs, entries
            )
        } else if self.width < 500 {
            format!(
                "{status} · actual {}",
                match current_complete {
                    Some(true) => "completo",
                    Some(false) => "incompleto",
                    None => "no disponible",
                }
            )
        } else {
            format!(
                "{status} · directorio actual {} · nivel {} · {}",
                match current_complete {
                    Some(true) => "completo",
                    Some(false) => "incompleto",
                    None => "no disponible",
                },
                self.browser.depth,
                self.metrics.metric.label()
            )
        };
        let half = f.path.h / 2;
        t.draw(
            c,
            &short_path(&path, f.path.w.saturating_sub(10), f.font.min(12)),
            rect(f.path.x + 5, f.path.y, f.path.w.saturating_sub(10), half),
            f.font.min(12),
            MUTED,
        )?;
        t.draw(
            c,
            &status_line,
            rect(
                f.path.x + 5,
                f.path.y + half as i32,
                f.path.w.saturating_sub(10),
                half,
            ),
            f.font.min(12),
            MUTED,
        )?;
        if let Some((total, free)) = self.capacity
            && total > 0
        {
            let used = total.saturating_sub(free);
            let width = (u128::from(used) * u128::from(f.path.w) / u128::from(total)) as u32;
            fill(
                c,
                rect(0, f.path.y + f.path.h as i32 - 2, f.path.w, 2),
                Color::RGB(47, 57, 70),
            )?;
            fill(c, rect(0, f.path.y + f.path.h as i32 - 2, width, 2), ACCENT)?;
        }
        match self.browser.tab {
            Tab::Map => {
                for v in &self.scene.blocks {
                    let r = v.block.rect;
                    let other = matches!(v.block.target, Target::Other(_) | Target::Empty(_));
                    fill(
                        c,
                        r,
                        if other {
                            Color::RGB(65, 70, 80)
                        } else {
                            palette(v.block.color_root, v.block.level)
                        },
                    )?;
                    outline(c, r, Color::RGB(20, 27, 36))?;
                    if r.w >= u32::from(f.font) * 4 && r.h >= u32::from(f.font) + 6 {
                        let size = (u32::from(f.font) + 2).min(24);
                        let icon = if other {
                            IconName::FolderCopy
                        } else if v.marked {
                            IconName::CheckBox
                        } else {
                            icon_for(v.kind)
                        };
                        t.icon(c, icon, rect(r.x + 3, r.y + 2, size, size), WHITE)?;
                        let flag = if !v.complete && !other { " !" } else { "" };
                        let label = format!("{}{flag}", v.label);
                        t.draw(
                            c,
                            &label,
                            rect(
                                r.x + 6 + size as i32,
                                r.y + 1,
                                r.w.saturating_sub(10 + size),
                                u32::from(f.font) + 2,
                            ),
                            f.font,
                            if v.marked {
                                WARN
                            } else if other || v.block.level == 0 {
                                WHITE
                            } else {
                                Color::RGB(201, 207, 212)
                            },
                        )?;
                    }
                    if v.marked {
                        outline(c, r, WARN)?;
                    }
                }
                if let Some(v) = self
                    .scene
                    .blocks
                    .iter()
                    .find(|v| Some(&v.block.target) == self.browser.focus.as_ref())
                {
                    outline(c, v.block.rect, Color::RGB(255, 255, 255))?;
                    outline(c, v.block.rect.inset(1), ACCENT)?;
                }
                if self.scene.blocks.is_empty() {
                    t.draw(
                        c,
                        "Sin bloques visibles. Consulte Lista.",
                        f.map,
                        f.font,
                        MUTED,
                    )?;
                }
            }
            Tab::List => {
                let rh = u32::from(f.font) + 8;
                for (i, row) in self.scene.rows.iter().enumerate() {
                    let r = rect(f.map.x, f.map.y + (i as u32 * rh) as i32, f.map.w, rh);
                    if Some(&Target::Node(row.id)) == self.browser.focus.as_ref() {
                        fill(c, r, Color::RGB(39, 55, 72))?;
                        outline(c, r, ACCENT)?;
                    }
                    let size_label = format_size(row.size.into());
                    let sw = (u32::from(f.font) * 7).min(r.w / 3);
                    let size = (u32::from(f.font) + 2).min(rh.saturating_sub(4));
                    t.icon(
                        c,
                        if row.marked {
                            IconName::Check
                        } else {
                            icon_for(row.kind)
                        },
                        rect(r.x + 4, r.y + 2, size, size),
                        MUTED,
                    )?;
                    t.draw(
                        c,
                        &row.label,
                        rect(
                            r.x + 8 + size as i32,
                            r.y,
                            r.w.saturating_sub(sw + size + 12),
                            rh,
                        ),
                        f.font,
                        if row.marked { WARN } else { WHITE },
                    )?;
                    t.draw(
                        c,
                        &size_label,
                        rect(r.x + r.w as i32 - sw as i32, r.y, sw, rh),
                        f.font,
                        MUTED,
                    )?;
                }
                if self.scene.total_rows == 0 {
                    t.draw(c, "Lista vacía", f.map, f.font, MUTED)?;
                }
            }
            Tab::Units => {
                let rh = u32::from(f.font) + 12;
                for (i, root) in self.roots.iter().enumerate() {
                    let r = rect(f.map.x, f.map.y + (i as u32 * rh) as i32, f.map.w, rh);
                    if i == self.unit {
                        fill(c, r, PANEL)?;
                        outline(c, r, ACCENT)?;
                    }
                    let size = (u32::from(f.font) + 2).min(rh.saturating_sub(4));
                    t.icon(
                        c,
                        IconName::Storage,
                        rect(r.x + 4, r.y + 2, size, size),
                        MUTED,
                    )?;
                    t.draw(
                        c,
                        &root.display().to_string(),
                        rect(
                            r.x + 8 + size as i32,
                            r.y,
                            r.w.saturating_sub(size + 12),
                            rh,
                        ),
                        f.font,
                        WHITE,
                    )?;
                }
                if self.roots.is_empty() {
                    t.draw(c, "Sin raíces verificadas", f.map, f.font, MUTED)?;
                }
            }
        }
        for (i, s) in self
            .scene
            .details
            .iter()
            .rev()
            .take(3)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .enumerate()
        {
            let r = line(f.detail, i as u32);
            if i == 0 && !self.browser.marks.is_empty() {
                let counter = format!("Seleccionados: ({})", self.browser.marks.len());
                let counter_width = t.measured_width(&counter, f.font).min(r.w);
                let gap = 8;
                let left_width = r.w.saturating_sub(counter_width.saturating_add(gap));
                t.draw(c, s, rect(r.x, r.y, left_width, r.h), f.font, WHITE)?;
                t.draw(
                    c,
                    &counter,
                    rect(
                        r.x + r.w.saturating_sub(counter_width) as i32,
                        r.y,
                        counter_width,
                        r.h,
                    ),
                    f.font,
                    WARN,
                )?;
            } else if i == 2
                && let Some(Target::Node(id)) = &self.browser.focus
                && active_index.is_some()
                && let Some((parent, leaf)) = s.rsplit_once(['/', '\\'])
            {
                let separator = if s.contains('\\') { "\\" } else { "/" };
                let separator_width = t.measured_width(separator, f.font);
                let leaf_text = fit_text_by_width(
                    leaf,
                    r.w.saturating_sub(separator_width),
                    f.font,
                    |text, size| t.measured_width(text, size),
                );
                let leaf_width = t.measured_width(&leaf_text, f.font);
                let parent_width =
                    r.w.saturating_sub(leaf_width.saturating_add(separator_width));
                let marked = self.node_is_marked(*id);
                let parent_text = fit_text_by_width(parent, parent_width, f.font, |text, size| {
                    t.measured_width(text, size)
                });
                let measured_parent = t.measured_width(&parent_text, f.font);
                t.draw(
                    c,
                    &parent_text,
                    rect(r.x, r.y, measured_parent, r.h),
                    f.font,
                    MUTED,
                )?;
                t.draw(
                    c,
                    separator,
                    rect(r.x + measured_parent as i32, r.y, separator_width, r.h),
                    f.font,
                    MUTED,
                )?;
                t.draw(
                    c,
                    &leaf_text,
                    rect(
                        r.x + measured_parent as i32 + separator_width as i32,
                        r.y,
                        leaf_width,
                        r.h,
                    ),
                    f.font,
                    if marked {
                        WARN
                    } else {
                        Color::RGB(106, 204, 126)
                    },
                )?;
            } else {
                t.draw(c, s, r, f.font, if i == 0 { WHITE } else { MUTED })?;
            }
        }
        let footer = if let Some(w) = &self.worker {
            let p = w.progress.lock().unwrap_or_else(|e| e.into_inner());
            if self.activity == "Eliminando…" {
                format!(
                    "B Cancelar · {} archivos · {} carpetas · {} ms",
                    p.files,
                    p.directories,
                    self.started.elapsed().as_millis()
                )
            } else {
                format!(
                    "B Cancelar · {} entradas · {} ms",
                    p.entries,
                    self.started.elapsed().as_millis()
                )
            }
        } else if let Some(error) = &self.notice {
            format!("Error: {error} · Start: estado")
        } else {
            format!(
                "A Abrir B Atrás X Seleccionar Y Acciones · {} ({})",
                self.browser.marks.len(),
                format_size(self.marked_bytes)
            )
        };
        let compact_controls = self.width < 720;
        let control_row_count = if compact_controls { 3 } else { 2 };
        let fh = f.footer.h / control_row_count;
        if self.worker.is_some() || self.notice.is_some() {
            t.draw(
                c,
                &footer,
                rect(5, f.footer.y, self.width.saturating_sub(10), fh),
                f.font,
                ACCENT,
            )?;
        } else {
            let cell = self.width / 4;
            let size = fh.saturating_sub(1).clamp(12, 20);
            let focused_selected = self
                .focused_path()
                .is_some_and(|path| self.browser.marks.contains(&path));
            let labels = [
                ("A", "Abrir", ACCENT),
                ("B", "Atrás", Color::RGB(255, 147, 147)),
                (
                    "X",
                    if focused_selected {
                        "Deseleccionar"
                    } else {
                        "Seleccionar"
                    },
                    Color::RGB(143, 185, 255),
                ),
                ("Y", "Acciones", WARN),
            ];
            let widths = if self.width < 500 {
                let a = self.width * 18 / 100;
                let b = a;
                let x = self.width * 40 / 100;
                [a, b, x, self.width.saturating_sub(a + b + x)]
            } else {
                [cell; 4]
            };
            let mut x = 4i32;
            for (i, (button, label, color)) in labels.into_iter().enumerate() {
                let cell_width = widths[i];
                t.button(c, button, rect(x, f.footer.y, size, size), color)?;
                t.draw(
                    c,
                    label,
                    rect(
                        x + size as i32 + 3,
                        f.footer.y,
                        cell_width.saturating_sub(size + 9),
                        fh,
                    ),
                    f.font.min(13),
                    WHITE,
                )?;
                x += cell_width as i32;
            }
        }
        let secondary_rows: &[&[(&str, &str)]] = if compact_controls {
            &[
                &[("L1/R1", "Pestaña"), ("L2/R2", "Nivel")],
                &[("Start", "Menú principal"), ("Select", "Limpiar selección")],
            ]
        } else {
            &[&[
                ("L1/R1", "Pestaña"),
                ("L2/R2", "Nivel"),
                ("Start", "Menú principal"),
                ("Select", "Limpiar selección"),
            ]]
        };
        let secondary_y = f.footer.y + fh as i32;
        for (row, controls) in secondary_rows.iter().enumerate() {
            let row_y = secondary_y + row as i32 * fh as i32;
            let cell = self.width / controls.len() as u32;
            for (i, (key, label)) in controls.iter().enumerate() {
                let x = (i as u32 * cell + 4) as i32;
                let key_size = f.font.min(12);
                let key_w = t
                    .measured_width(key, key_size)
                    .saturating_add(12)
                    .min(cell.saturating_sub(30));
                if key_w >= 25 && fh >= 12 {
                    outline(c, rect(x, row_y + 1, key_w, fh - 2), MUTED)?;
                    t.draw_centered(
                        c,
                        key,
                        rect(x + 2, row_y + 1, key_w.saturating_sub(4), fh - 2),
                        key_size,
                        WHITE,
                    )?;
                    t.draw(
                        c,
                        label,
                        rect(
                            x + key_w as i32 + 3,
                            row_y,
                            cell.saturating_sub(key_w + 9),
                            fh,
                        ),
                        key_size,
                        MUTED,
                    )?;
                }
            }
        }
        if let Some(modal) = &self.modal {
            let (title, lines, selected, offset) = match modal {
                Modal::Menu(title, items, i) => (
                    title.as_str(),
                    items.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(),
                    Some(*i),
                    0,
                ),
                Modal::Info(lines, offset) => (
                    "Información",
                    lines.iter().map(String::as_str).collect(),
                    None,
                    *offset,
                ),
                Modal::DeleteConfirm(_, lines, offset) => (
                    "Confirmar eliminación permanente",
                    lines.iter().map(String::as_str).collect(),
                    None,
                    *offset,
                ),
            };
            let initial = modal_layout(self.width, self.height, f.font, lines.len(), offset);
            let offset = selected.map_or(offset, |i| i.saturating_sub(initial.visible / 2));
            let view = modal_layout(self.width, self.height, f.font, lines.len(), offset);
            let (rh, count, start, boxr) = (view.row_height, view.visible, view.start, view.bounds);
            let w = boxr.w;
            fill(c, boxr, PANEL)?;
            outline(c, boxr, ACCENT)?;
            let icon_size = rh.saturating_sub(5).min(24);
            t.icon(
                c,
                IconName::MoreVert,
                rect(boxr.x + 5, boxr.y + 3, icon_size, icon_size),
                ACCENT,
            )?;
            t.draw(
                c,
                title,
                rect(
                    boxr.x + 10 + icon_size as i32,
                    boxr.y + 2,
                    w.saturating_sub(16 + icon_size),
                    rh,
                ),
                f.font,
                ACCENT,
            )?;
            for (j, s) in lines.iter().skip(start).take(count).enumerate() {
                let r = rect(
                    boxr.x + 4,
                    boxr.y + 4 + ((j + 1) as u32 * rh) as i32,
                    w.saturating_sub(8),
                    rh,
                );
                if selected == Some(start + j) {
                    fill(c, r, Color::RGB(39, 55, 72))?;
                    outline(c, r, ACCENT)?;
                }
                if let Modal::Menu(_, items, _) = modal {
                    let icon = items[start + j].1.icon();
                    t.icon(c, icon, rect(r.x + 3, r.y + 2, icon_size, icon_size), MUTED)?;
                    let text_color = WHITE;
                    t.draw(
                        c,
                        s,
                        rect(
                            r.x + 7 + icon_size as i32,
                            r.y,
                            r.w.saturating_sub(icon_size + 10),
                            r.h,
                        ),
                        f.font,
                        text_color,
                    )?;
                } else {
                    t.draw(c, s, r, f.font, WHITE)?;
                }
            }
            t.draw(
                c,
                if matches!(modal, Modal::DeleteConfirm(..)) {
                    "A eliminar permanentemente · B volver"
                } else if selected.is_some() {
                    "A seleccionar · B / Start cerrar"
                } else {
                    "B / Start cerrar"
                },
                rect(
                    boxr.x + 5,
                    boxr.y + 4 + ((count + 1) as u32 * rh) as i32,
                    w.saturating_sub(10),
                    rh,
                ),
                f.font,
                MUTED,
            )?;
        }
        Ok(())
    }
}
fn key(k: Keycode) -> Option<Action> {
    Some(match k {
        Keycode::Up => Action::Up,
        Keycode::Down => Action::Down,
        Keycode::Left => Action::Left,
        Keycode::Right => Action::Right,
        Keycode::Return | Keycode::Space => Action::A,
        Keycode::Escape | Keycode::Backspace => Action::B,
        Keycode::X => Action::X,
        Keycode::Y => Action::Y,
        Keycode::Q => Action::L1,
        Keycode::E => Action::R1,
        Keycode::LeftBracket => Action::L2,
        Keycode::RightBracket => Action::R2,
        Keycode::F1 => Action::Start,
        Keycode::Tab => Action::Select,
        _ => return None,
    })
}
fn button(b: Button) -> Option<Action> {
    Some(match b {
        Button::DPadUp => Action::Up,
        Button::DPadDown => Action::Down,
        Button::DPadLeft => Action::Left,
        Button::DPadRight => Action::Right,
        Button::A => Action::A,
        Button::B => Action::B,
        Button::X => Action::X,
        Button::Y => Action::Y,
        Button::LeftShoulder => Action::L1,
        Button::RightShoulder => Action::R1,
        Button::Start => Action::Start,
        Button::Back => Action::Select,
        _ => return None,
    })
}
fn route_chord(
    app: &mut App,
    chord: &mut ExitChord,
    source: ChordSource,
    action: Action,
    down: bool,
) {
    match chord.update(source, action, down) {
        ChordOutcome::Wait => {}
        ChordOutcome::Action(action) => app.action(action),
        ChordOutcome::Exit => app.request_exit(),
    }
}
fn process_navigation_repeats(
    app: &mut App,
    navigation: &mut NavigationEdges,
    now: Instant,
) -> bool {
    let repeats = navigation.repeats(now);
    if repeats.is_empty() {
        return false;
    }
    for (_, direction) in repeats {
        app.action(match direction {
            DigitalDirection::Up => Action::Up,
            DigitalDirection::Down => Action::Down,
            DigitalDirection::Left => Action::Left,
            DigitalDirection::Right => Action::Right,
        });
    }
    if app.browser.tab == Tab::List {
        app.refresh_rows(frame(app.width, app.height));
    }
    true
}
fn controller_down_action(event: &Event) -> Option<(u32, Action)> {
    let Event::ControllerButtonDown {
        which,
        button: pressed,
        ..
    } = event
    else {
        return None;
    };
    if matches!(
        pressed,
        Button::DPadUp | Button::DPadDown | Button::DPadLeft | Button::DPadRight
    ) {
        return None;
    }
    Some((*which, button(*pressed)?))
}
pub fn run(root: Option<PathBuf>, dir: Option<PathBuf>, smoke: bool) -> Result<(), String> {
    retrotree::startup_trace::event("gui_run_enter", format_args!("smoke={smoke}"));
    let stage_started = Instant::now();
    let sdl = sdl2::init()?;
    retrotree::startup_trace::event(
        "sdl_init_complete",
        format_args!("duration_us={}", stage_started.elapsed().as_micros()),
    );
    let stage_started = Instant::now();
    let video = sdl.video()?;
    let controllers = sdl.game_controller()?;
    let joysticks = sdl.joystick()?;
    retrotree::startup_trace::event(
        "sdl_subsystems_complete",
        format_args!("duration_us={}", stage_started.elapsed().as_micros()),
    );
    let stage_started = Instant::now();
    let mut raw: Vec<_> = (0..joysticks.num_joysticks()?)
        .filter(|&i| !controllers.is_game_controller(i))
        .filter_map(|i| joysticks.open(i).ok())
        .collect();
    let raw_buttons = raw_mapping();
    let mut opened_controllers: Vec<_> = (0..controllers.num_joysticks()?)
        .filter_map(|i| controllers.open(i).ok())
        .collect();
    retrotree::startup_trace::event(
        "controller_enumeration_complete",
        format_args!(
            "duration_us={} raw={} controllers={}",
            stage_started.elapsed().as_micros(),
            raw.len(),
            opened_controllers.len()
        ),
    );
    let stage_started = Instant::now();
    let mut window_builder = video.window("RetroTree", 640, 480);
    window_builder.position_centered().resizable();
    if std::env::var_os("RETROTREE_FULLSCREEN").as_deref() == Some(std::ffi::OsStr::new("1")) {
        window_builder.fullscreen_desktop();
    }
    let window = window_builder.build().map_err(|e| e.to_string())?;
    let mut canvas = window.into_canvas().build().map_err(|e| e.to_string())?;
    retrotree::startup_trace::event(
        "window_canvas_complete",
        format_args!("duration_us={}", stage_started.elapsed().as_micros()),
    );
    let creator = canvas.texture_creator();
    let stage_started = Instant::now();
    let mut text = Text::new(&creator)?;
    retrotree::startup_trace::event(
        "text_renderer_complete",
        format_args!("duration_us={}", stage_started.elapsed().as_micros()),
    );
    let stage_started = Instant::now();
    let mut events = sdl.event_pump()?;
    retrotree::startup_trace::event(
        "event_pump_complete",
        format_args!("duration_us={}", stage_started.elapsed().as_micros()),
    );
    let stage_started = Instant::now();
    let mut app = App::new(root, dir, 640, 480);
    retrotree::startup_trace::event(
        "initial_worker_started",
        format_args!("duration_us={}", stage_started.elapsed().as_micros()),
    );
    let mut exit_chord = ExitChord::default();
    let fps = std::env::var("RETROTREE_FPS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(60)
        .clamp(10, 120);
    let interval = Duration::from_micros(1_000_000 / fps);
    let mut redraw = true;
    let mut triggers = TriggerEdges::default();
    let mut navigation = NavigationEdges::default();
    let mut smoke_step = 0usize;
    let mut smoke_exercised = false;
    let mut sample = Vec::new();
    let mut periods = Vec::<f64>::new();
    let mut last_frame: Option<Instant> = None;
    let mut first_frame_presented = false;
    let mut first_treemap_draw_complete = false;
    let mut first_treemap_presented = false;
    let mut last_compaction_check = None;
    let mut captures = Vec::new();
    let capture_dir = std::env::var_os("RETROTREE_CAPTURE_DIR").map(PathBuf::from);
    // The visual smoke covers the two primary console layouts.
    let resolutions = [(640, 480), (720, 720)];
    while app.running {
        app.poll();
        let mut got = false;
        // Bound per-frame input work so bursts cannot starve drawing.
        for event in events.poll_iter().take(128) {
            got = true;
            let mapped_button = controller_down_action(&event);
            match event {
                Event::Quit { .. } => app.request_exit(),
                Event::Window {
                    win_event: WindowEvent::SizeChanged(w, h) | WindowEvent::Resized(w, h),
                    ..
                } => {
                    app.resize(w.max(1) as u32, h.max(1) as u32);
                }
                Event::KeyDown {
                    keycode: Some(k),
                    repeat: false,
                    ..
                } => {
                    if let Some(a) = key(k) {
                        if matches!(a, Action::Start | Action::Select) {
                            route_chord(&mut app, &mut exit_chord, ChordSource::Keyboard, a, true);
                        } else {
                            app.action(a);
                        }
                    }
                }
                Event::KeyUp {
                    keycode: Some(k), ..
                } => {
                    if let Some(a @ (Action::Start | Action::Select)) = key(k) {
                        route_chord(&mut app, &mut exit_chord, ChordSource::Keyboard, a, false);
                    }
                }
                Event::ControllerButtonDown {
                    which, button: b, ..
                } => {
                    let directional = match b {
                        Button::DPadUp => Some(DigitalDirection::Up),
                        Button::DPadDown => Some(DigitalDirection::Down),
                        Button::DPadLeft => Some(DigitalDirection::Left),
                        Button::DPadRight => Some(DigitalDirection::Right),
                        _ => None,
                    };
                    if let Some(direction) =
                        directional.and_then(|d| navigation.dpad(which, d, true))
                    {
                        app.action(match direction {
                            DigitalDirection::Up => Action::Up,
                            DigitalDirection::Down => Action::Down,
                            DigitalDirection::Left => Action::Left,
                            DigitalDirection::Right => Action::Right,
                        });
                    } else if directional.is_none()
                        && let Some((mapped_which, a)) = mapped_button
                        && mapped_which == which
                    {
                        if matches!(a, Action::Start | Action::Select) {
                            route_chord(
                                &mut app,
                                &mut exit_chord,
                                ChordSource::Controller(which),
                                a,
                                true,
                            );
                        } else {
                            app.action(a);
                        }
                    }
                }
                Event::ControllerButtonUp {
                    which, button: b, ..
                } => {
                    let direction = match b {
                        Button::DPadUp => Some(DigitalDirection::Up),
                        Button::DPadDown => Some(DigitalDirection::Down),
                        Button::DPadLeft => Some(DigitalDirection::Left),
                        Button::DPadRight => Some(DigitalDirection::Right),
                        _ => None,
                    };
                    if let Some(direction) = direction {
                        navigation.dpad(which, direction, false);
                    } else if let Some(a @ (Action::Start | Action::Select)) = button(b) {
                        route_chord(
                            &mut app,
                            &mut exit_chord,
                            ChordSource::Controller(which),
                            a,
                            false,
                        );
                    }
                }
                Event::ControllerDeviceAdded { which, .. } => {
                    if let Ok(c) = controllers.open(which) {
                        opened_controllers.push(c);
                    }
                }
                Event::JoyDeviceAdded { which, .. } if !controllers.is_game_controller(which) => {
                    if let Ok(j) = joysticks.open(which) {
                        raw.push(j);
                    }
                }
                Event::JoyDeviceRemoved { which, .. } => {
                    exit_chord.remove(ChordSource::Joystick(which));
                    raw.retain(|j| j.instance_id() != which)
                }
                Event::ControllerDeviceRemoved { which, .. } => {
                    triggers.remove(which);
                    navigation.remove(which);
                    exit_chord.remove(ChordSource::Controller(which));
                    opened_controllers.retain(|c| c.instance_id() != which)
                }
                Event::ControllerAxisMotion {
                    which, axis, value, ..
                } if matches!(axis, Axis::LeftX | Axis::LeftY) => {
                    let direction = navigation.axis(which, axis == Axis::LeftX, value);
                    if let Some(direction) = direction {
                        app.action(match direction {
                            DigitalDirection::Up => Action::Up,
                            DigitalDirection::Down => Action::Down,
                            DigitalDirection::Left => Action::Left,
                            DigitalDirection::Right => Action::Right,
                        });
                    }
                }
                Event::JoyHatMotion { which, state, .. }
                    if raw.iter().any(|j| j.instance_id() == which) =>
                {
                    use sdl2::joystick::HatState;
                    let a = match state {
                        HatState::Up | HatState::LeftUp | HatState::RightUp => Some(Action::Up),
                        HatState::Down | HatState::LeftDown | HatState::RightDown => {
                            Some(Action::Down)
                        }
                        HatState::Left => Some(Action::Left),
                        HatState::Right => Some(Action::Right),
                        _ => None,
                    };
                    if let Some(a) = a {
                        app.action(a);
                    }
                }
                Event::JoyButtonDown {
                    which, button_idx, ..
                } if raw.iter().any(|j| j.instance_id() == which) => {
                    if let Some(Some(a)) = raw_buttons.get(button_idx as usize) {
                        if matches!(a, Action::Start | Action::Select) {
                            route_chord(
                                &mut app,
                                &mut exit_chord,
                                ChordSource::Joystick(which),
                                *a,
                                true,
                            );
                        } else {
                            app.action(*a);
                        }
                    }
                }
                Event::JoyButtonUp {
                    which, button_idx, ..
                } if raw.iter().any(|j| j.instance_id() == which) => {
                    if let Some(Some(a @ (Action::Start | Action::Select))) =
                        raw_buttons.get(button_idx as usize)
                    {
                        route_chord(
                            &mut app,
                            &mut exit_chord,
                            ChordSource::Joystick(which),
                            *a,
                            false,
                        );
                    }
                }
                Event::ControllerAxisMotion {
                    which, axis, value, ..
                } if matches!(axis, Axis::TriggerLeft | Axis::TriggerRight) => {
                    let i = usize::from(axis == Axis::TriggerRight);
                    if triggers.press(which, i, value) {
                        app.action(if i == 0 { Action::L2 } else { Action::R2 });
                    }
                }
                _ => {}
            }
        }
        let repeated_navigation =
            process_navigation_repeats(&mut app, &mut navigation, Instant::now());
        redraw |= got || repeated_navigation || app.dirty || app.worker.is_some();
        // A completed worker may have published a new index without an SDL event.
        if app.dirty && app.session.is_some() {
            app.rebuild_scene();
            if app.browser.tab == Tab::List {
                app.refresh_rows(frame(app.width, app.height));
            }
            redraw = true;
        }
        if got && app.browser.tab == Tab::List {
            app.refresh_rows(frame(app.width, app.height));
        }
        if smoke && app.session.is_some() && app.worker.is_none() && !smoke_exercised {
            app.action(Action::R2);
            app.action(Action::L2);
            app.action(Action::Select);
            app.action(Action::X);
            app.action(Action::X);
            app.action(Action::Select);
            app.action(Action::Y);
            app.action(Action::B);
            app.action(Action::Start);
            app.action(Action::B);
            app.command(Command::Verify(false));
            app.action(Action::B);
            smoke_exercised = true;
        }
        if smoke
            && app.session.is_some()
            && app.worker.is_none()
            && smoke_exercised
            && smoke_step == 0
        {
            // Leave one focused item selected in captures to exercise the
            // yellow selection treatment at every reference resolution.
            app.action(Action::X);
            canvas
                .window_mut()
                .set_size(resolutions[0].0, resolutions[0].1)
                .map_err(|e| e.to_string())?;
            app.resize(resolutions[0].0, resolutions[0].1);
            smoke_step = 1;
            redraw = true;
        }
        let start = Instant::now();
        if redraw {
            app.draw(&mut canvas, &mut text)?;
            if !first_treemap_draw_complete
                && app.session.is_some()
                && app.browser.tab == Tab::Map
                && !app.scene.blocks.is_empty()
            {
                first_treemap_draw_complete = true;
                retrotree::startup_trace::event(
                    "first_treemap_draw_complete",
                    format_args!("duration_us={}", start.elapsed().as_micros()),
                );
            }
            redraw = false;
            if smoke && smoke_step > 0 {
                if let Some(prev) = last_frame.replace(start) {
                    periods.push(start.duration_since(prev).as_secs_f64() * 1000.0);
                }
                sample.push(start.elapsed().as_secs_f64() * 1000.0);
                if sample.len() == 30 {
                    let (w, h) = resolutions[smoke_step - 1];
                    let mean = sample.iter().sum::<f64>() / sample.len() as f64;
                    let period = periods.iter().sum::<f64>() / periods.len().max(1) as f64;
                    println!(
                        "UI_FRAME {w}x{h} frames={} mean_ms={mean:.3} fps={:.1} blocks={} period_ms={period:.3} actual_fps={:.1}",
                        sample.len(),
                        1000.0 / mean.max(0.001),
                        app.scene.blocks.len(),
                        1000.0 / period.max(0.001)
                    );
                    if capture_dir.is_some() {
                        let (cw, ch) = canvas.output_size()?;
                        let pixels =
                            canvas.read_pixels(None, sdl2::pixels::PixelFormatEnum::RGB24)?;
                        captures.push((format!("map-{w}x{h}"), cw, ch, pixels));
                    }
                    canvas.present();
                    sample.clear();
                    periods.clear();
                    last_frame = None;
                    if smoke_step == resolutions.len() {
                        app.action(Action::R1);
                        app.rebuild_scene();
                        app.refresh_rows(frame(app.width, app.height));
                        app.draw(&mut canvas, &mut text)?;
                        if capture_dir.is_some() {
                            let (cw, ch) = canvas.output_size()?;
                            captures.push((
                                "list".into(),
                                cw,
                                ch,
                                canvas.read_pixels(None, sdl2::pixels::PixelFormatEnum::RGB24)?,
                            ));
                        }
                        app.action(Action::R1);
                        app.draw(&mut canvas, &mut text)?;
                        if capture_dir.is_some() {
                            let (cw, ch) = canvas.output_size()?;
                            captures.push((
                                "units".into(),
                                cw,
                                ch,
                                canvas.read_pixels(None, sdl2::pixels::PixelFormatEnum::RGB24)?,
                            ));
                        }
                        canvas.present();
                        app.running = false;
                    } else {
                        let (w, h) = resolutions[smoke_step];
                        canvas
                            .window_mut()
                            .set_size(w, h)
                            .map_err(|e| e.to_string())?;
                        app.resize(w, h);
                        smoke_step += 1;
                        redraw = true;
                    }
                } else {
                    redraw = true;
                    canvas.present();
                }
            } else {
                canvas.present();
                if !first_frame_presented {
                    first_frame_presented = true;
                    retrotree::startup_trace::event("first_window_frame_present_call_complete", "");
                }
                if !first_treemap_presented
                    && app.session.is_some()
                    && app.browser.tab == Tab::Map
                    && !app.scene.blocks.is_empty()
                {
                    first_treemap_presented = true;
                    retrotree::startup_trace::event(
                        "first_treemap_present_call_complete",
                        format_args!("blocks={}", app.scene.blocks.len()),
                    );
                }
            }
        }
        if first_treemap_presented
            && !app.closing
            && app.worker.is_none()
            && let Some(session) = &app.session
            && {
                let diagnostics = session.cache_diagnostics();
                let state = (
                    session.disk_bytes,
                    diagnostics.base_bytes,
                    diagnostics.journal_bytes,
                    diagnostics.records,
                );
                last_compaction_check != Some(state)
            }
        {
            let diagnostics = session.cache_diagnostics();
            last_compaction_check = Some((
                session.disk_bytes,
                diagnostics.base_bytes,
                diagnostics.journal_bytes,
                diagnostics.records,
            ));
            let decision = session.automatic_compaction_decision();
            retrotree::startup_trace::event(
                "automatic_cache_compaction_policy_checked",
                format_args!(
                    "decision={} base_bytes={} journal_bytes={} records={} replay_ms={} last_compaction={:?}",
                    decision.label(),
                    diagnostics.base_bytes,
                    diagnostics.journal_bytes,
                    diagnostics.records,
                    diagnostics.replay_ms,
                    diagnostics.last_compaction
                ),
            );
            if decision == retrotree::filesystem::cache::CacheCompactionDecision::Ready {
                app.start(Job::AutoCompact(worker::CompactionTrigger::PendingJournal));
            }
        }
        if smoke && app.worker.is_none() && app.session.is_none() {
            return Err(format!("UI smoke: {}", app.message));
        }
        if app.worker.is_some() || smoke {
            let elapsed = start.elapsed();
            if elapsed < interval {
                std::thread::sleep(interval - elapsed);
            }
        } else if !redraw {
            // Wait without continuously rendering a static screen.
            if let Some(event) = events.wait_event_timeout(100) {
                // Requeue so the normal event handling path receives it.
                let _ = sdl.event()?.push_event(event);
            }
        }
    }
    if smoke && let Some((resident, peak)) = process_memory() {
        println!("UI_MEMORY resident_bytes={resident} peak_bytes={peak}");
    }
    if let Some(dir) = capture_dir
        && !captures.is_empty()
    {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        for (name, w, h, pixels) in captures {
            let mut data = format!("P6\n{w} {h}\n255\n").into_bytes();
            data.extend(pixels);
            std::fs::write(dir.join(format!("{name}.ppm")), data).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
fn fit_text_by_width<F>(text: &str, width: u32, font: u16, mut measure: F) -> String
where
    F: FnMut(&str, u16) -> u32,
{
    if measure(text, font) <= width {
        return text.to_owned();
    }
    let ellipsis = "…";
    let ellipsis_width = measure(ellipsis, font);
    if ellipsis_width > width {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let budget = width - ellipsis_width;
    let prefix_budget = budget / 3;
    let mut prefix = String::new();
    let mut prefix_width = 0u32;
    let mut left = 0usize;
    while left < chars.len() {
        let char_width = measure(&chars[left].to_string(), font);
        if prefix_width.saturating_add(char_width) > prefix_budget {
            break;
        }
        prefix.push(chars[left]);
        prefix_width = prefix_width.saturating_add(char_width);
        left += 1;
    }
    let mut right = chars.len();
    let mut suffix = Vec::new();
    let mut total_width = prefix_width;
    while right > left {
        let char_width = measure(&chars[right - 1].to_string(), font);
        if total_width.saturating_add(char_width) > budget {
            break;
        }
        right -= 1;
        suffix.push(chars[right]);
        total_width = total_width.saturating_add(char_width);
    }
    suffix.reverse();
    format!(
        "{prefix}{ellipsis}{}",
        suffix.into_iter().collect::<String>()
    )
}

fn short_path(path: &str, width: u32, font: u16) -> String {
    let limit = (width / u32::from(font.max(1))).saturating_mul(2) as usize;
    let chars: Vec<char> = path.chars().collect();
    if chars.len() <= limit || limit < 5 {
        return path.to_owned();
    }
    let prefix = (limit - 1) / 3;
    let suffix = limit - 1 - prefix;
    format!(
        "{}…{}",
        chars[..prefix].iter().collect::<String>(),
        chars[chars.len() - suffix..].iter().collect::<String>()
    )
}

fn age(seconds: Option<u64>) -> String {
    let Some(seconds) = seconds else {
        return "antigüedad desconocida".into();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let elapsed = now.saturating_sub(seconds);
    if elapsed < 60 {
        "hace menos de 1 min".into()
    } else if elapsed < 3600 {
        format!("hace {} min", elapsed / 60)
    } else if elapsed < 86400 {
        format!("hace {} h", elapsed / 3600)
    } else {
        format!("hace {} d", elapsed / 86400)
    }
}
fn date(seconds: Option<u64>) -> String {
    let Some(seconds) = seconds else {
        return "desconocido".into();
    };
    let z = (seconds / 86400).min(3_000_000) as i64 + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        seconds / 3600 % 24,
        seconds / 60 % 60
    )
}

#[cfg(windows)]
fn process_memory() -> Option<(usize, usize)> {
    use windows_sys::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    // The pseudo-handle and output structure refer to this process.
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut m,
            size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
    };
    (ok != 0).then_some((m.WorkingSetSize, m.PeakWorkingSetSize))
}
#[cfg(target_os = "linux")]
fn process_memory() -> Option<(usize, usize)> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let read = |key| {
        s.lines()
            .find_map(|l| l.strip_prefix(key))?
            .split_whitespace()
            .next()?
            .parse::<usize>()
            .ok()
            .map(|n| n * 1024)
    };
    Some((read("VmRSS:")?, read("VmHWM:")?))
}
#[cfg(not(any(windows, target_os = "linux")))]
fn process_memory() -> Option<(usize, usize)> {
    None
}

/// Only the root tiles belong to the current location. Nested tiles are visual
/// previews. Reject overlapping target memberships defensively.
fn selectable_blocks(blocks: &[Visual]) -> Vec<usize> {
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::new();
    for (i, visual) in blocks.iter().enumerate() {
        if visual.block.parent.is_some() || visual.block.level != 0 {
            continue;
        }
        match &visual.block.target {
            Target::Node(id) if seen.insert(*id) => result.push(i),
            Target::Other(ids) if ids.len() > 1 => {
                let members: std::collections::HashSet<_> = ids.iter().copied().collect();
                if members.len() == ids.len() && members.is_disjoint(&seen) {
                    seen.extend(members);
                    result.push(i);
                }
            }
            Target::Empty(ids) if !ids.is_empty() => {
                let members: std::collections::HashSet<_> = ids.iter().copied().collect();
                if members.len() == ids.len() && members.is_disjoint(&seen) {
                    seen.extend(members);
                    result.push(i);
                }
            }
            _ => {}
        }
    }
    result
}

fn reconcile_map_focus(blocks: &[Visual], focus: Option<&Target>) -> Option<Target> {
    let candidates = selectable_blocks(blocks);
    candidates
        .iter()
        .copied()
        .find(|&i| Some(&blocks[i].block.target) == focus)
        .or_else(|| {
            match focus {
                Some(Target::Node(id)) => candidates.iter().copied().find(|&i| {
                    matches!(&blocks[i].block.target, Target::Other(ids) | Target::Empty(ids) if ids.contains(id))
                }),
                _ => None,
            }
        })
        .or_else(|| candidates.first().copied())
        .map(|i| blocks[i].block.target.clone())
}

fn map_neighbor(blocks: &[Visual], current: usize, dir: Direction) -> Option<usize> {
    let candidates = selectable_blocks(blocks);
    let pos = candidates.iter().position(|&i| i == current)?;
    treemap::neighbor_rects(candidates.iter().map(|&i| blocks[i].block.rect), pos, dir)
        .map(|i| candidates[i])
}

#[derive(Default)]
struct TriggerEdges(std::collections::HashMap<u32, [bool; 2]>);

impl TriggerEdges {
    fn press(&mut self, device: u32, trigger: usize, value: i16) -> bool {
        let down = &mut self.0.entry(device).or_default()[trigger];
        if value <= 12_000 {
            *down = false;
        } else if value >= 16_000 && !*down {
            *down = true;
            return true;
        }
        false
    }

    fn remove(&mut self, device: u32) {
        self.0.remove(&device);
    }
}

fn raw_mapping() -> Vec<Option<Action>> {
    std::env::var("RETROTREE_JOY_BUTTONS")
        .unwrap_or_default()
        .split(',')
        .map(|s| match s.trim().to_ascii_lowercase().as_str() {
            "a" => Some(Action::A),
            "b" => Some(Action::B),
            "x" => Some(Action::X),
            "y" => Some(Action::Y),
            "l1" => Some(Action::L1),
            "r1" => Some(Action::R1),
            "l2" => Some(Action::L2),
            "r2" => Some(Action::R2),
            "start" => Some(Action::Start),
            "select" => Some(Action::Select),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    #[test]
    fn normal_exit_compacts_pending_cache_before_closing() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-exit-compact-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_dir = dir.join("cache");
        fs::create_dir_all(root.join("branch")).unwrap();
        fs::write(root.join("branch/game.rom"), b"fixture").unwrap();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut session = retrotree::filesystem::cache::open(
            &root,
            &cache_dir,
            false,
            &cancel,
            &std::sync::Mutex::default(),
        )
        .unwrap();
        session.mark_stale(Path::new("branch")).unwrap();
        assert!(session.automatic_compaction_due());

        let mut app = App::new(None, Some(cache_dir.clone()), 640, 480);
        app.session = Some(session);
        app.request_exit();
        assert!(app.closing);
        assert!(app.worker.is_some());
        assert_eq!(app.activity, "Compactando caché…");
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.running && Instant::now() < deadline {
            app.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!app.running, "normal exit did not finish compaction");
        let session = app.session.as_ref().expect("worker returns the session");
        assert_eq!(session.cache_diagnostics().journal_bytes, 0);
        drop(app);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn normal_exit_without_pending_cache_work_closes_immediately() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-exit-clean-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_dir = dir.join("cache");
        fs::create_dir_all(&root).unwrap();
        let session = retrotree::filesystem::cache::open(
            &root,
            &cache_dir,
            false,
            &std::sync::atomic::AtomicBool::new(false),
            &std::sync::Mutex::default(),
        )
        .unwrap();
        let mut app = App::new(None, Some(cache_dir), 640, 480);
        app.session = Some(session);
        app.request_exit();
        assert!(!app.running);
        assert!(app.worker.is_none());
        drop(app);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn start_select_exit_chord_works_in_both_press_orders_without_actions() {
        assert_eq!(button(Button::Start), Some(Action::Start));
        assert_eq!(button(Button::Back), Some(Action::Select));
        for (first, second) in [
            (Action::Start, Action::Select),
            (Action::Select, Action::Start),
        ] {
            let mut chord = ExitChord::default();
            let source = ChordSource::Keyboard;
            assert_eq!(chord.update(source, first, true), ChordOutcome::Wait);
            assert_eq!(chord.update(source, second, true), ChordOutcome::Exit);
            assert_eq!(chord.update(source, first, false), ChordOutcome::Wait);
            assert_eq!(chord.update(source, second, false), ChordOutcome::Wait);
            assert_eq!(chord.update(source, second, true), ChordOutcome::Wait);
            assert_eq!(
                chord.update(source, second, false),
                ChordOutcome::Action(second)
            );
        }
    }

    #[test]
    fn scan_mode_menu_is_single_neutral_entry_and_persists_choice() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("retrotree-mode-{}-{nonce}", std::process::id()));
        let mut app = App::new(None, Some(dir.clone()), 640, 480);
        assert_eq!(app.mode, Mode::Smart);
        app.command(Command::ModeMenu);
        let Some(Modal::Menu(title, options, _)) = app.modal.take() else {
            panic!("missing scan-mode submenu")
        };
        assert_eq!(title, "Modo de escaneo");
        assert_eq!(options.len(), 3);
        assert!(options.iter().any(|(label, _)| label.contains("Manual")));
        assert!(options.iter().any(|(label, _)| label.contains("[actual]")));
        app.command(Command::Mode(Mode::Manual));
        assert_eq!(app.mode, Mode::Manual);
        assert_eq!(load_mode(&dir), Mode::Manual);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn empty_virtual_group_keeps_map_and_switches_views_coherently() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("retrotree-empty-{}-{nonce}", std::process::id()));
        let root = dir.join("root");
        let cache_dir = dir.join("cache");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("empty.rom"), []).unwrap();
        let session = retrotree::filesystem::cache::open(
            &root,
            &cache_dir,
            false,
            &std::sync::atomic::AtomicBool::new(false),
            &std::sync::Mutex::default(),
        )
        .unwrap();
        let index = std::sync::Arc::clone(&session.index);
        let id = index.find(Path::new("empty.rom")).unwrap();
        let mut app = App::new(None, None, 640, 480);
        app.mode = Mode::Manual;
        app.browser.tab = Tab::Map;
        app.session = Some(session);
        app.browser.focus = Some(Target::Empty(vec![id]));
        app.context();
        let Some(Modal::Menu(_, actions, _)) = app.modal.take() else {
            panic!("missing contextual menu")
        };
        assert!(
            actions
                .iter()
                .any(|(_, command)| matches!(command, Command::Open))
        );
        assert!(!actions.iter().any(|(_, command)| matches!(
            command,
            Command::DeleteFocused | Command::DeleteSelected | Command::Mark
        )));
        app.command(Command::DeleteFocused);
        assert!(
            app.modal.is_none(),
            "a virtual group must never form a delete preview"
        );
        app.browser.tab = Tab::Map;
        app.browser.focus = Some(Target::Empty(vec![id]));
        app.open();
        assert_eq!(app.browser.tab, Tab::Map);
        assert!(app.browser.location.empty_group);
        app.rebuild_scene();
        assert_eq!(app.scene.scope_total, 0);
        assert!(
            app.scene
                .blocks
                .iter()
                .any(|block| block.block.target == Target::Node(id))
        );
        app.action(Action::R1);
        app.rebuild_scene();
        app.refresh_rows(frame(app.width, app.height));
        assert_eq!(app.browser.tab, Tab::List);
        assert_eq!(app.browser.ids(&index), vec![id]);
        assert!(app.scene.rows.iter().any(|row| row.id == id));
        app.action(Action::L1);
        app.rebuild_scene();
        assert_eq!(app.browser.tab, Tab::Map);
        assert!(
            app.scene
                .blocks
                .iter()
                .any(|block| block.block.target == Target::Node(id))
        );
        assert!(app.browser.back());
        assert!(!app.browser.location.empty_group);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn focused_detail_node_is_resolved_against_the_active_ports_snapshot() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-detail-node-scope-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_dir = dir.join("cache");
        let install = root.join("ports").join("game");
        fs::create_dir_all(&install).unwrap();
        for n in 0..32 {
            fs::write(install.join(format!("item-{n:02}.rom")), [n as u8]).unwrap();
        }
        let mut session = retrotree::filesystem::cache::open(
            &root,
            &cache_dir,
            false,
            &std::sync::atomic::AtomicBool::new(false),
            &std::sync::Mutex::default(),
        )
        .unwrap();
        let detail = session
            .ports_detail_view(
                Path::new("ports/game"),
                false,
                &std::sync::atomic::AtomicBool::new(false),
                &std::sync::Mutex::default(),
            )
            .unwrap();
        let detail_id = detail.find(Path::new("ports/game/item-31.rom")).unwrap();
        assert!(detail_id as usize >= session.index.nodes().len());
        let mut app = App::new(None, None, 640, 480);
        app.session = Some(session);
        app.view_index = Some(detail);
        app.browser.focus = Some(Target::Node(detail_id));
        assert_eq!(
            app.focused_path().as_deref(),
            Some(Path::new("ports/game/item-31.rom"))
        );
        app.browser
            .marks
            .insert(PathBuf::from("ports/game/item-31.rom"));
        assert!(app.node_is_marked(detail_id));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn back_from_reconciled_empty_directory_works_without_worker_in_manual_mode() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "retrotree-empty-back-{}-{nonce}",
            std::process::id()
        ));
        let root = base.join("root");
        let cache_dir = base.join("cache");
        let child = root.join("empty");
        fs::create_dir_all(&child).unwrap();
        fs::write(child.join("item.rom"), b"fixture").unwrap();
        let session = retrotree::filesystem::cache::open(
            &root,
            &cache_dir,
            false,
            &std::sync::atomic::AtomicBool::new(false),
            &std::sync::Mutex::default(),
        )
        .unwrap();
        let child_id = session.index.find(Path::new("empty")).unwrap();
        let mut app = App::new(None, None, 640, 480);
        app.mode = Mode::Manual;
        app.browser.tab = Tab::Map;
        app.session = Some(session);
        assert!(
            app.browser
                .enter(&app.session.as_ref().unwrap().index, Target::Node(child_id))
        );

        fs::remove_file(child.join("item.rom")).unwrap();
        app.session
            .as_mut()
            .unwrap()
            .update(
                Path::new("empty"),
                false,
                &std::sync::atomic::AtomicBool::new(false),
                &std::sync::Mutex::default(),
            )
            .unwrap();
        app.dirty = true;
        app.action(Action::B);

        assert!(app.browser.location.path.as_os_str().is_empty());
        assert!(app.worker.is_none());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn cancelling_ports_detail_load_preserves_back_navigation_history() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "retrotree-ports-cancel-navigation-{}-{nonce}",
            std::process::id()
        ));
        let root = base.join("root");
        let cache_dir = base.join("cache");
        fs::create_dir_all(root.join("ports/game/data")).unwrap();
        for entry in 0..256 {
            fs::write(
                root.join("ports/game/data")
                    .join(format!("entry-{entry:04}.bin")),
                [entry as u8],
            )
            .unwrap();
        }
        let session = retrotree::filesystem::cache::open(
            &root,
            &cache_dir,
            false,
            &std::sync::atomic::AtomicBool::new(false),
            &std::sync::Mutex::default(),
        )
        .unwrap();
        let mut app = App::new(None, Some(cache_dir.clone()), 640, 480);
        app.root = Some(root);
        app.mode = Mode::Manual;
        app.browser.tab = Tab::Map;
        app.session = Some(session);
        app.view_index = app
            .session
            .as_ref()
            .map(|session| std::sync::Arc::clone(&session.index));
        let ports = app
            .session
            .as_ref()
            .unwrap()
            .index
            .find(Path::new("ports"))
            .unwrap();
        assert!(
            app.browser
                .enter(&app.session.as_ref().unwrap().index, Target::Node(ports))
        );
        let game = app
            .session
            .as_ref()
            .unwrap()
            .index
            .find(Path::new("ports/game"))
            .unwrap();
        assert!(
            app.session.as_ref().unwrap().index.nodes()[game as usize]
                .aggregate_generation
                .is_some()
        );
        app.browser.focus = Some(Target::Node(game));

        app.open();
        assert!(
            app.worker.is_some(),
            "open did not schedule detail load: {}",
            app.message
        );
        assert!(app.ports_loading());
        app.action(Action::B);
        let deadline = Instant::now() + Duration::from_secs(15);
        while app.worker.is_some() && Instant::now() < deadline {
            app.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            app.worker.is_none(),
            "detail worker did not finish cancellation"
        );
        assert_eq!(app.browser.location.path, Path::new("ports"));
        assert!(app.browser.back(), "the existing Ports history was lost");
        assert!(app.browser.location.path.as_os_str().is_empty());

        drop(app);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn ports_detail_load_populates_map_and_list_and_back_returns_to_ports() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "retrotree-ports-detail-navigation-{}-{nonce}",
            std::process::id()
        ));
        let root = base.join("root");
        let cache_dir = base.join("cache");
        fs::create_dir_all(root.join("ports/game/data")).unwrap();
        fs::write(root.join("ports/game/data/rom.bin"), b"ports contents").unwrap();
        let session = retrotree::filesystem::cache::open_with_options(
            &root,
            &cache_dir,
            false,
            true,
            &std::sync::atomic::AtomicBool::new(false),
            &std::sync::Mutex::default(),
        )
        .unwrap();
        let mut app = App::new(None, Some(cache_dir.clone()), 640, 480);
        app.root = Some(root);
        app.mode = Mode::Manual;
        app.browser.tab = Tab::Map;
        app.session = Some(session);
        app.view_index = app
            .session
            .as_ref()
            .map(|session| std::sync::Arc::clone(&session.index));
        let ports = app
            .session
            .as_ref()
            .unwrap()
            .index
            .find(Path::new("ports"))
            .unwrap();
        assert!(
            app.browser
                .enter(&app.session.as_ref().unwrap().index, Target::Node(ports))
        );
        let game = app
            .session
            .as_ref()
            .unwrap()
            .index
            .find(Path::new("ports/game"))
            .unwrap();
        app.browser.focus = Some(Target::Node(game));
        app.open();

        let deadline = Instant::now() + Duration::from_secs(15);
        while app.worker.is_some() && Instant::now() < deadline {
            app.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.worker.is_none(), "detail worker did not finish");
        assert_eq!(app.browser.location.path, Path::new("ports/game"));
        let detail = app.index_snapshot().unwrap();
        let rom = detail
            .find(Path::new("ports/game/data/rom.bin"))
            .unwrap_or_else(|| panic!("{} · {:?}", app.message, app.notice));
        assert_eq!(detail.nodes()[rom as usize].logical, 14);

        app.rebuild_scene();
        assert!(
            app.scene
                .blocks
                .iter()
                .any(|block| { block.block.target == Target::Node(rom) })
        );
        app.action(Action::R1);
        app.rebuild_scene();
        app.refresh_rows(frame(app.width, app.height));
        let data = detail.find(Path::new("ports/game/data")).unwrap();
        assert!(app.scene.rows.iter().any(|row| row.id == data));
        app.action(Action::B);
        assert_eq!(app.browser.location.path, Path::new("ports"));
        app.action(Action::B);
        assert!(app.browser.location.path.as_os_str().is_empty());

        drop(app);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn held_navigation_repeats_refresh_visible_rows_without_new_sdl_events() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("retrotree-scroll-{}-{nonce}", std::process::id()));
        let root = dir.join("root");
        let cache_dir = dir.join("cache");
        fs::create_dir_all(&root).unwrap();
        for n in 0..100 {
            fs::write(root.join(format!("file_{n:03}.bin")), []).unwrap();
        }
        let session = retrotree::filesystem::cache::open(
            &root,
            &cache_dir,
            false,
            &std::sync::atomic::AtomicBool::new(false),
            &std::sync::Mutex::default(),
        )
        .unwrap();
        let index = std::sync::Arc::clone(&session.index);
        let mut app = App::new(None, None, 640, 480);
        app.root = Some(root);
        app.session = Some(session);
        app.mode = Mode::Manual;
        app.browser.tab = Tab::List;
        app.list = treemap::children(&index, 0);
        app.row = 0;
        app.rebuild_scene();
        app.refresh_rows(frame(app.width, app.height));
        assert_eq!(
            app.scene.rows.first().map(|row| row.id),
            app.list.first().copied()
        );

        let mut navigation = NavigationEdges::default();
        let pressed = Instant::now();
        assert_eq!(
            navigation.dpad(1, DigitalDirection::Down, true),
            Some(DigitalDirection::Down)
        );
        app.action(Action::Down);
        app.refresh_rows(frame(app.width, app.height));
        let first_window = app.scene.rows.first().map(|row| row.id);
        for repeat in 0..12 {
            let now = pressed + Duration::from_millis(351 + repeat * 120);
            assert!(process_navigation_repeats(&mut app, &mut navigation, now));
        }
        assert!(app.row >= 13);
        assert_ne!(app.scene.rows.first().map(|row| row.id), first_window);
        assert_eq!(app.browser.focus, Some(Target::Node(app.list[app.row])));

        let mut stick = NavigationEdges::default();
        let stick_pressed = Instant::now();
        assert_eq!(stick.axis(2, true, 16_384), Some(DigitalDirection::Right));
        app.action(Action::Right);
        app.refresh_rows(frame(app.width, app.height));
        let before_stick_repeat = app.row;
        assert!(process_navigation_repeats(
            &mut app,
            &mut stick,
            stick_pressed + Duration::from_millis(351)
        ));
        assert!(app.row > before_stick_repeat);
        assert_eq!(app.browser.focus, Some(Target::Node(app.list[app.row])));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn list_refresh_cost_tracks_visible_rows_for_100_to_10000_items() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-list-bench-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_dir = dir.join("cache");
        fs::create_dir_all(&root).unwrap();
        for n in 0..10_000 {
            fs::write(root.join(format!("file_{n:05}.bin")), []).unwrap();
        }
        let session = retrotree::filesystem::cache::open(
            &root,
            &cache_dir,
            false,
            &std::sync::atomic::AtomicBool::new(false),
            &std::sync::Mutex::default(),
        )
        .unwrap();
        let index = std::sync::Arc::clone(&session.index);
        let all_ids = treemap::children(&index, 0);
        assert_eq!(all_ids.len(), 10_000);
        let mut app = App::new(None, None, 640, 480);
        app.session = Some(session);
        app.browser.tab = Tab::List;
        let layout = frame(app.width, app.height);
        for count in [100, 1_000, 5_000, 10_000] {
            app.list = all_ids[..count].to_vec();
            app.row = count / 2;
            let started = Instant::now();
            for _ in 0..1_000 {
                app.refresh_rows(layout);
            }
            let elapsed_us = started.elapsed().as_secs_f64() * 1_000_000.0;
            eprintln!(
                "LIST_REFRESH items={count} loops=1000 total_us={elapsed_us:.1} per_refresh_us={:.3} visible_rows={}",
                elapsed_us / 1_000.0,
                app.scene.rows.len()
            );
            assert!(!app.scene.rows.is_empty());
            assert!(app.scene.rows.len() < 32);
        }
        let _ = fs::remove_dir_all(dir);
    }
    #[test]
    fn smart_worker_keeps_cached_navigation_available_and_reconciles_view() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("retrotree-ui-smart-{}-{nonce}", std::process::id()));
        let root = dir.join("roms");
        let cache_dir = dir.join("cache");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub/old.rom"), b"old").unwrap();
        let progress = std::sync::Mutex::default();
        let session = retrotree::filesystem::cache::open(
            &root,
            &cache_dir,
            false,
            &std::sync::atomic::AtomicBool::new(false),
            &progress,
        )
        .unwrap();
        fs::write(root.join("sub/new.rom"), b"new").unwrap();

        let mut app = App::new(None, None, 640, 480);
        app.root = Some(root.clone());
        app.browser.tab = Tab::Map;
        app.browser.focus = session.index.find(Path::new("sub")).map(Target::Node);
        app.view_index = Some(std::sync::Arc::clone(&session.index));
        app.worker = Some(Worker::start_delayed_smart(
            session,
            cache_dir,
            vec![root.clone()],
            Duration::from_millis(250),
        ));
        app.activity = "Verificando cambios detectables…";

        let interaction_started = Instant::now();
        app.open();
        assert_eq!(app.browser.location.path, Path::new("sub"));
        app.switch_tab(true);
        assert_eq!(app.browser.tab, Tab::List);
        app.action(Action::X);
        assert_eq!(app.browser.marks.len(), 1);
        app.action(Action::B);
        assert!(app.browser.location.path.as_os_str().is_empty());
        assert!(app.smart_running());
        assert!(interaction_started.elapsed() < Duration::from_millis(100));

        while app.worker.is_some() {
            app.poll();
            std::thread::sleep(Duration::from_millis(1));
        }
        let index = app.index_snapshot().unwrap();
        assert!(index.find(Path::new("sub/new.rom")).is_some());
        assert_eq!(app.browser.marks.len(), 1);
        app.rebuild_scene();
        let focused = app.browser.focus.as_ref().and_then(|target| match target {
            Target::Node(id) => index.relative_path(*id),
            Target::Other(_) | Target::Empty(_) => None,
        });
        assert_eq!(focused.as_deref(), Some(Path::new("sub")));
        let _ = fs::remove_dir_all(dir);
    }
    #[test]
    fn trigger_edges_are_hysteretic_and_per_device() {
        let mut edges = TriggerEdges::default();
        assert!(!edges.press(1, 0, 15_999));
        assert!(edges.press(1, 0, 16_000));
        assert!(!edges.press(1, 0, 15_000));
        assert!(!edges.press(1, 0, 16_000));
        assert!(edges.press(2, 0, 20_000));
        assert!(edges.press(1, 1, 20_000));
        assert!(!edges.press(1, 0, 12_000));
        assert!(edges.press(1, 0, 16_000));
        edges.remove(1);
        assert!(edges.press(1, 0, 16_000));
    }

    #[test]
    fn controller_selection_is_global_by_default_and_select_clears_it() {
        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "retrotree-selection-ui-{}-{nonce}",
            std::process::id()
        ));
        let fixture = Fixture(base.clone());
        let root = base.join("root");
        let cache = base.join("cache");
        std::fs::create_dir_all(root.join("nested")).unwrap();
        std::fs::write(root.join("root.rom"), vec![1; 4096]).unwrap();
        std::fs::write(root.join("nested/child.rom"), vec![2; 2048]).unwrap();
        std::fs::write(root.join("nested/focus.rom"), vec![3; 1024]).unwrap();
        let session = retrotree::filesystem::cache::open(
            &root,
            &cache,
            false,
            &std::sync::atomic::AtomicBool::new(false),
            &std::sync::Mutex::default(),
        )
        .unwrap();
        let mut app = App::new(None, None, 640, 480);
        app.root = Some(root);
        app.session = Some(session);
        app.mode = Mode::Manual;
        app.browser.tab = Tab::List;
        app.dirty = true;
        app.rebuild_scene();
        app.refresh_rows(frame(640, 480));
        let send_controller_button = |app: &mut App, pressed: Button| {
            let event = Event::ControllerButtonDown {
                timestamp: 0,
                which: 7,
                button: pressed,
            };
            let (_, action) = controller_down_action(&event).unwrap();
            app.action(action);
        };

        let select_event = Event::ControllerButtonDown {
            timestamp: 0,
            which: 7,
            button: Button::Back,
        };
        assert_eq!(
            controller_down_action(&select_event),
            Some((7, Action::Select))
        );
        assert_eq!(
            controller_down_action(&Event::ControllerButtonDown {
                timestamp: 0,
                which: 7,
                button: Button::X,
            }),
            Some((7, Action::X))
        );
        assert_eq!(app.browser.marks.len(), 0);
        assert_eq!(app.scene.rows[0].label, "root.rom");
        send_controller_button(&mut app, Button::X);
        app.action(Action::Down);
        assert_eq!(app.scene.rows[app.row].label, "nested");
        app.action(Action::A);
        send_controller_button(&mut app, Button::X);
        app.action(Action::Down);
        assert_eq!(app.browser.marks.len(), 2);
        assert!(app.browser.marks.contains(&PathBuf::from("root.rom")));
        assert!(
            app.browser
                .marks
                .contains(&PathBuf::from("nested/child.rom"))
        );
        assert_eq!(app.scene.rows[app.row].label, "focus.rom");
        assert!(
            !app.browser
                .marks
                .contains(&PathBuf::from("nested/focus.rom"))
        );
        app.action(Action::L1);
        app.action(Action::R1);
        assert_eq!(app.browser.marks.len(), 2);
        assert!(app.browser.marks.contains(&PathBuf::from("root.rom")));
        assert!(
            app.browser
                .marks
                .contains(&PathBuf::from("nested/child.rom"))
        );

        let location = app.browser.location.path.clone();
        let focus = app.browser.focus.clone();
        app.context();
        let Some(Modal::Menu(_, items, _)) = &app.modal else {
            panic!("context menu missing")
        };
        assert!(
            items.iter().any(|(label, command)| {
                label == "Eliminar 2 elementos seleccionados…"
                    && matches!(command, Command::DeleteSelected)
            }) == retrotree::storage::supports_safe_deletion()
        );
        assert!(items.iter().any(|(label, command)| {
            label == "Limpiar selección (2)" && matches!(command, Command::ClearSelection)
        }));
        assert!(
            items
                .iter()
                .all(|(_, command)| render::icon_is_available(command.icon()))
        );
        #[cfg(target_os = "linux")]
        {
            app.confirm_delete(false);
            let Some(Modal::DeleteConfirm(targets, _, _)) = &app.modal else {
                panic!("individual delete preview missing")
            };
            assert_eq!(targets.len(), 1);
            assert_eq!(targets[0].path.as_path(), Path::new("nested/focus.rom"));
            app.confirm_delete(true);
            let Some(Modal::DeleteConfirm(targets, _, _)) = &app.modal else {
                panic!("collective delete preview missing")
            };
            assert_eq!(targets.len(), 2);
            assert!(
                targets
                    .iter()
                    .any(|target| target.path.as_path() == Path::new("root.rom"))
            );
        }
        app.modal = None;
        app.menu();
        assert!(matches!(
            &app.modal,
            Some(Modal::Menu(_, items, _))
                if items.iter().any(|(label, command)| {
                    label == "Limpiar selección (2)" && matches!(command, Command::ClearSelection)
                })
        ));
        app.modal = None;
        app.context();
        if let Some(Modal::Menu(_, items, selected)) = &mut app.modal {
            *selected = items
                .iter()
                .position(|(_, command)| matches!(command, Command::ClearSelection))
                .unwrap();
        }
        app.action(Action::A);
        assert!(app.browser.marks.is_empty());
        assert_eq!(app.browser.location.path, location);
        assert_eq!(app.browser.focus, focus);
        send_controller_button(&mut app, Button::X);
        assert_eq!(app.browser.marks.len(), 1);
        send_controller_button(&mut app, Button::Back);
        assert!(app.browser.marks.is_empty());
        assert_eq!(app.browser.location.path, location);
        assert_eq!(app.browser.focus, focus);
        assert!(fixture.0.exists());
    }
    #[test]
    fn index_update_rebuilds_active_scene() {
        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                if self.0.parent() == Some(std::env::temp_dir().as_path())
                    && self
                        .0
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("retrotree-ui-test-"))
                {
                    let _ = std::fs::remove_dir_all(&self.0);
                }
            }
        }
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let fixture_path =
            std::env::temp_dir().join(format!("retrotree-ui-test-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&fixture_path).unwrap();
        let fixture = Fixture(fixture_path);
        let root = fixture.0.join("root");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("before.rom"), b"a").unwrap();
        std::fs::create_dir(root.join("folder")).unwrap();
        std::fs::write(root.join("folder").join("child.rom"), b"child").unwrap();
        let mut app = App::new(Some(root.clone()), Some(fixture.0.join("cache")), 640, 480);
        let wait = |app: &mut App| {
            let deadline = Instant::now() + Duration::from_secs(15);
            while app.worker.is_some() && Instant::now() < deadline {
                app.poll();
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(app.worker.is_none(), "worker timeout");
            assert!(app.session.is_some(), "{}", app.message);
            app.rebuild_scene();
        };
        wait(&mut app);
        let generation = app.generation;
        std::fs::write(root.join("after.rom"), b"abc").unwrap();
        app.browser.focus = None;
        app.command(Command::Verify(false));
        wait(&mut app);
        assert!(app.generation > generation);
        assert!(
            app.session
                .as_ref()
                .unwrap()
                .index
                .find(std::path::Path::new("after.rom"))
                .is_some()
        );
        assert_eq!(app.map_key.as_ref().map(|k| k.0), Some(app.generation));
        app.mode = Mode::Manual;
        let folder = app
            .session
            .as_ref()
            .unwrap()
            .index
            .find(std::path::Path::new("folder"))
            .unwrap();
        app.browser.focus = Some(Target::Node(folder));
        for _ in 0..10 {
            app.action(Action::R2);
        }
        app.rebuild_scene();
        assert_eq!(app.browser.focus, Some(Target::Node(folder)));
        for _ in 0..50 {
            app.action(button(Button::DPadDown).unwrap());
            assert!(
                app.scene.blocks.iter().any(|v| v.block.parent.is_none()
                    && Some(&v.block.target) == app.browser.focus.as_ref())
            );
        }
        app.browser.focus = Some(Target::Node(folder));
        app.action(button(Button::A).unwrap());
        assert_eq!(app.browser.location.path, std::path::Path::new("folder"));
        app.action(button(Button::B).unwrap());
        app.rebuild_scene();
        assert_eq!(app.browser.focus, Some(Target::Node(folder)));
        drop(app);
    }
    fn visual(target: Target, parent: Option<usize>, x: i32, y: i32, w: u32, h: u32) -> Visual {
        Visual {
            block: Block {
                target,
                rect: rect(x, y, w, h),
                level: u8::from(parent.is_some()),
                color_root: 0,
                parent,
            },
            label: String::new(),
            kind: EntryKind::Directory,
            marked: false,
            complete: true,
        }
    }
    #[test]
    fn hierarchy_focus_and_keyboard_controls() {
        let blocks = vec![
            visual(Target::Node(1), None, 0, 0, 100, 100),
            visual(Target::Node(2), Some(0), 5, 20, 40, 70),
            visual(Target::Node(3), Some(0), 50, 20, 40, 70),
            visual(Target::Node(4), None, 110, 0, 100, 100),
        ];
        assert_eq!(selectable_blocks(&blocks), vec![0, 3]);
        assert_eq!(map_neighbor(&blocks, 0, Direction::Down), None);
        assert_eq!(map_neighbor(&blocks, 1, Direction::Right), None);
        assert_eq!(map_neighbor(&blocks, 0, Direction::Right), Some(3));
        let mut current = 0;
        for _ in 0..100 {
            current = map_neighbor(&blocks, current, Direction::Right).unwrap_or(current);
        }
        assert_eq!(current, 3);
        assert_eq!(map_neighbor(&blocks, current, Direction::Left), Some(0));
        assert_eq!(key(Keycode::LeftBracket), Some(Action::L2));
        assert_eq!(key(Keycode::RightBracket), Some(Action::R2));
        assert_eq!(key(Keycode::Tab), Some(Action::Select));
    }
    #[test]
    fn modal_viewport_is_stable_and_scroll_is_bounded() {
        for (total, expected) in [
            (3, 0),
            (100, 100 - modal_layout(320, 240, 11, 100, 0).visible),
        ] {
            let mut app = App::new(None, None, 320, 240);
            app.browser.tab = Tab::Map;
            app.browser.focus = Some(Target::Node(7));
            app.modal = Some(Modal::Info(vec!["línea".into(); total], 0));
            let initial = modal_layout(320, 240, 11, total, 0);
            for _ in 0..200 {
                for action in [
                    button(Button::DPadDown).unwrap(),
                    Action::R2,
                    Action::Right,
                    Action::X,
                ] {
                    app.action(action);
                }
            }
            let Some(Modal::Info(_, offset)) = &app.modal else {
                panic!("dialog closed")
            };
            assert_eq!(*offset, expected);
            assert_eq!(
                modal_layout(320, 240, 11, total, *offset).bounds,
                initial.bounds
            );
            assert_eq!(app.browser.focus, Some(Target::Node(7)));
            assert_eq!(app.browser.depth, 2);
            assert!(app.browser.marks.is_empty());
            for _ in 0..200 {
                app.action(Action::Up);
            }
            assert!(matches!(app.modal, Some(Modal::Info(_, 0))));
            app.action(Action::B);
            assert!(app.modal.is_none());
            assert!(app.running);
            app.modal = Some(Modal::Info(vec!["nueva".into(); total], 0));
            assert!(matches!(app.modal, Some(Modal::Info(_, 0))));
        }
    }
    #[test]
    fn resized_dialog_clamps_scroll() {
        let mut app = App::new(None, None, 320, 240);
        app.modal = Some(Modal::Info(vec!["línea".into(); 100], 0));
        for _ in 0..200 {
            app.action(Action::Down);
        }
        app.resize(720, 720);
        let Some(Modal::Info(_, offset)) = app.modal else {
            panic!("dialog closed")
        };
        let view = modal_layout(720, 720, frame(720, 720).font, 100, offset);
        assert_eq!(offset, 100 - view.visible);
    }
    #[test]
    fn depth_focus_and_duplicate_candidates() {
        let flat = vec![
            visual(Target::Node(1), None, 0, 0, 100, 100),
            visual(Target::Other(vec![4, 5]), None, 110, 0, 100, 100),
        ];
        let mut nested = vec![
            visual(Target::Node(1), None, 0, 0, 100, 100),
            visual(Target::Node(2), Some(0), 5, 20, 80, 70),
            visual(Target::Other(vec![4, 5]), None, 110, 0, 100, 100),
        ];
        assert_eq!(
            reconcile_map_focus(&nested, Some(&Target::Node(1))),
            Some(Target::Node(1))
        );
        assert_eq!(
            reconcile_map_focus(&flat, Some(&Target::Other(vec![4, 5]))),
            Some(Target::Other(vec![4, 5]))
        );
        nested.push(visual(Target::Node(4), None, 220, 0, 30, 100));
        nested.push(visual(Target::Node(1), None, 260, 0, 30, 100));
        assert_eq!(selectable_blocks(&nested), vec![0, 2]);
        assert_eq!(
            reconcile_map_focus(&nested, Some(&Target::Node(4))),
            Some(Target::Other(vec![4, 5]))
        );
        let mut app = App::new(None, None, 640, 480);
        app.browser.tab = Tab::Map;
        app.browser.focus = Some(Target::Other(vec![4, 5]));
        app.switch_tab(true);
        assert_eq!(app.browser.tab, Tab::List);
        assert!(app.browser.location.groups.is_empty());
        assert_eq!(app.browser.focus, Some(Target::Node(4)));
    }
    #[test]
    fn frames_fit_supported_resolutions() {
        for (w, h) in [(640, 480), (720, 720)] {
            let f = frame(w, h);
            assert!(f.map.w > 0 && f.map.h > 0);
            assert!(f.map.y + f.map.h as i32 <= f.detail.y);
            assert!(f.detail.y + f.detail.h as i32 <= f.footer.y);
            assert!(f.footer.y + f.footer.h as i32 <= h as i32);
        }
    }
    #[test]
    fn long_paths_preserve_unicode_and_the_final_component() {
        let path = "roms/colección/muchas/subcarpetas/日本語.rom";
        let shown = short_path(path, 120, 12);
        assert!(shown.starts_with("roms"));
        assert!(shown.contains('…'));
        assert!(shown.ends_with("日本語.rom"));
        assert_eq!(difference(100, Some(72)), "-28 B");
        assert_eq!(difference(100, None), "no disponible");
    }
    #[test]
    fn route_segments_fit_measured_width_and_keep_a_long_leaf_visible() {
        let measure = |text: &str, _size: u16| (text.chars().count() * 6) as u32;
        let parent = fit_text_by_width("/roms/very/long/parent/path", 72, 12, measure);
        let leaf = fit_text_by_width("exceptionally_long_game_name_01.bin", 102, 12, measure);
        let separator = "/";
        let parent_width = measure(&parent, 12);
        let separator_width = measure(separator, 12);
        let leaf_width = measure(&leaf, 12);
        assert!(parent.contains('…'));
        assert!(leaf.contains('…'));
        assert!(leaf.ends_with(".bin"));
        assert!(parent_width + separator_width + leaf_width <= 72 + separator_width + 102);
        assert!(parent_width <= 72);
        assert!(leaf_width <= 102);
    }
}
