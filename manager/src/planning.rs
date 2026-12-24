//! Pure preflight planning. The platform adapter supplies file states after
//! checking paths, ownership and hashes.
use crate::{
    contracts::{Component, Operation, Result},
    validation::is_newer,
};

pub const COMPONENTS: [Component; 5] = [
    Component::Executable,
    Component::Launcher,
    Component::Autostart,
    Component::ToolsLauncher,
    Component::Receipt,
];

/// Paths are relative to the verified /storage/.config root.
pub fn relative_path(component: Component) -> &'static str {
    match component {
        Component::Executable => "retrotree/retrotree",
        Component::Launcher => "retrotree/RetroTree.sh",
        Component::Autostart => "autostart/090-retrotree",
        Component::ToolsLauncher => "modules/RetroTree.sh",
        Component::Receipt => ".retrotree-manager/installed.json",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileState {
    Missing,
    Owned,
    Modified,
    Foreign,
    /// A manually installed component matched against trusted templates.
    /// A migration still requires explicit confirmation.
    Manual,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Write(Component),
    Remove(Component),
}

pub fn plan(
    operation: Operation,
    files: [FileState; 5],
    installed: Option<&str>,
    candidate: Option<&str>,
    migrate: bool,
) -> Result<Vec<Change>> {
    let exists = files.iter().any(|s| *s != FileState::Missing);
    match operation {
        Operation::Install if exists => return Err("Ya existen componentes".into()),
        Operation::Update
        | Operation::Downgrade
        | Operation::Reinstall
        | Operation::Repair
        | Operation::Uninstall
            if !exists =>
        {
            return Err("No hay instalación".into());
        }
        _ => {}
    }
    if files.contains(&FileState::Foreign) {
        return Err("Hay archivos de otra aplicación".into());
    }
    if files.contains(&FileState::Modified) {
        return Err("Hay archivos modificados sin verificar".into());
    }
    if files.contains(&FileState::Manual) && (!migrate || operation == Operation::Uninstall) {
        return Err("Se requiere migración explícita antes de modificar".into());
    }
    if operation == Operation::Uninstall {
        return Ok(COMPONENTS
            .into_iter()
            .zip(files)
            .filter_map(|(c, s)| (s == FileState::Owned).then_some(Change::Remove(c)))
            .collect());
    }
    let candidate = candidate.ok_or("Falta paquete verificado")?;
    let candidate_version = semver::Version::parse(candidate).map_err(|e| e.to_string())?;
    if operation == Operation::Reinstall
        && let Some(installed) = installed
    {
        let installed = semver::Version::parse(installed).map_err(|e| e.to_string())?;
        if candidate_version.cmp_precedence(&installed).is_ne() {
            return Err(
                "Reinstalar requiere la versión instalada; use Actualizar para una versión nueva"
                    .into(),
            );
        }
    }
    if operation == Operation::Update {
        let installed =
            installed.ok_or("Versión instalada desconocida. Use migración explícita")?;
        if !is_newer(candidate, installed)? {
            return Err("No hay una versión más reciente".into());
        }
    }
    if operation == Operation::Downgrade {
        let installed = semver::Version::parse(installed.ok_or("Versión instalada desconocida")?)
            .map_err(|e| e.to_string())?;
        if !candidate_version.cmp_precedence(&installed).is_lt() {
            return Err("La versión seleccionada no es anterior".into());
        }
    }
    if operation == Operation::Repair
        && let Some(installed) = installed
    {
        let installed = semver::Version::parse(installed).map_err(|e| e.to_string())?;
        if candidate_version.cmp_precedence(&installed).is_ne() {
            return Err("Reparar requiere la misma versión instalada".into());
        }
    }
    Ok(COMPONENTS.into_iter().map(Change::Write).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn install_never_touches_cache() {
        let changes = plan(
            Operation::Install,
            [FileState::Missing; 5],
            None,
            Some("1.0.0"),
            false,
        )
        .unwrap();
        assert_eq!(changes.len(), 5);
        assert!(
            COMPONENTS
                .into_iter()
                .all(|c| !relative_path(c).contains("cache"))
        );
    }
    #[test]
    fn manual_migration_only_writes_fixed_managed_paths() {
        let changes = plan(
            Operation::Reinstall,
            [
                FileState::Manual,
                FileState::Manual,
                FileState::Manual,
                FileState::Manual,
                FileState::Missing,
            ],
            None,
            Some("1.0.0"),
            true,
        )
        .unwrap();
        assert_eq!(changes.len(), COMPONENTS.len());
        assert!(changes.iter().all(|change| match change {
            Change::Write(component) => {
                let path = relative_path(*component);
                !path.contains("cache") && !path.contains("preferences")
            }
            Change::Remove(_) => false,
        }));
    }
    #[test]
    fn foreign_and_modified_are_rejected() {
        for state in [FileState::Foreign, FileState::Modified] {
            let mut files = [FileState::Owned; 5];
            files[2] = state;
            assert!(plan(Operation::Uninstall, files, Some("1.0.0"), None, false).is_err());
        }
    }
    #[test]
    fn migration_and_downgrade_require_safe_choices() {
        let files = [FileState::Manual; 5];
        assert!(plan(Operation::Reinstall, files, None, Some("1.0.0"), false).is_err());
        assert!(plan(Operation::Reinstall, files, None, Some("1.0.0"), true).is_ok());
        assert!(plan(Operation::Uninstall, files, None, None, true).is_err());
        assert!(
            plan(
                Operation::Update,
                [FileState::Owned; 5],
                Some("2.0.0"),
                Some("1.0.0"),
                false
            )
            .is_err()
        );
    }
    #[test]
    fn explicit_downgrade_requires_an_older_version() {
        let files = [FileState::Owned; 5];
        assert!(
            plan(
                Operation::Downgrade,
                files,
                Some("2.0.0"),
                Some("1.0.0"),
                false
            )
            .is_ok()
        );
        assert!(
            plan(
                Operation::Downgrade,
                files,
                Some("2.0.0"),
                Some("2.0.0"),
                false
            )
            .is_err()
        );
        assert!(plan(Operation::Downgrade, files, None, Some("1.0.0"), false).is_err());
    }
    #[test]
    fn uninstall_only_removes_owned_files() {
        let mut files = [FileState::Owned; 5];
        files[3] = FileState::Missing;
        let changes = plan(Operation::Uninstall, files, Some("1.0.0"), None, false).unwrap();
        assert_eq!(changes.len(), 4);
        assert!(!changes.contains(&Change::Remove(Component::ToolsLauncher)));
    }
}
