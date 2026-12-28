//! Shared validation helpers. Passing these checks alone does not authorize
//! installation. The archive and platform adapters perform additional checks.
use crate::contracts::{Channel, Origin, Package, Result};
use flate2::read::MultiGzDecoder;
use semver::Version;
use sha2::{Digest, Sha256};
use std::{
    cmp::Ordering,
    io::{self, Read},
};

pub fn permitted(version: &Version, channel: &Channel) -> bool {
    if version.pre.is_empty() {
        return true;
    }
    let label = version.pre.as_str().split('.').next().unwrap_or("");
    match channel {
        Channel::Stable => false,
        Channel::Beta => matches!(label, "beta" | "rc"),
        Channel::Alpha => matches!(label, "alpha" | "beta" | "rc"),
    }
}

/// Invalid versions are excluded. Equal precedence favors a local package.
pub fn newest(packages: &[Package], channel: &Channel) -> Option<Package> {
    packages
        .iter()
        .filter_map(|p| {
            let v = Version::parse(&p.version).ok()?;
            permitted(&v, channel).then_some((p, v))
        })
        .max_by(|(a, av), (b, bv)| {
            av.cmp_precedence(bv)
                .then_with(|| (a.origin == Origin::Local).cmp(&(b.origin == Origin::Local)))
        })
        .map(|(p, _)| p.clone())
}

pub fn is_newer(candidate: &str, installed: &str) -> Result<bool> {
    let a = Version::parse(candidate).map_err(|e| e.to_string())?;
    let b = Version::parse(installed).map_err(|e| e.to_string())?;
    Ok(a.cmp_precedence(&b) == Ordering::Greater)
}

/// Hash a bounded compressed stream. The expected digest comes from the
/// package checksum sidecar. This detects corruption and does not authenticate it.
pub fn verify_sha256(mut reader: impl Read, expected: &str, limit: u64) -> Result<u64> {
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("SHA-256 inválido".into());
    }
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        total = total.checked_add(n as u64).ok_or("Tamaño inválido")?;
        if total > limit {
            return Err("Paquete demasiado grande".into());
        }
        hash.update(&buf[..n]);
    }
    if !format!("{:x}", hash.finalize()).eq_ignore_ascii_case(expected) {
        return Err("SHA-256 no coincide".into());
    }
    Ok(total)
}

/// Check gzip integrity and bound expanded bytes without storing the output.
/// The TAR adapter also enforces entry and size limits.
pub fn verify_gzip(reader: impl Read, limit: u64) -> Result<u64> {
    let mut decoder = MultiGzDecoder::new(reader).take(limit.saturating_add(1));
    let n = io::copy(&mut decoder, &mut io::sink()).map_err(|e| format!("Gzip inválido: {e}"))?;
    if n > limit {
        return Err("Contenido descomprimido demasiado grande".into());
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use std::io::Write;
    fn package(v: &str, origin: Origin) -> Package {
        Package {
            id: v.into(),
            version: v.into(),
            origin,
        }
    }
    #[test]
    fn channel_and_semver_selection() {
        let p = vec![
            package("1.9.0", Origin::Release),
            package("1.10.0-alpha.2", Origin::Local),
            package("1.10.0-alpha.11", Origin::Release),
            package("1.10.0-alpha.11", Origin::Local),
            package("invalid", Origin::Local),
        ];
        assert_eq!(newest(&p, &Channel::Alpha).unwrap().origin, Origin::Local);
        assert_eq!(newest(&p, &Channel::Beta).unwrap().version, "1.9.0");
        assert!(is_newer("1.10.0", "1.9.0").unwrap());
        assert!(!is_newer("1.0.0+build", "1.0.0").unwrap());
        assert!(is_newer("bad", "1.0.0").is_err());
    }
    #[test]
    fn older_installation_recognizes_current_analyzer_as_update() {
        let installed = "0.1.0-alpha.2";
        let current = retrotree::VERSION;
        assert!(is_newer(current, installed).unwrap());
        assert!(!is_newer(installed, current).unwrap());
        let packages = [
            package(installed, Origin::Local),
            package(current, Origin::Release),
        ];
        assert_eq!(newest(&packages, &Channel::Alpha).unwrap().version, current);
        assert!(
            crate::planning::plan(
                crate::contracts::Operation::Update,
                [crate::planning::FileState::Owned; 5],
                Some(installed),
                Some(current),
            )
            .is_ok()
        );
    }

    #[test]
    fn package_versions_are_valid_and_manager_version_matches_workflow() {
        let manager = env!("CARGO_PKG_VERSION");
        assert!(Version::parse(retrotree::VERSION).is_ok());
        assert!(Version::parse(manager).is_ok());
        let workflow = include_str!("../../.github/workflows/rocknix-arm64.yml");
        let check = format!(
            "require_equal \"RetroTree Manager Cargo version\" \"$manager_version\" \"{manager}\""
        );
        assert!(workflow.lines().any(|line| line.trim() == check));
    }

    #[test]
    fn multicomponent_alpha_updates_use_semver_precedence() {
        use crate::{
            contracts::Operation,
            planning::{FileState, plan},
        };
        let versions = [
            "0.1.0-alpha.6",
            "0.1.0-alpha.6.5",
            "0.1.0-alpha.6.5.1",
            "0.1.0-alpha.6.5.2",
            "0.1.0-alpha.6.5.10",
            "0.1.0-alpha.6.6",
            "0.1.0-alpha.7",
        ];
        for (i, installed) in versions.iter().enumerate() {
            for (j, candidate) in versions.iter().enumerate() {
                assert_eq!(is_newer(candidate, installed).unwrap(), j > i);
                assert_eq!(
                    plan(
                        Operation::Update,
                        [FileState::Owned; 5],
                        Some(installed),
                        Some(candidate)
                    )
                    .is_ok(),
                    j > i
                );
            }
        }
        let packages: Vec<_> = versions
            .iter()
            .map(|v| package(v, Origin::Release))
            .collect();
        assert_eq!(
            newest(&packages, &Channel::Alpha).unwrap().version,
            "0.1.0-alpha.7"
        );
    }
    #[test]
    fn digest_and_bounds() {
        let digest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(verify_sha256(&b"abc"[..], digest, 3).unwrap(), 3);
        assert!(verify_sha256(&b"abd"[..], digest, 3).is_err());
        assert!(verify_sha256(&b"abc"[..], digest, 2).is_err());
        assert!(verify_sha256(&b"abc"[..], "bad", 3).is_err());
    }
    #[test]
    fn gzip_integrity_and_expansion_limit() {
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&vec![42; 8192]).unwrap();
        let bytes = enc.finish().unwrap();
        assert_eq!(verify_gzip(&bytes[..], 8192).unwrap(), 8192);
        assert!(verify_gzip(&bytes[..], 8191).is_err());
        assert!(verify_gzip(&bytes[..bytes.len() - 3], 8192).is_err());
    }
}
