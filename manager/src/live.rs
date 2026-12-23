use crate::{archive, contracts::*, local_packages::Store, platform::Rocknix, releases::Github};
use std::path::PathBuf;

pub struct Live {
    pub directory: PathBuf,
    pub platform: Rocknix,
}
impl Live {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            platform: Rocknix,
        }
    }
    fn store(&self) -> Store {
        Store::new(&self.directory)
    }
    fn no_recovery(&self) -> Result<()> {
        if self.platform.inspect()?.recovery_pending {
            Err("Recupere la instalación antes de eliminar paquetes".into())
        } else {
            Ok(())
        }
    }
}
impl Packages for Live {
    fn local(&self, channel: &Channel) -> Result<Vec<Package>> {
        archive::discover(&self.directory.join("packages"), channel)
    }
    fn verify(&self, p: &Package, c: &Cancellation, r: &Report) -> Result<VerifiedPackage> {
        self.store().verify(p, c, r)
    }
    fn inventory(&self, c: &Cancellation, r: &Report) -> Result<LocalInventory> {
        self.store().inventory(c, r)
    }
    fn register(&self, p: &Package) -> Result<()> {
        self.store().register(p)
    }
    fn delete(&self, p: &Package) -> Result<()> {
        self.store().delete(p, || self.no_recovery())
    }
    fn clean_partials(&self) -> Result<usize> {
        self.store().clean_partials()
    }
    fn retain(&self, policy: Retention, installed: &str) -> Result<()> {
        self.store()
            .retain(policy, installed, || self.no_recovery())
    }
}
impl Releases for Live {
    fn list(&self, ch: &Channel, c: &Cancellation) -> Result<Vec<Package>> {
        Github {
            directory: self.directory.clone(),
        }
        .list(ch, c)
    }
    fn download(&self, p: &Package, c: &Cancellation, r: &Report) -> Result<Package> {
        Github {
            directory: self.directory.clone(),
        }
        .download(p, c, r)
    }
}
impl Installer for Live {
    fn inspect(&self) -> Result<Installation> {
        self.platform.inspect()
    }
    fn preview(&self, op: Operation, p: Option<&VerifiedPackage>) -> Result<Preview> {
        self.platform.preview(op, p)
    }
    fn execute(&self, preview: &Preview, p: Option<&VerifiedPackage>, r: &Report) -> Result<()> {
        self.platform.execute(preview, p, r)
    }
    fn recover(&self, r: &Report) -> Result<()> {
        self.platform.recover(r)
    }
}
