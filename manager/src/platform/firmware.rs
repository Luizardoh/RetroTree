//! Read-only identification of ROCKNIX and compatible derivatives.
use crate::{contracts::InstallationState, planning::FileState};

pub(super) fn is_rocknix_family(contents: &str) -> bool {
    contents.lines().any(|line| {
        let Some((key, raw_value)) = line.split_once('=') else {
            return false;
        };
        let key = key.trim().to_ascii_uppercase();
        if !matches!(key.as_str(), "ID" | "NAME" | "OS_NAME" | "OS_BUILD") {
            return false;
        }
        let raw_value = raw_value.trim();
        let value = match raw_value.as_bytes().first().copied() {
            Some(quote @ (b'\'' | b'"'))
                if raw_value.as_bytes().last().copied() == Some(quote) && raw_value.len() >= 2 =>
            {
                &raw_value[1..raw_value.len() - 1]
            }
            Some(b'\'' | b'"') => return false,
            _ => {
                if !raw_value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
                {
                    return false;
                }
                raw_value
            }
        }
        .to_ascii_lowercase();
        if value
            .chars()
            .any(|c| matches!(c, '$' | '`' | ';' | '|' | '&' | '<' | '>'))
        {
            return false;
        }
        value
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| matches!(word, "rocknix" | "aurknix"))
    })
}

pub(super) fn matches_manual_install(
    binary: Option<&[u8]>,
    launcher: Option<&[u8]>,
    autostart: Option<&[u8]>,
    tools: Option<&[u8]>,
    expected_launcher: &[u8],
    expected_autostart: &[u8],
    legacy_autostart: &[u8],
) -> bool {
    binary.is_some_and(|b| b.starts_with(b"\x7fELF"))
        && launcher == Some(expected_launcher)
        && (autostart == Some(expected_autostart) || autostart == Some(legacy_autostart))
        && tools.is_none_or(|bytes| Some(bytes) == launcher)
}

pub(super) fn installation_state(states: [FileState; 5]) -> InstallationState {
    let receipt = states[4] == FileState::Owned;
    if receipt {
        return if states[..4].iter().all(|s| *s == FileState::Owned) {
            InstallationState::Managed
        } else {
            InstallationState::Incomplete
        };
    }
    if states[..3].iter().all(|s| *s == FileState::Manual)
        && matches!(states[3], FileState::Manual | FileState::Missing)
    {
        return InstallationState::ManualUnknownVersion;
    }
    if states.iter().all(|s| *s == FileState::Missing) {
        InstallationState::NotInstalled
    } else {
        InstallationState::Incomplete
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XF40H_OS_RELEASE: &str = r#"OS_NAME="ROCKNIX"
OS_VERSION="20260809"
OS_BUILD="rocknix"
GIT_ORGANIZATION="AveyondFly"
GIT_REPO="distribution_rocknix"
HOME_URL="https://rocknix.org"
BUILD_ID="08b301dfc1d68a914eaf323093c661530e168ae7"
BUILD_BRANCH="next"
BUILD_DATE="Sun Aug  9 08:19:53 UTC 2026"
HW_DEVICE="RK3326"
HW_ARCH="aarch64"
HW_CPU="Rockchip RK3326"
DISTRO_DEVICE="RK3326""#;

    #[test]
    fn recognizes_xf40h_os_release_fixture() {
        assert!(is_rocknix_family(XF40H_OS_RELEASE));
    }

    #[test]
    fn recognizes_standard_and_alternate_identifiers_case_insensitively() {
        for value in [
            "ID=rocknix\n",
            "ID='ROCKNIX'\n",
            "NAME=Rocknix\n",
            "OS_NAME=\"ROCKNIX\"\n",
            "OS_BUILD=rocknix\n",
            "ID=aurknix\n",
            "NAME=\"AURKNIX from ROCKNIX\"\n",
        ] {
            assert!(is_rocknix_family(value), "{value}");
        }
    }

    #[test]
    fn ignores_unrelated_fields_and_unknown_firmware() {
        assert!(!is_rocknix_family(
            "GIT_REPO=rocknix\nHW_DEVICE=aurknix\nID=unknown\nNAME=Other Linux\n"
        ));
        assert!(!is_rocknix_family("ID=unknown\nNAME=Other Linux\n"));
        assert!(!is_rocknix_family("ID=\"ROCKNIX\"; echo ignored\n"));
        assert!(!is_rocknix_family("ID=$(rocknix)\n"));
    }

    #[test]
    fn identifies_manual_install_without_manager_receipt() {
        let launcher = include_bytes!("../../../packaging/rocknix/RetroTree.sh");
        let autostart = include_bytes!("../../../packaging/rocknix/090-retrotree");
        let legacy_autostart = include_bytes!("fixtures/090-retrotree-manual-v1");
        let mut expected_legacy = autostart[..10].to_vec();
        expected_legacy.push(b'\n');
        expected_legacy.extend_from_slice(&autostart[10..]);
        assert_eq!(legacy_autostart.as_slice(), expected_legacy);
        assert_eq!(autostart.len(), 210);
        assert_eq!(legacy_autostart.len(), 211);
        assert!(matches_manual_install(
            Some(b"\x7fELFfixture"),
            Some(launcher),
            Some(autostart),
            Some(launcher),
            launcher,
            autostart,
            legacy_autostart,
        ));
        assert!(matches_manual_install(
            Some(b"\x7fELFfixture"),
            Some(launcher),
            Some(legacy_autostart),
            Some(launcher),
            launcher,
            autostart,
            legacy_autostart,
        ));
        let mut changed_autostart = autostart.to_vec();
        changed_autostart[10] ^= 1;
        assert!(!matches_manual_install(
            Some(b"\x7fELFfixture"),
            Some(launcher),
            Some(&changed_autostart),
            Some(launcher),
            launcher,
            autostart,
            legacy_autostart,
        ));
        assert!(!matches_manual_install(
            Some(b"\x7fELFfixture"),
            Some(launcher),
            Some(autostart),
            Some(b"foreign"),
            launcher,
            autostart,
            legacy_autostart,
        ));
    }

    #[test]
    fn classifies_unmanaged_and_managed_installation_states() {
        assert_eq!(
            installation_state([FileState::Missing; 5]),
            InstallationState::NotInstalled
        );
        assert_eq!(
            installation_state([
                FileState::Manual,
                FileState::Manual,
                FileState::Manual,
                FileState::Missing,
                FileState::Missing,
            ]),
            InstallationState::ManualUnknownVersion
        );
        assert_eq!(
            installation_state([FileState::Owned; 5]),
            InstallationState::Managed
        );
        assert_eq!(
            installation_state([
                FileState::Owned,
                FileState::Modified,
                FileState::Owned,
                FileState::Owned,
                FileState::Owned,
            ]),
            InstallationState::Incomplete
        );
    }
}
