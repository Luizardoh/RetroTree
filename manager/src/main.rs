use retrotree::graphics::{self, Text};
use retrotree::treemap::Rect;
use retrotree_manager::{
    contracts::*,
    live::Live,
    preferences::{self, Preferences},
    providers::Demo,
    validation,
};
use sdl2::{
    controller::{Axis, Button},
    event::Event,
    keyboard::Keycode,
    render::Canvas,
    video::Window,
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::Duration,
};

trait Backend: Packages + Releases + Installer {}
impl<T: Packages + Releases + Installer> Backend for T {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Install,
    Update,
    Versions,
    Local,
    Reinstall,
    MigrateManual,
    Repair,
    Settings,
    Uninstall,
    Recover,
    Exit,
}
enum Dialog {
    Message(Vec<String>),
    Packages(Vec<Package>),
    DownloadOffer(Package, Operation),
    Confirm(Preview, Option<VerifiedPackage>),
    UninstallChoice,
    EraseAllConfirm(Preview),
    Settings,
    Local(LocalInventory),
    LocalActions(LocalEntry),
    Maintain(Package, bool),
    Clean,
}
#[derive(Clone, Copy)]
enum LocalAction {
    Install,
    Register,
    Delete,
}
enum Response {
    Init(Result<Installation>, Result<Preferences>),
    Saved(Result<()>),
    State(Result<Installation>),
    Preview(Result<(Preview, Option<VerifiedPackage>)>),
    Message(Result<Vec<String>>),
    Packages(Result<Vec<Package>>),
    Candidate(Result<(Operation, Package)>, NetworkStatus),
    Done(Result<()>, Option<String>),
    Inventory(Result<LocalInventory>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NetworkStatus {
    Disabled,
    NotChecked,
    Checking,
    Available,
    Error,
}
fn network_label(online: bool, status: NetworkStatus) -> &'static str {
    if !online {
        return "Red deshabilitada";
    }
    match status {
        NetworkStatus::Disabled | NetworkStatus::NotChecked => "Conectividad no comprobada",
        NetworkStatus::Checking => "Consultando GitHub",
        NetworkStatus::Available => "Conexión disponible",
        NetworkStatus::Error => "Error de consulta",
    }
}
struct App {
    backend: Arc<dyn Backend>,
    installation: Installation,
    channel: Channel,
    online: bool,
    network_status: NetworkStatus,
    retention: Retention,
    selected: usize,
    dialog: Option<Dialog>,
    scroll: usize,
    pending: Option<Receiver<Response>>,
    cancel: Cancellation,
    critical: Arc<AtomicBool>,
    progress: Arc<Mutex<Option<Progress>>>,
    started: std::time::Instant,
    active_package: Option<String>,
    quit_requested: bool,
    demo: bool,
    settings_dir: Option<std::path::PathBuf>,
}
impl App {
    fn new(demo: bool) -> Self {
        let settings_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_owned()));
        let backend: Arc<dyn Backend> = if demo {
            Arc::new(Demo::default())
        } else {
            Arc::new(Live::new(
                std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(|p| p.to_owned()))
                    .unwrap_or_default(),
            ))
        };
        let mut app = Self {
            backend,
            installation: Installation {
                present: false,
                version: None,
                managed: false,
                recovery_pending: false,
                state: InstallationState::Indeterminate,
            },
            channel: Channel::Alpha,
            online: false,
            network_status: NetworkStatus::Disabled,
            retention: Retention::default(),
            selected: 0,
            dialog: None,
            scroll: 0,
            pending: None,
            cancel: Cancellation::default(),
            critical: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(Mutex::new(None)),
            started: std::time::Instant::now(),
            active_package: None,
            quit_requested: false,
            demo,
            settings_dir: settings_dir.clone(),
        };
        app.start(move |backend, _, _| {
            let prefs = if demo {
                Ok(Preferences::default())
            } else {
                settings_dir
                    .as_deref()
                    .ok_or("Directorio del gestor desconocido".into())
                    .and_then(preferences::load)
            };
            Response::Init(backend.inspect(), prefs)
        });
        app
    }
    fn start(
        &mut self,
        work: impl FnOnce(Arc<dyn Backend>, Cancellation, Arc<Report>) -> Response + Send + 'static,
    ) {
        if self.pending.is_some() {
            return;
        }
        self.started = std::time::Instant::now();
        self.active_package = None;
        let (tx, rx) = mpsc::channel();
        let backend = self.backend.clone();
        self.cancel = Cancellation::default();
        let cancel = self.cancel.clone();
        let progress = self.progress.clone();
        if let Ok(mut slot) = progress.lock() {
            *slot = None;
        }
        let report: Arc<Report> = Arc::new(move |p| {
            if let Ok(mut slot) = progress.lock() {
                *slot = Some(p);
            }
        });
        std::thread::spawn(move || {
            let _ = tx.send(work(backend, cancel, report));
        });
        self.pending = Some(rx);
    }
    fn refresh(&mut self) {
        self.start(|backend, _, _| Response::State(backend.inspect()));
    }
    fn poll(&mut self) {
        let response = self.pending.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Disconnected) => Some(Response::Message(Err(
                "El trabajador terminó inesperadamente".into(),
            ))),
            Err(mpsc::TryRecvError::Empty) => None,
        });
        if let Some(response) = response {
            self.pending = None;
            if self.cancel.cancelled()
                && !self.critical.load(Ordering::Relaxed)
                && matches!(
                    &response,
                    Response::Candidate(..)
                        | Response::Packages(..)
                        | Response::Preview(..)
                        | Response::Inventory(..)
                )
            {
                if matches!(self.network_status, NetworkStatus::Checking) {
                    self.network_status = NetworkStatus::NotChecked;
                }
                self.message("Operación cancelada".into());
                return;
            }
            self.critical.store(false, Ordering::Relaxed);
            match response {
                Response::Init(state, prefs) => {
                    if let Ok(p) = &prefs {
                        self.channel = p.channel.clone();
                        self.online = p.online;
                        self.network_status = if p.online {
                            NetworkStatus::NotChecked
                        } else {
                            NetworkStatus::Disabled
                        };
                        self.retention = p.retention;
                    }
                    match state {
                        Ok(s) => {
                            self.installation = s;
                            if let Err(e) = prefs {
                                self.message(format!(
                                    "No se pudieron cargar las preferencias: {e}"
                                ));
                            }
                        }
                        Err(e) => self.message(e),
                    }
                }
                Response::Saved(Err(e)) => self.message(e),
                Response::Saved(Ok(())) => {}
                Response::State(Ok(s)) => {
                    self.installation = s;
                    self.selected = self.selected.min(self.items().len() - 1);
                }
                Response::State(Err(e)) | Response::Message(Err(e)) | Response::Done(Err(e), _) => {
                    self.message(e)
                }
                Response::Inventory(Err(e)) => self.message(e),
                Response::Inventory(Ok(inventory)) => {
                    self.scroll = 0;
                    self.dialog = Some(Dialog::Local(inventory));
                }
                Response::Packages(Err(e)) => {
                    if self.online {
                        self.network_status = NetworkStatus::Error;
                    }
                    self.message(e)
                }
                Response::Packages(Ok(mut packages)) => {
                    if self.online {
                        self.network_status = NetworkStatus::Available;
                    }
                    packages.retain(|p| semver::Version::parse(&p.version).is_ok());
                    if packages.is_empty() {
                        self.message("No hay paquetes compatibles".into());
                    } else {
                        packages.sort_by(|a, b| {
                            let av = semver::Version::parse(&a.version).unwrap();
                            let bv = semver::Version::parse(&b.version).unwrap();
                            bv.cmp_precedence(&av).then_with(|| {
                                (b.origin == Origin::Local).cmp(&(a.origin == Origin::Local))
                            })
                        });
                        self.scroll = 0;
                        self.dialog = Some(Dialog::Packages(packages));
                    }
                }
                Response::Message(Ok(lines)) => {
                    self.scroll = 0;
                    self.dialog = Some(Dialog::Message(lines));
                }
                Response::Candidate(result, network) => {
                    self.network_status = network;
                    match result {
                        Ok((op, package)) => self.offer_package(package, op),
                        Err(e) => self.message(e),
                    }
                }
                Response::Preview(Ok((p, pkg))) => {
                    self.scroll = 0;
                    self.dialog = Some(Dialog::Confirm(p, pkg));
                }
                Response::Preview(Err(e)) => self.message(e),
                Response::Done(Ok(()), warning) => {
                    self.message(warning.unwrap_or_else(|| "Operación completada".into()));
                    self.refresh();
                }
            }
        }
    }
    fn message(&mut self, text: String) {
        self.scroll = 0;
        self.dialog = Some(Dialog::Message(text.lines().map(str::to_owned).collect()));
    }
    fn local_actions(
        entry: &LocalEntry,
        installed: &Installation,
    ) -> Vec<(LocalAction, &'static str)> {
        let mut actions = Vec::new();
        if entry.valid.is_ok() {
            let label = match Self::local_operation(installed, &entry.package) {
                Operation::Install => "Instalar",
                Operation::Update => "Actualizar",
                Operation::Downgrade => "Instalar versión anterior",
                Operation::MigrateManual => "Migrar instalación manual",
                _ => "Reinstalar",
            };
            actions.push((LocalAction::Install, label));
        }
        if entry.valid.is_ok() && !entry.managed {
            actions.push((LocalAction::Register, "Registrar para gestión"));
        }
        if entry.managed {
            actions.push((LocalAction::Delete, "Eliminar paquete"));
        }
        actions
    }
    fn local_operation(installed: &Installation, p: &Package) -> Operation {
        if matches!(
            installed.state,
            InstallationState::ManualUnknownVersion | InstallationState::ManualKnownVersion
        ) {
            return Operation::MigrateManual;
        }
        if !installed.present {
            return Operation::Install;
        }
        match installed.version.as_deref() {
            Some(v) if validation::is_newer(&p.version, v).unwrap_or(false) => Operation::Update,
            Some(v) if validation::is_newer(v, &p.version).unwrap_or(false) => Operation::Downgrade,
            _ => Operation::Reinstall,
        }
    }
    fn offer_package(&mut self, package: Package, op: Operation) {
        if package.origin == Origin::Release {
            self.scroll = 0;
            self.dialog = Some(Dialog::DownloadOffer(package, op));
        } else {
            self.prepare_package(package, op);
        }
    }
    fn prepare_package(&mut self, p: Package, op: Operation) {
        let name = semver::Version::parse(&p.version)
            .map(|v| retrotree_manager::archive::package_name(&v))
            .unwrap_or_else(|_| p.version.clone());
        self.start(move |backend, cancel, report| {
            Response::Preview((|| {
                let local = if p.origin == Origin::Release {
                    {
                        let result = backend.download(&p, &cancel, report.as_ref());
                        cancel.check()?;
                        result?
                    }
                } else {
                    p
                };
                cancel.check()?;
                let pkg = backend.verify(&local, &cancel, report.as_ref())?;
                cancel.check()?;
                let preview = backend.preview(op, Some(&pkg))?;
                Ok((preview, Some(pkg)))
            })())
        });
        self.active_package = Some(name);
    }
    fn prepare_local(&mut self, p: Package) {
        let op = Self::local_operation(&self.installation, &p);
        self.offer_package(p, op);
    }
    fn prepare_uninstall(&mut self, operation: Operation) {
        self.start(move |backend, _, _| {
            Response::Preview(
                backend
                    .preview(operation, None)
                    .map(|preview| (preview, None)),
            )
        });
    }
    fn items(&self) -> Vec<(Item, &'static str)> {
        if self.installation.recovery_pending {
            return vec![
                (Item::Recover, "Recuperar instalación"),
                (Item::Exit, "Salir"),
            ];
        }
        let mut items = if matches!(
            self.installation.state,
            InstallationState::ManualUnknownVersion | InstallationState::ManualKnownVersion
        ) {
            vec![(Item::MigrateManual, "Migrar instalación manual")]
        } else if self.installation.present {
            vec![
                (Item::Update, "Actualizar"),
                (Item::Reinstall, "Reinstalar"),
                (Item::Repair, "Reparar"),
            ]
        } else {
            vec![(Item::Install, "Instalar")]
        };
        items.extend([
            (Item::Versions, "Consultar versiones"),
            (Item::Local, "Paquetes locales"),
            (Item::Settings, "Configuración"),
        ]);
        if self.installation.present
            && !matches!(
                self.installation.state,
                InstallationState::ManualUnknownVersion | InstallationState::ManualKnownVersion
            )
        {
            items.push((Item::Uninstall, "Desinstalar…"));
        }
        items.push((Item::Exit, "Salir"));
        items
    }
    fn choose(&mut self, item: Item) -> bool {
        match item {
            Item::Exit => return false,
            Item::Settings => {
                self.scroll = 0;
                self.dialog = Some(Dialog::Settings);
            }
            Item::Local => {
                self.start(|backend, cancel, report| {
                    Response::Inventory(backend.inventory(&cancel, report.as_ref()))
                });
            }
            Item::Uninstall => {
                self.scroll = 0;
                self.dialog = Some(Dialog::UninstallChoice);
            }
            Item::Versions => {
                let channel = self.channel.clone();
                let online = self.online;
                self.network_status = if online {
                    NetworkStatus::Checking
                } else {
                    NetworkStatus::Disabled
                };
                self.start(move |backend, cancel, report| {
                    let result = (|| {
                        let mut packages = backend.local(&channel)?;
                        if online {
                            report(Progress {
                                stage: Stage::Checking,
                                bytes: 0,
                                total: None,
                            });
                            let remote = backend.list(&channel, &cancel);
                            cancel.check()?;
                            packages.extend(remote?);
                        }
                        Ok(packages)
                    })();
                    Response::Packages(result)
                });
            }
            _ => {
                let op = match item {
                    Item::Install => Operation::Install,
                    Item::Update => Operation::Update,
                    Item::Reinstall => Operation::Reinstall,
                    Item::MigrateManual => Operation::MigrateManual,
                    Item::Repair => Operation::Repair,
                    Item::Uninstall => {
                        unreachable!("la desinstalación abre selección de modalidad")
                    }
                    Item::Recover => Operation::Recover,
                    _ => unreachable!(),
                };
                if op == Operation::Recover {
                    self.prepare_uninstall(op);
                    return true;
                }
                let channel = self.channel.clone();
                let online = self.online;
                let installed = self.installation.version.clone();
                self.network_status = if online {
                    NetworkStatus::Checking
                } else {
                    NetworkStatus::Disabled
                };
                self.start(move |backend, cancel, report| {
                    let mut network = if online {
                        NetworkStatus::NotChecked
                    } else {
                        NetworkStatus::Disabled
                    };
                    let result = (|| {
                        let mut packages = backend.local(&channel)?;
                        if online {
                            report(Progress {
                                stage: Stage::Checking,
                                bytes: 0,
                                total: None,
                            });
                            let remote = backend.list(&channel, &cancel);
                            cancel.check()?;
                            match remote {
                                Ok(remote) => {
                                    network = NetworkStatus::Available;
                                    packages.extend(remote);
                                }
                                Err(e) => {
                                    network = NetworkStatus::Error;
                                    return Err(e);
                                }
                            }
                        }
                        let selected =
                            select_for_operation(&packages, &channel, op, installed.as_deref())?;
                        // Do not overwrite a corrupt local package or claim it can be reused.
                        if selected.origin == Origin::Local
                            && let Err(error) = backend.verify(&selected, &cancel, report.as_ref())
                        {
                            cancel.check()?;
                            return Err(format!(
                                "Paquete local no válido; revíselo en Paquetes locales: {error}"
                            ));
                        }
                        Ok((op, selected))
                    })();
                    Response::Candidate(result, network)
                });
            }
        }
        true
    }
    fn action(&mut self, action: Input) -> bool {
        if self.pending.is_some() {
            if action == Input::Back && !self.critical.load(Ordering::Relaxed) {
                self.cancel.cancel();
            }
            return true;
        }
        if let Some(dialog) = self.dialog.take() {
            match dialog {
                Dialog::Message(lines) => match action {
                    Input::Back | Input::Accept => {
                        self.scroll = 0;
                    }
                    _ => {
                        let count = wrap_dialog_lines(&lines).len();
                        self.scroll = move_index(self.scroll, action, count);
                        self.dialog = Some(Dialog::Message(lines));
                    }
                },
                Dialog::Packages(packages) => match action {
                    Input::Back => {
                        self.scroll = 0;
                    }
                    Input::Accept => {
                        let selected = packages[self.scroll].clone();
                        let op = Self::local_operation(&self.installation, &selected);
                        self.offer_package(selected, op);
                        self.scroll = 0;
                    }
                    _ => {
                        self.scroll = move_index(self.scroll, action, packages.len());
                        self.dialog = Some(Dialog::Packages(packages));
                    }
                },
                Dialog::DownloadOffer(p, op) => match action {
                    Input::Accept => {
                        self.prepare_package(p, op);
                        self.scroll = 0;
                    }
                    Input::Back => {
                        self.scroll = 0;
                    }
                    _ => {
                        self.dialog = Some(Dialog::DownloadOffer(p, op));
                    }
                },
                Dialog::Settings => match action {
                    Input::Back => {
                        self.scroll = 0;
                        if !self.demo
                            && let Some(dir) = self.settings_dir.clone()
                        {
                            let prefs = Preferences {
                                channel: self.channel.clone(),
                                online: self.online,
                                retention: self.retention,
                            };
                            self.start(move |_, _, _| {
                                Response::Saved(preferences::save(&dir, &prefs))
                            });
                        }
                    }
                    Input::Up | Input::Down => {
                        self.scroll = move_index(self.scroll, action, 3);
                        self.dialog = Some(Dialog::Settings);
                    }
                    Input::Accept | Input::Left | Input::Right => {
                        if self.scroll == 0 {
                            self.channel = match self.channel {
                                Channel::Alpha => Channel::Beta,
                                Channel::Beta => Channel::Stable,
                                Channel::Stable => Channel::Alpha,
                            };
                        } else if self.scroll == 1 {
                            self.online = !self.online;
                            self.network_status = if self.online {
                                NetworkStatus::NotChecked
                            } else {
                                NetworkStatus::Disabled
                            };
                        } else {
                            self.retention = match self.retention {
                                Retention::All => Retention::TwoNewest,
                                Retention::TwoNewest => Retention::Installed,
                                Retention::Installed => Retention::DeleteAfterInstall,
                                Retention::DeleteAfterInstall => Retention::All,
                            };
                        }
                        self.dialog = Some(Dialog::Settings);
                    }
                },
                Dialog::UninstallChoice => match action {
                    Input::Back => self.scroll = 0,
                    Input::Accept => {
                        let operation = uninstall_choice_operation(self.scroll);
                        self.scroll = 0;
                        self.prepare_uninstall(operation);
                    }
                    _ => {
                        self.scroll = move_index(self.scroll, action, 2);
                        self.dialog = Some(Dialog::UninstallChoice);
                    }
                },
                Dialog::EraseAllConfirm(p) => match action {
                    Input::Back => self.scroll = 0,
                    Input::Accept => {
                        self.critical.store(true, Ordering::Relaxed);
                        self.start(move |backend, _, report| {
                            Response::Done(backend.execute(&p, None, report.as_ref()), None)
                        });
                        self.scroll = 0;
                    }
                    _ => {
                        let lines = erase_all_confirmation_lines(&p);
                        self.scroll =
                            move_index(self.scroll, action, wrap_dialog_lines(&lines).len());
                        self.dialog = Some(Dialog::EraseAllConfirm(p));
                    }
                },
                Dialog::Confirm(p, pkg) => match action {
                    Input::Back => {
                        self.scroll = 0;
                    }
                    Input::Accept => {
                        if p.operation == Operation::UninstallAllData {
                            self.scroll = 0;
                            self.dialog = Some(Dialog::EraseAllConfirm(p));
                            return true;
                        }
                        self.critical.store(true, Ordering::Relaxed);
                        let retention = self.retention;
                        self.start(move |backend, _, report| {
                            let version = pkg.as_ref().map(|v| v.package().version.clone());
                            let result = backend.execute(&p, pkg.as_ref(), report.as_ref());
                            drop(pkg);
                            let warning = if result.is_ok()
                                && !matches!(p.operation, Operation::Uninstall | Operation::Recover)
                            {
                                version
                                    .and_then(|v| backend.retain(retention, &v).err())
                                    .map(|e| {
                                        format!("Instalación completada. Limpieza pendiente: {e}")
                                    })
                            } else {
                                None
                            };
                            Response::Done(result, warning)
                        });
                    }
                    _ => {
                        let count = wrap_dialog_lines(
                            &std::iter::once(format!(
                                "Operación: {}",
                                operation_label(p.operation)
                            ))
                            .chain(p.description.clone())
                            .collect::<Vec<_>>(),
                        )
                        .len();
                        self.scroll = move_index(self.scroll, action, count);
                        self.dialog = Some(Dialog::Confirm(p, pkg));
                    }
                },
                Dialog::Local(inventory) => match action {
                    Input::Back => {
                        self.scroll = 0;
                    }
                    Input::Accept => {
                        if self.scroll == inventory.entries.len() {
                            self.dialog = Some(Dialog::Clean);
                        } else {
                            self.dialog =
                                Some(Dialog::LocalActions(inventory.entries[self.scroll].clone()));
                        }
                        self.scroll = 0;
                    }
                    _ => {
                        self.scroll = move_index(self.scroll, action, inventory.entries.len() + 1);
                        self.dialog = Some(Dialog::Local(inventory));
                    }
                },
                Dialog::LocalActions(entry) => {
                    let actions = Self::local_actions(&entry, &self.installation);
                    match action {
                        Input::Back => {
                            self.choose(Item::Local);
                        }
                        Input::Accept => {
                            let chosen = actions.get(self.scroll).copied();
                            self.scroll = 0;
                            if let Some((a, _)) = chosen {
                                match a {
                                    LocalAction::Install => self.prepare_local(entry.package),
                                    LocalAction::Register => {
                                        self.dialog = Some(Dialog::Maintain(entry.package, false))
                                    }
                                    LocalAction::Delete => {
                                        self.dialog = Some(Dialog::Maintain(entry.package, true))
                                    }
                                }
                            }
                        }
                        _ => {
                            self.scroll = move_index(self.scroll, action, actions.len());
                            self.dialog = Some(Dialog::LocalActions(entry));
                        }
                    }
                }
                Dialog::Maintain(p, delete) => {
                    if action == Input::Accept {
                        self.critical.store(true, Ordering::Relaxed);
                        self.start(move |backend, _, _| {
                            let result = if delete {
                                backend.delete(&p)
                            } else {
                                backend.register(&p)
                            };
                            Response::Message(result.map(|_| {
                                vec![
                                    if delete {
                                        "Paquete eliminado"
                                    } else {
                                        "Paquete registrado"
                                    }
                                    .into(),
                                ]
                            }))
                        });
                    } else if action != Input::Back {
                        self.dialog = Some(Dialog::Maintain(p, delete));
                    }
                }
                Dialog::Clean => {
                    if action == Input::Accept {
                        self.critical.store(true, Ordering::Relaxed);
                        self.start(|backend, _, _| {
                            Response::Message(
                                backend.clean_partials().map(|n| {
                                    vec![format!("Descargas abandonadas eliminadas: {n}")]
                                }),
                            )
                        });
                    } else if action != Input::Back {
                        self.dialog = Some(Dialog::Clean);
                    }
                }
            }
            return true;
        }
        match action {
            Input::Back => false,
            Input::Accept => self.choose(self.items()[self.selected].0),
            _ => {
                self.selected = move_index(self.selected, action, self.items().len());
                true
            }
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Input {
    Up,
    Down,
    Left,
    Right,
    Accept,
    Back,
}
#[derive(Default)]
struct NavigationEdges(retrotree::controller::NavigationEdges);
impl NavigationEdges {
    fn direction(&mut self, id: u32, direction: Input, source: u8, down: bool) -> Option<Input> {
        let direction = digital_direction(direction)?;
        if source != 1 {
            return None;
        }
        self.0.dpad(id, direction, down).map(input_direction)
    }
    fn axis(&mut self, id: u32, axis: Axis, value: i16) -> Option<Input> {
        let horizontal = match axis {
            Axis::LeftX => true,
            Axis::LeftY => false,
            _ => return None,
        };
        self.0.axis(id, horizontal, value).map(input_direction)
    }
    fn remove(&mut self, id: u32) {
        self.0.remove(id);
    }
    fn repeats(&mut self, now: std::time::Instant) -> Vec<Input> {
        self.0
            .repeats(now)
            .into_iter()
            .map(|(_, direction)| input_direction(direction))
            .collect()
    }
}
fn digital_direction(input: Input) -> Option<retrotree::controller::Direction> {
    use retrotree::controller::Direction as D;
    Some(match input {
        Input::Up => D::Up,
        Input::Down => D::Down,
        Input::Left => D::Left,
        Input::Right => D::Right,
        _ => return None,
    })
}
fn input_direction(direction: retrotree::controller::Direction) -> Input {
    use retrotree::controller::Direction as D;
    match direction {
        D::Up => Input::Up,
        D::Down => Input::Down,
        D::Left => Input::Left,
        D::Right => Input::Right,
    }
}
fn retention_label(policy: Retention) -> &'static str {
    match policy {
        Retention::All => "Todas",
        Retention::TwoNewest => "Dos versiones válidas recientes",
        Retention::Installed => "Solo versión instalada",
        Retention::DeleteAfterInstall => "Eliminar tras instalar",
    }
}
fn select_for_operation(
    packages: &[Package],
    channel: &Channel,
    op: Operation,
    installed: Option<&str>,
) -> Result<Package> {
    let mut eligible = Vec::new();
    for p in packages {
        let Ok(version) = semver::Version::parse(&p.version) else {
            continue;
        };
        if !validation::permitted(&version, channel) {
            continue;
        }
        let allowed = match op {
            Operation::Update => validation::is_newer(
                &p.version,
                installed.ok_or("Versión instalada desconocida")?,
            )?,
            Operation::Repair | Operation::Reinstall => installed == Some(p.version.as_str()),
            _ => true,
        };
        if allowed {
            eligible.push(p.clone());
        }
    }
    validation::newest(&eligible, channel).ok_or_else(|| {
        if op == Operation::Update {
            "No hay una versión compatible más reciente".into()
        } else {
            "No hay paquetes compatibles para esta operación".into()
        }
    })
}
fn stage_label(stage: &Stage) -> &'static str {
    match stage {
        Stage::Checking => "Consultando versiones",
        Stage::Downloading => "Descargando",
        Stage::Verifying => "Verificando integridad",
        Stage::Extracting => "Validando paquete",
        Stage::Installing => "Instalando",
        Stage::Registering => "Registrando",
        Stage::Recovering => "Recuperando",
        Stage::Complete => "Completado",
    }
}
fn operation_label(operation: Operation) -> &'static str {
    match operation {
        Operation::Install => "Instalar",
        Operation::Update => "Actualizar",
        Operation::Downgrade => "Instalar versión anterior",
        Operation::Reinstall => "Reinstalar",
        Operation::MigrateManual => "Migrar instalación manual",
        Operation::Repair => "Reparar",
        Operation::Uninstall => "Desinstalar",
        Operation::UninstallAllData => "Eliminar todos los datos de RetroTree",
        Operation::Recover => "Recuperar instalación",
    }
}
fn uninstall_choice_operation(selected: usize) -> Operation {
    if selected == 1 {
        Operation::UninstallAllData
    } else {
        Operation::Uninstall
    }
}
fn erase_all_confirmation_lines(preview: &Preview) -> Vec<String> {
    std::iter::once(format!(
        "Confirmación adicional: {}",
        operation_label(preview.operation)
    ))
    .chain(preview.description.clone())
    .chain(std::iter::once(
        "La próxima instalación reconstruirá el índice".into(),
    ))
    .collect()
}
fn wrap_dialog_lines(lines: &[String]) -> Vec<String> {
    const WIDTH: usize = 42;
    lines
        .iter()
        .flat_map(|line| {
            let mut wrapped = Vec::new();
            let mut current = String::new();
            for word in line.split_whitespace() {
                if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > WIDTH
                {
                    wrapped.push(std::mem::take(&mut current));
                }
                if !current.is_empty() {
                    current.push(' ');
                }
                current.push_str(word);
            }
            if !current.is_empty() {
                wrapped.push(current);
            }
            if wrapped.is_empty() {
                wrapped.push(String::new());
            }
            wrapped
        })
        .collect()
}
fn move_index(i: usize, action: Input, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    match action {
        Input::Up | Input::Left => (i + n - 1) % n,
        Input::Down | Input::Right => (i + 1) % n,
        _ => i.min(n - 1),
    }
}
fn key(k: Keycode) -> Option<Input> {
    Some(match k {
        Keycode::Up | Keycode::W => Input::Up,
        Keycode::Down | Keycode::S => Input::Down,
        Keycode::Left | Keycode::A => Input::Left,
        Keycode::Right | Keycode::D => Input::Right,
        Keycode::Return | Keycode::Space => Input::Accept,
        Keycode::Escape | Keycode::Backspace => Input::Back,
        _ => return None,
    })
}
fn button(b: Button) -> Option<Input> {
    Some(match b {
        Button::DPadUp => Input::Up,
        Button::DPadDown => Input::Down,
        Button::DPadLeft => Input::Left,
        Button::DPadRight => Input::Right,
        Button::A => Input::Accept,
        Button::B => Input::Back,
        _ => return None,
    })
}
fn box_at(x: i32, y: i32, w: u32, h: u32) -> Rect {
    Rect { x, y, w, h }
}
fn draw(c: &mut Canvas<Window>, t: &mut Text<'_>, app: &App) -> Result<()> {
    let (w, h) = c.output_size()?;
    let small = w < 500 || h < 350;
    let font = if small { 11 } else { 17 };
    let row = if small { 20u32 } else { 32u32 };
    let pad = if small { 5 } else { 14 };
    c.set_draw_color(graphics::BG);
    c.clear();
    graphics::fill(c, box_at(0, 0, w, row), graphics::PANEL)?;
    t.draw(
        c,
        if app.demo {
            "RetroTree Manager · SIMULACIÓN"
        } else {
            "RetroTree Manager"
        },
        box_at(pad, 0, w.saturating_sub(pad as u32 * 2), row),
        font,
        graphics::ACCENT,
    )?;
    let version = app
        .installation
        .version
        .as_deref()
        .unwrap_or(if app.installation.present {
            "desconocida"
        } else {
            "sin instalar"
        });
    let installation_label = match app.installation.state {
        InstallationState::NotInstalled => "Sin instalar",
        InstallationState::ManualUnknownVersion => "Instalación manual · versión desconocida",
        InstallationState::ManualKnownVersion => "Instalación manual",
        InstallationState::Managed => "Instalación administrada",
        InstallationState::Incomplete => "Instalación incompleta o dañada",
        InstallationState::Indeterminate => "Estado de instalación indeterminado",
        InstallationState::RecoveryPending => "Recuperación pendiente",
    };
    let status = [
        format!(
            "Gestor {} · RetroTree {} · {}",
            env!("CARGO_PKG_VERSION"),
            version,
            installation_label
        ),
        format!(
            "Canal {:?} · {} · {}",
            app.channel,
            network_label(app.online, app.network_status),
            std::env::consts::ARCH
        ),
        if app.demo {
            "Paquete de prueba en memoria".into()
        } else {
            "Paquetes locales disponibles desde el menú".into()
        },
    ];
    for (i, line) in status.iter().enumerate() {
        t.draw(
            c,
            line,
            box_at(
                pad,
                ((i as u32 + 1) * row) as i32,
                w.saturating_sub(pad as u32 * 2),
                row,
            ),
            font,
            graphics::MUTED,
        )?;
    }
    let top = row * 4;
    let footer = row.min(h);
    let available = h.saturating_sub(top + footer);
    let visible = (available / row).max(1) as usize;
    let items = app.items();
    let start = app
        .selected
        .saturating_sub(visible.saturating_sub(1))
        .min(items.len().saturating_sub(visible));
    for (i, (_, label)) in items.iter().enumerate().skip(start).take(visible) {
        let y = top + ((i - start) as u32) * row;
        if i == app.selected {
            graphics::fill(
                c,
                box_at(pad, y as i32, w.saturating_sub(pad as u32 * 2), row),
                graphics::PANEL,
            )?;
            graphics::outline(
                c,
                box_at(pad, y as i32, w.saturating_sub(pad as u32 * 2), row),
                graphics::ACCENT,
            )?;
        }
        t.draw(
            c,
            label,
            box_at(
                pad + 5,
                y as i32,
                w.saturating_sub((pad as u32 + 5) * 2),
                row,
            ),
            font,
            graphics::WHITE,
        )?;
    }
    if app.pending.is_some() || app.dialog.is_some() {
        let (title, lines): (&str, Vec<String>) = if app.pending.is_some() {
            let mut lines = vec![
                if app.critical.load(Ordering::Relaxed) {
                    "Operación crítica. Espere a que termine."
                } else {
                    "B para cancelar"
                }
                .into(),
            ];
            if let Ok(slot) = app.progress.lock()
                && let Some(p) = slot.as_ref()
            {
                lines.push(stage_label(&p.stage).into());
                if p.stage == Stage::Downloading {
                    if let Some(name) = &app.active_package {
                        lines.push(format!("Paquete: {name}"));
                    }
                    lines.push(match p.total {
                        Some(total) => format!("{} / {} bytes", p.bytes, total),
                        None => format!("{} bytes · total desconocido", p.bytes),
                    });
                    let elapsed = app.started.elapsed().as_secs_f64();
                    if p.bytes > 0 && elapsed >= 1.0 {
                        let rate = p.bytes as f64 / elapsed;
                        lines.push(format!("Velocidad media: {:.1} KiB/s", rate / 1024.0));
                        if let Some(total) = p.total.filter(|&t| t >= p.bytes) {
                            lines.push(format!(
                                "Restante estimado: {:.0} s",
                                (total - p.bytes) as f64 / rate
                            ));
                        }
                    }
                }
            } else {
                lines.push("Comprobando…".into());
            }
            ("Operación en curso", lines)
        } else {
            match app.dialog.as_ref().unwrap() {
                Dialog::Message(lines) => ("Información", lines.clone()),
                Dialog::Packages(packages) => (
                    "Seleccionar paquete",
                    packages
                        .iter()
                        .map(|p| format!("{} · {:?}", p.version, p.origin))
                        .collect(),
                ),
                Dialog::DownloadOffer(p, op) => (
                    "Confirmar descarga",
                    vec![
                        format!("Versión disponible: {}", p.version),
                        format!(
                            "Paquete: {}",
                            semver::Version::parse(&p.version)
                                .map(|v| retrotree_manager::archive::package_name(&v))
                                .unwrap_or_default()
                        ),
                        format!("Operación: {}", operation_label(*op)),
                        "A descargar y verificar · B cancelar".into(),
                    ],
                ),
                Dialog::Confirm(p, _) => (
                    "Confirmar operación",
                    std::iter::once(format!("Operación: {}", operation_label(p.operation)))
                        .chain(p.description.clone())
                        .collect(),
                ),
                Dialog::UninstallChoice => (
                    "Modalidad de desinstalación",
                    vec![
                        "Conservar datos de usuario · recomendado".into(),
                        "Eliminar todos los datos de RetroTree".into(),
                    ],
                ),
                Dialog::EraseAllConfirm(p) => {
                    ("Confirmación adicional", erase_all_confirmation_lines(p))
                }
                Dialog::Settings => (
                    "Configuración",
                    vec![
                        format!("Canal: {:?}", app.channel),
                        format!(
                            "Conexión: {}",
                            if app.online {
                                "habilitada"
                            } else {
                                "deshabilitada"
                            }
                        ),
                        format!("Conservación: {}", retention_label(app.retention)),
                    ],
                ),
                Dialog::Local(inv) => (
                    "Paquetes locales",
                    inv.entries
                        .iter()
                        .map(|e| {
                            let installed = app.installation.version.as_deref()
                                == Some(e.package.version.as_str());
                            format!(
                                "{}{} · aarch64 · {} B · {} · {}",
                                e.package.version,
                                if installed { " · instalado" } else { "" },
                                e.size,
                                if e.valid.is_ok() {
                                    "válido"
                                } else {
                                    "inválido"
                                },
                                if e.managed { "administrado" } else { "externo" }
                            )
                        })
                        .chain(std::iter::once(format!(
                            "Limpiar descargas incompletas ({})",
                            inv.abandoned
                        )))
                        .collect(),
                ),
                Dialog::LocalActions(e) => (
                    "Acciones del paquete",
                    App::local_actions(e, &app.installation)
                        .iter()
                        .map(|(_, label)| label.to_string())
                        .chain(e.valid.as_ref().err().map(|err| format!("Error: {err}")))
                        .collect(),
                ),
                Dialog::Maintain(p, delete) => (
                    if *delete {
                        "Confirmar eliminación"
                    } else {
                        "Confirmar registro"
                    },
                    vec![
                        format!("Versión {}", p.version),
                        if *delete {
                            "Solo se elimina el paquete comprimido y sus auxiliares".into()
                        } else {
                            "El gestor podrá eliminar este paquete según la política".into()
                        },
                        "A confirmar · B cancelar".into(),
                    ],
                ),
                Dialog::Clean => (
                    "Confirmar limpieza",
                    vec![
                        "Eliminar solo temporales administrados de más de 24 h".into(),
                        "A confirmar · B cancelar".into(),
                    ],
                ),
            }
        };
        let lines = if matches!(
            app.dialog,
            Some(Dialog::Message(_) | Dialog::Confirm(_, _) | Dialog::EraseAllConfirm(_))
        ) {
            wrap_dialog_lines(&lines)
        } else {
            lines
        };
        let x = (w / 20) as i32;
        let width = w.saturating_sub((x as u32) * 2);
        let cap = (h.saturating_sub(row * 4) / row).max(1) as usize;
        let count = lines.len().min(cap);
        let height = ((count as u32 + 2) * row).min(h);
        let y = ((h - height) / 2) as i32;
        graphics::fill(c, box_at(x, y, width, height), graphics::PANEL)?;
        graphics::outline(c, box_at(x, y, width, height), graphics::ACCENT)?;
        let title = if let Some(Dialog::Local(inv)) = &app.dialog {
            format!("Paquetes locales · Total {} B", inv.total_bytes)
        } else {
            title.to_owned()
        };
        t.draw(
            c,
            &title,
            box_at(x + 5, y, width.saturating_sub(10), row),
            font,
            graphics::ACCENT,
        )?;
        let offset = if matches!(
            app.dialog,
            Some(
                Dialog::Packages(_)
                    | Dialog::Local(_)
                    | Dialog::LocalActions(_)
                    | Dialog::UninstallChoice
            )
        ) {
            app.scroll
                .saturating_sub(count.saturating_sub(1))
                .min(lines.len().saturating_sub(count))
        } else if matches!(
            app.dialog,
            Some(Dialog::Message(_) | Dialog::Confirm(_, _) | Dialog::EraseAllConfirm(_))
        ) {
            app.scroll.min(lines.len().saturating_sub(count))
        } else {
            0
        };
        for (i, line) in lines.iter().skip(offset).take(count).enumerate() {
            let selected = (matches!(app.dialog, Some(Dialog::Settings)) && app.scroll == i)
                || (matches!(
                    app.dialog,
                    Some(
                        Dialog::Packages(_)
                            | Dialog::Local(_)
                            | Dialog::LocalActions(_)
                            | Dialog::UninstallChoice
                    )
                ) && app.scroll == i + offset);
            t.draw(
                c,
                &format!("{}{}", if selected { "> " } else { "" }, line),
                box_at(
                    x + 5,
                    y + ((i as u32 + 1) * row) as i32,
                    width.saturating_sub(10),
                    row,
                ),
                font,
                graphics::WHITE,
            )?;
        }
    }
    t.draw(
        c,
        "A Confirmar · B Volver · D-Pad Navegar",
        box_at(
            pad,
            (h - footer) as i32,
            w.saturating_sub(pad as u32 * 2),
            footer,
        ),
        font,
        graphics::MUTED,
    )?;
    c.present();
    Ok(())
}
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        println!("retrotree-manager {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let mut demo = false;
    let mut smoke = false;
    let mut size = (640, 480);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--demo" => demo = true,
            "--ui-smoke" => smoke = true,
            "--size" => {
                i += 1;
                let s = args.get(i).ok_or("Falta tamaño")?;
                let (w, h) = s.split_once('x').ok_or("Use ANCHOxALTO")?;
                size = (
                    w.parse::<u32>().map_err(|_| "Ancho inválido")?,
                    h.parse::<u32>().map_err(|_| "Alto inválido")?,
                );
                if size.0 < 320 || size.1 < 240 || size.0 > 4096 || size.1 > 4096 {
                    return Err("Tamaño fuera de rango".into());
                }
            }
            _ => {
                return Err(
                    "Uso: retrotree-manager [--version] [--demo] [--ui-smoke] [--size ANCHOxALTO]"
                        .into(),
                );
            }
        }
        i += 1;
    }
    let sdl = sdl2::init()?;
    let video = sdl.video()?;
    let controllers = sdl.game_controller()?;
    let mut opened: Vec<_> = (0..controllers.num_joysticks()?)
        .filter_map(|i| controllers.open(i).ok())
        .collect();
    let mut builder = video.window("RetroTree Manager", size.0, size.1);
    builder.position_centered().resizable();
    if cfg!(target_os = "linux") && !smoke {
        builder.fullscreen_desktop();
    }
    let window = builder.build().map_err(|e| e.to_string())?;
    let mut canvas = window.into_canvas().build().map_err(|e| e.to_string())?;
    let creator = canvas.texture_creator();
    let mut text = Text::new(&creator)?;
    let mut events = sdl.event_pump()?;
    let mut app = App::new(demo);
    let mut navigation = NavigationEdges::default();
    loop {
        app.poll();
        if app.quit_requested && app.pending.is_none() {
            return Ok(());
        }
        for event in events.poll_iter() {
            let input = match event {
                Event::Quit { .. } => {
                    if app.pending.is_some() {
                        app.quit_requested = true;
                        if !app.critical.load(Ordering::Relaxed) {
                            app.cancel.cancel();
                        }
                        continue;
                    }
                    return Ok(());
                }
                Event::KeyDown {
                    keycode: Some(k),
                    repeat: false,
                    ..
                } => key(k),
                Event::ControllerButtonDown {
                    which, button: b, ..
                } => match b {
                    Button::DPadUp => navigation.direction(which, Input::Up, 1, true),
                    Button::DPadDown => navigation.direction(which, Input::Down, 1, true),
                    Button::DPadLeft => navigation.direction(which, Input::Left, 1, true),
                    Button::DPadRight => navigation.direction(which, Input::Right, 1, true),
                    _ => button(b),
                },
                Event::ControllerButtonUp {
                    which, button: b, ..
                } => match b {
                    Button::DPadUp => navigation.direction(which, Input::Up, 1, false),
                    Button::DPadDown => navigation.direction(which, Input::Down, 1, false),
                    Button::DPadLeft => navigation.direction(which, Input::Left, 1, false),
                    Button::DPadRight => navigation.direction(which, Input::Right, 1, false),
                    _ => None,
                },
                Event::ControllerAxisMotion {
                    which, axis, value, ..
                } => navigation.axis(which, axis, value),
                Event::ControllerDeviceAdded { which, .. } => {
                    if let Ok(c) = controllers.open(which) {
                        opened.push(c);
                    }
                    None
                }
                Event::ControllerDeviceRemoved { which, .. } => {
                    opened.retain(|c| c.instance_id() != which);
                    navigation.remove(which);
                    None
                }
                _ => None,
            };
            if let Some(input) = input
                && !app.action(input)
            {
                return Ok(());
            }
        }
        for input in navigation.repeats(std::time::Instant::now()) {
            if !app.action(input) {
                return Ok(());
            }
        }
        draw(&mut canvas, &mut text, &app)?;
        if smoke {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(32));
    }
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navigation_and_mapping() {
        assert_eq!(move_index(0, Input::Up, 3), 2);
        assert_eq!(move_index(2, Input::Down, 3), 0);
        assert_eq!(move_index(0, Input::Down, 0), 0);
        assert_eq!(button(Button::A), Some(Input::Accept));
        assert_eq!(button(Button::B), Some(Input::Back));
        assert_eq!(key(Keycode::Escape), Some(Input::Back));
    }
    #[test]
    fn left_stick_uses_hysteresis_and_deduplicates_dpad() {
        let mut edges = NavigationEdges::default();
        assert_eq!(edges.axis(7, Axis::LeftX, 15_999), None);
        assert_eq!(edges.axis(7, Axis::LeftX, 16_384), Some(Input::Right));
        assert_eq!(edges.direction(7, Input::Right, 1, true), None);
        assert_eq!(edges.axis(7, Axis::LeftX, 15_000), None);
        assert_eq!(edges.axis(7, Axis::LeftX, 9_000), None);
        assert_eq!(edges.direction(7, Input::Right, 1, false), None);
        assert_eq!(edges.axis(7, Axis::LeftX, 16_384), Some(Input::Right));
        assert_eq!(edges.axis(7, Axis::LeftY, -32_000), None);
        assert_eq!(edges.axis(7, Axis::LeftX, 9_000), Some(Input::Up));
        assert_eq!(edges.axis(7, Axis::RightX, 32_767), None);
    }
    #[test]
    fn network_status_distinguishes_disabled_and_unchecked() {
        assert_eq!(
            network_label(false, NetworkStatus::Disabled),
            "Red deshabilitada"
        );
        assert_eq!(
            network_label(true, NetworkStatus::NotChecked),
            "Conectividad no comprobada"
        );
        assert_eq!(
            network_label(true, NetworkStatus::Checking),
            "Consultando GitHub"
        );
        assert_eq!(
            network_label(true, NetworkStatus::Available),
            "Conexión disponible"
        );
        assert_eq!(
            network_label(true, NetworkStatus::Error),
            "Error de consulta"
        );
    }
    #[test]
    fn update_selection_requires_newer_compatible_version_and_prefers_local() {
        let package = |v: &str, origin| Package {
            id: v.into(),
            version: v.into(),
            origin,
        };
        let packages = vec![
            package("1.9.0", Origin::Release),
            package("1.10.0-alpha.2", Origin::Release),
            package("1.10.0-alpha.11", Origin::Release),
            package("1.10.0-alpha.11", Origin::Local),
            package("2.0.0-beta.1", Origin::Release),
        ];
        let selected =
            select_for_operation(&packages, &Channel::Alpha, Operation::Update, Some("1.9.0"))
                .unwrap();
        assert_eq!(selected.version, "2.0.0-beta.1");
        let selected = select_for_operation(
            &packages[..4],
            &Channel::Alpha,
            Operation::Update,
            Some("1.9.0"),
        )
        .unwrap();
        assert_eq!(selected.origin, Origin::Local);
        assert!(
            select_for_operation(
                &packages,
                &Channel::Stable,
                Operation::Update,
                Some("1.9.0")
            )
            .is_err()
        );
        assert!(
            select_for_operation(&packages, &Channel::Alpha, Operation::Update, Some("3.0.0"))
                .is_err()
        );
        assert!(select_for_operation(&packages, &Channel::Alpha, Operation::Update, None).is_err());
        assert!(select_for_operation(&packages, &Channel::Alpha, Operation::Install, None).is_ok());
    }
    #[test]
    fn local_version_actions_distinguish_downgrade() {
        let alpha_one = Installation {
            present: true,
            version: Some("0.1.0-alpha.1".into()),
            managed: true,
            recovery_pending: false,
            state: InstallationState::Managed,
        };
        let alpha_two = Package {
            id: "analyzer-alpha-two".into(),
            version: "0.1.0-alpha.2".into(),
            origin: Origin::Local,
        };
        assert_eq!(
            App::local_operation(&alpha_one, &alpha_two),
            Operation::Update
        );
        let installed = Installation {
            present: true,
            version: Some("2.0.0".into()),
            managed: true,
            recovery_pending: false,
            state: InstallationState::Managed,
        };
        let p = Package {
            id: "fixture".into(),
            version: "1.0.0".into(),
            origin: Origin::Local,
        };
        assert_eq!(App::local_operation(&installed, &p), Operation::Downgrade);
        let entry = LocalEntry {
            package: p,
            size: 10,
            valid: Ok(()),
            managed: true,
        };
        assert_eq!(
            App::local_actions(&entry, &installed)[0].1,
            "Instalar versión anterior"
        );
    }
    #[test]
    fn manual_install_offers_explicit_migration() {
        let installed = Installation {
            present: true,
            version: None,
            managed: false,
            recovery_pending: false,
            state: InstallationState::ManualUnknownVersion,
        };
        let package = Package {
            id: "fixture".into(),
            version: "1.2.3".into(),
            origin: Origin::Local,
        };
        assert_eq!(
            App::local_operation(&installed, &package),
            Operation::MigrateManual
        );
        let labels: Vec<_> = App::local_actions(
            &LocalEntry {
                package,
                size: 100,
                valid: Ok(()),
                managed: true,
            },
            &installed,
        )
        .into_iter()
        .map(|(_, label)| label)
        .collect();
        assert_eq!(labels.first(), Some(&"Migrar instalación manual"));
    }
    #[test]
    fn dialog_text_wraps_for_small_screens() {
        let wrapped = wrap_dialog_lines(&[
            "Archivos que serán sustituidos: retrotree/retrotree, autostart/090-retrotree".into(),
        ]);
        assert!(wrapped.len() > 1);
        assert!(wrapped.iter().all(|line| line.chars().count() <= 42));
    }
    #[test]
    fn uninstall_choices_default_to_preserving_data_and_back_cancels() {
        assert_eq!(uninstall_choice_operation(0), Operation::Uninstall);
        assert_eq!(uninstall_choice_operation(1), Operation::UninstallAllData);
        let mut app = App::new(true);
        app.pending = None;
        app.dialog = Some(Dialog::UninstallChoice);
        assert!(app.action(Input::Back));
        assert!(app.dialog.is_none());
    }
}
