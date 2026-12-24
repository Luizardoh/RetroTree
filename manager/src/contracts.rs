use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Channel {
    Stable,
    Beta,
    Alpha,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    /// Opaque provider key. Never used as a filesystem destination.
    pub id: String,
    pub version: String,
    pub origin: Origin,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Local,
    Release,
}

/// Only a package adapter may produce this after validating the archive,
/// manifest, platform and checksums. No destination paths come from the archive.
#[derive(Clone, Debug)]
pub struct VerifiedPackage {
    pub(crate) package: Package,
    pub(crate) components: Vec<(Component, Vec<u8>)>,
    // Keeps the package store locked while an installation uses this package.
    pub(crate) _lease: Option<Arc<std::fs::File>>,
}
impl VerifiedPackage {
    pub fn package(&self) -> &Package {
        &self.package
    }
    pub fn components(&self) -> &[(Component, Vec<u8>)] {
        &self.components
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Component {
    Executable,
    Launcher,
    Autostart,
    ToolsLauncher,
    Receipt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Install,
    Update,
    Downgrade,
    Reinstall,
    MigrateManual,
    Repair,
    Uninstall,
    UninstallAllData,
    Recover,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Retention {
    All,
    #[default]
    TwoNewest,
    Installed,
    DeleteAfterInstall,
}
#[derive(Clone, Debug)]
pub struct LocalEntry {
    pub package: Package,
    pub size: u64,
    pub valid: std::result::Result<(), String>,
    pub managed: bool,
}
#[derive(Clone, Debug, Default)]
pub struct LocalInventory {
    pub entries: Vec<LocalEntry>,
    pub total_bytes: u64,
    pub abandoned: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallationState {
    NotInstalled,
    ManualUnknownVersion,
    ManualKnownVersion,
    Managed,
    Incomplete,
    Indeterminate,
    RecoveryPending,
}
#[derive(Clone, Debug)]
pub struct Installation {
    pub present: bool,
    pub version: Option<String>,
    pub managed: bool,
    pub recovery_pending: bool,
    pub state: InstallationState,
}
#[derive(Clone, Debug)]
pub struct Preview {
    pub operation: Operation,
    pub description: Vec<String>,
    /// Opaque revision used to detect changes between preview and execution.
    pub revision: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Checking,
    Downloading,
    Verifying,
    Extracting,
    Installing,
    Registering,
    Recovering,
    Complete,
}
#[derive(Clone, Debug)]
pub struct Progress {
    pub stage: Stage,
    pub bytes: u64,
    pub total: Option<u64>,
}
#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);
impl Cancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
    pub fn check(&self) -> Result<()> {
        if self.cancelled() {
            Err("Operación cancelada".into())
        } else {
            Ok(())
        }
    }
}
pub type Report = dyn Fn(Progress) + Send + Sync;

pub trait Packages: Send + Sync {
    fn local(&self, channel: &Channel) -> Result<Vec<Package>>;
    fn verify(
        &self,
        package: &Package,
        cancel: &Cancellation,
        report: &Report,
    ) -> Result<VerifiedPackage>;
    fn inventory(&self, _: &Cancellation, _: &Report) -> Result<LocalInventory> {
        Err("Gestión local no disponible".into())
    }
    fn register(&self, _: &Package) -> Result<()> {
        Err("Registro no disponible".into())
    }
    fn delete(&self, _: &Package) -> Result<()> {
        Err("Eliminación no disponible".into())
    }
    fn clean_partials(&self) -> Result<usize> {
        Err("Limpieza no disponible".into())
    }
    fn retain(&self, _: Retention, _: &str) -> Result<()> {
        Err("Conservación no disponible".into())
    }
}
pub trait Releases: Send + Sync {
    fn list(&self, channel: &Channel, cancel: &Cancellation) -> Result<Vec<Package>>;
    fn download(
        &self,
        package: &Package,
        cancel: &Cancellation,
        report: &Report,
    ) -> Result<Package>;
}
pub trait Installer: Send + Sync {
    fn inspect(&self) -> Result<Installation>;
    fn preview(&self, operation: Operation, package: Option<&VerifiedPackage>) -> Result<Preview>;
    /// Revalidate the preview and ownership before modifying anything.
    /// Cancellation must not interrupt a critical transaction.
    fn execute(
        &self,
        preview: &Preview,
        package: Option<&VerifiedPackage>,
        report: &Report,
    ) -> Result<()>;
    fn recover(&self, report: &Report) -> Result<()>;
}
