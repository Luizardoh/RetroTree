//! ROCKNIX integration. Production writes use descriptor-relative Linux operations.
#[cfg(any(target_os = "linux", test))]
#[path = "platform/firmware.rs"]
mod firmware;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(target_os = "linux"))]
use crate::contracts::*;

pub struct Rocknix;
#[cfg(not(target_os = "linux"))]
impl Installer for Rocknix {
    fn inspect(&self) -> Result<Installation> {
        Ok(Installation {
            present: false,
            version: None,
            managed: false,
            recovery_pending: false,
            state: InstallationState::Indeterminate,
        })
    }
    fn preview(&self, _: Operation, _: Option<&VerifiedPackage>) -> Result<Preview> {
        Err("Instalación disponible solo en ROCKNIX ARM64".into())
    }
    fn execute(&self, _: &Preview, _: Option<&VerifiedPackage>, _: &Report) -> Result<()> {
        Err("Plataforma no compatible".into())
    }
    fn recover(&self, _: &Report) -> Result<()> {
        Err("Plataforma no compatible".into())
    }
}
