//! In-memory providers for the SDL demonstration and tests.
use crate::contracts::*;
use std::sync::Mutex;

pub struct Demo {
    state: Mutex<(bool, u64)>,
    package: Mutex<bool>,
}
impl Default for Demo {
    fn default() -> Self {
        Self {
            state: Mutex::new((false, 0)),
            package: Mutex::new(true),
        }
    }
}
impl Packages for Demo {
    fn local(&self, _: &Channel) -> Result<Vec<Package>> {
        if !*self.package.lock().map_err(|e| e.to_string())? {
            return Ok(vec![]);
        }
        Ok(vec![Package {
            id: "fixture".into(),
            version: "0.1.0-alpha.1".into(),
            origin: Origin::Local,
        }])
    }
    fn verify(
        &self,
        package: &Package,
        cancel: &Cancellation,
        report: &Report,
    ) -> Result<VerifiedPackage> {
        cancel.check()?;
        if package.id != "fixture" || !*self.package.lock().map_err(|e| e.to_string())? {
            return Err("Fixture desconocido".into());
        }
        report(Progress {
            stage: Stage::Verifying,
            bytes: 0,
            total: None,
        });
        Ok(VerifiedPackage {
            package: package.clone(),
            components: vec![],
            _lease: None,
        })
    }
    fn inventory(&self, c: &Cancellation, _: &Report) -> Result<LocalInventory> {
        c.check()?;
        let entries = self
            .local(&Channel::Alpha)?
            .into_iter()
            .map(|package| LocalEntry {
                package,
                size: 1024,
                valid: Ok(()),
                managed: true,
            })
            .collect();
        Ok(LocalInventory {
            entries,
            total_bytes: if *self.package.lock().map_err(|e| e.to_string())? {
                1024
            } else {
                0
            },
            abandoned: 0,
        })
    }
    fn delete(&self, p: &Package) -> Result<()> {
        if p.id != "fixture" {
            return Err("Paquete desconocido".into());
        }
        *self.package.lock().map_err(|e| e.to_string())? = false;
        Ok(())
    }
    fn clean_partials(&self) -> Result<usize> {
        Ok(0)
    }
    fn retain(&self, policy: Retention, _: &str) -> Result<()> {
        if policy == Retention::DeleteAfterInstall {
            *self.package.lock().map_err(|e| e.to_string())? = false;
        }
        Ok(())
    }
}
impl Releases for Demo {
    fn list(&self, _: &Channel, cancel: &Cancellation) -> Result<Vec<Package>> {
        cancel.check()?;
        Ok(vec![])
    }
    fn download(&self, _: &Package, _: &Cancellation, _: &Report) -> Result<Package> {
        Err("La demostración no descarga archivos".into())
    }
}
impl Installer for Demo {
    fn inspect(&self) -> Result<Installation> {
        let (present, _) = *self.state.lock().map_err(|e| e.to_string())?;
        Ok(Installation {
            present,
            version: present.then(|| "0.1.0-alpha.1".into()),
            managed: present,
            recovery_pending: false,
            state: if present {
                InstallationState::Managed
            } else {
                InstallationState::NotInstalled
            },
        })
    }
    fn preview(&self, operation: Operation, package: Option<&VerifiedPackage>) -> Result<Preview> {
        let (present, revision) = *self.state.lock().map_err(|e| e.to_string())?;
        let uninstall = matches!(
            operation,
            Operation::Uninstall | Operation::UninstallAllData
        );
        if !uninstall && package.is_none() {
            return Err("Falta paquete verificado".into());
        }
        if (operation == Operation::Install) == present && !uninstall {
            return Err("Estado de instalación incompatible".into());
        }
        if uninstall && !present {
            return Err("No hay instalación".into());
        }
        Ok(Preview {
            operation,
            revision: revision.to_string(),
            description: if operation == Operation::UninstallAllData {
                vec![
                    "Simulación en memoria".into(),
                    "Se eliminarían los datos de caché".into(),
                    "Las preferencias y paquetes locales se conservan".into(),
                    "No se modificará el dispositivo".into(),
                ]
            } else {
                vec![
                    "Simulación en memoria".into(),
                    "La caché y configuración se conservan".into(),
                    "No se modificará el dispositivo".into(),
                ]
            },
        })
    }
    fn execute(
        &self,
        preview: &Preview,
        package: Option<&VerifiedPackage>,
        report: &Report,
    ) -> Result<()> {
        let mut state = self.state.lock().map_err(|e| e.to_string())?;
        if state.1.to_string() != preview.revision {
            return Err("Vista previa obsoleta".into());
        }
        if !matches!(
            preview.operation,
            Operation::Uninstall | Operation::UninstallAllData
        ) && package.is_none()
        {
            return Err("Falta paquete".into());
        }
        report(Progress {
            stage: Stage::Installing,
            bytes: 0,
            total: None,
        });
        state.0 = !matches!(
            preview.operation,
            Operation::Uninstall | Operation::UninstallAllData
        );
        state.1 += 1;
        report(Progress {
            stage: Stage::Complete,
            bytes: 1,
            total: Some(1),
        });
        Ok(())
    }
    fn recover(&self, _: &Report) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn demo_rejects_stale_preview_and_preserves_state() {
        let demo = Demo::default();
        let cancel = Cancellation::default();
        let report = |_: Progress| {};
        let p = demo.local(&Channel::Alpha).unwrap().remove(0);
        let verified = demo.verify(&p, &cancel, &report).unwrap();
        let preview = demo.preview(Operation::Install, Some(&verified)).unwrap();
        demo.execute(&preview, Some(&verified), &report).unwrap();
        assert!(demo.execute(&preview, Some(&verified), &report).is_err());
        assert!(demo.inspect().unwrap().present);
        let removal = demo.preview(Operation::Uninstall, None).unwrap();
        demo.execute(&removal, None, &report).unwrap();
        assert!(!demo.inspect().unwrap().present);
    }
    #[test]
    fn demo_previews_both_uninstall_modes() {
        let demo = Demo::default();
        let cancel = Cancellation::default();
        let report = |_: Progress| {};
        let package = demo.local(&Channel::Alpha).unwrap().remove(0);
        let verified = demo.verify(&package, &cancel, &report).unwrap();
        let install = demo.preview(Operation::Install, Some(&verified)).unwrap();
        demo.execute(&install, Some(&verified), &report).unwrap();
        for operation in [Operation::Uninstall, Operation::UninstallAllData] {
            let preview = demo.preview(operation, None).unwrap();
            assert_eq!(preview.operation, operation);
            if operation == Operation::UninstallAllData {
                assert!(
                    preview
                        .description
                        .iter()
                        .any(|line| line.contains("caché"))
                );
            } else {
                assert!(
                    preview
                        .description
                        .iter()
                        .any(|line| line.contains("conservan"))
                );
            }
        }
    }
    #[test]
    fn cancelled_verification_stops() {
        let d = Demo::default();
        let c = Cancellation::default();
        c.cancel();
        let p = d.local(&Channel::Alpha).unwrap().remove(0);
        assert!(d.verify(&p, &c, &|_| {}).is_err());
    }
}
