//! Recoverable transaction over a store with atomic, durable writes.
use crate::contracts::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    Executable,
    Launcher,
    Autostart,
    ToolsLauncher,
    Receipt,
}
impl Part {
    pub const ALL: [Self; 5] = [
        Self::Executable,
        Self::Launcher,
        Self::Autostart,
        Self::ToolsLauncher,
        Self::Receipt,
    ];
    pub fn component(self) -> Component {
        match self {
            Self::Executable => Component::Executable,
            Self::Launcher => Component::Launcher,
            Self::Autostart => Component::Autostart,
            Self::ToolsLauncher => Component::ToolsLauncher,
            Self::Receipt => Component::Receipt,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Slot {
    Part(Part),
    Backup(usize),
    Journal,
}
pub trait Store {
    fn read(&self, slot: Slot) -> Result<Option<Vec<u8>>>;
    /// Replace atomically and sync both file and parent directory.
    fn write(&self, slot: Slot, data: &[u8]) -> Result<()>;
    fn remove(&self, slot: Slot) -> Result<()>;
}
pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn hash(data: &Option<Vec<u8>>) -> Option<String> {
    data.as_deref().map(digest)
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    part: Part,
    old: Option<String>,
    new: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    format: u32,
    records: Vec<Record>,
}

pub fn pending(store: &impl Store) -> Result<bool> {
    Ok(store.read(Slot::Journal)?.is_some())
}

pub fn recover(store: &impl Store) -> Result<()> {
    let Some(bytes) = store.read(Slot::Journal)? else {
        return Ok(());
    };
    let journal: Journal = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if journal.format != 1 || journal.records.len() > Part::ALL.len() {
        return Err("Diario inválido".into());
    }
    let mut seen = Vec::new();
    // Validate every backup and current file before changing anything.
    for (i, r) in journal.records.iter().enumerate() {
        if seen.contains(&r.part) {
            return Err("Diario duplicado".into());
        }
        seen.push(r.part);
        let backup = store.read(Slot::Backup(i))?;
        if hash(&backup) != r.old {
            return Err("Respaldo inválido".into());
        }
        let current = hash(&store.read(Slot::Part(r.part))?);
        if current != r.old && current != r.new {
            return Err("Archivo cambiado fuera de la transacción".into());
        }
    }
    for (i, r) in journal.records.iter().enumerate().rev() {
        let current = hash(&store.read(Slot::Part(r.part))?);
        if current == r.old {
            continue;
        }
        if current != r.new {
            return Err("Archivo cambiado durante la recuperación".into());
        }
        let backup = store.read(Slot::Backup(i))?;
        if hash(&backup) != r.old {
            return Err("Respaldo cambiado durante la recuperación".into());
        }
        match backup {
            Some(data) => store.write(Slot::Part(r.part), &data)?,
            None => store.remove(Slot::Part(r.part))?,
        }
    }
    store.remove(Slot::Journal)
}

pub fn revision(store: &impl Store) -> Result<String> {
    let hashes: Vec<_> = Part::ALL
        .into_iter()
        .map(|p| store.read(Slot::Part(p)).map(|v| hash(&v)))
        .collect::<Result<_>>()?;
    Ok(digest(
        &serde_json::to_vec(&hashes).map_err(|e| e.to_string())?,
    ))
}
pub fn execute(
    store: &impl Store,
    expected: &str,
    changes: &[(Part, Option<Vec<u8>>)],
) -> Result<()> {
    if pending(store)? {
        return Err("Recuperación pendiente".into());
    }
    if revision(store)? != expected {
        return Err("La instalación cambió. Revise otra vez".into());
    }
    let mut records = Vec::new();
    for (i, (part, new)) in changes.iter().enumerate() {
        if records.iter().any(|r: &Record| r.part == *part) {
            return Err("Cambio duplicado".into());
        }
        let old = store.read(Slot::Part(*part))?;
        match &old {
            Some(data) => store.write(Slot::Backup(i), data)?,
            None => store.remove(Slot::Backup(i))?,
        }
        records.push(Record {
            part: *part,
            old: hash(&old),
            new: hash(new),
        });
    }
    let journal = Journal { format: 1, records };
    let bytes = serde_json::to_vec(&journal).map_err(|e| e.to_string())?;
    store.write(Slot::Journal, &bytes)?;
    let result = (|| {
        for ((part, data), record) in changes.iter().zip(&journal.records) {
            if hash(&store.read(Slot::Part(*part))?) != record.old {
                return Err("Archivo cambiado durante la instalación".into());
            }
            match data {
                Some(bytes) => store.write(Slot::Part(*part), bytes)?,
                None => store.remove(Slot::Part(*part))?,
            }
        }
        store.remove(Slot::Journal)
    })();
    if let Err(e) = result {
        if !pending(store)? {
            return Err(format!(
                "Estado final incierto; verifique la instalación: {e}"
            ));
        }
        return match recover(store) {
            Ok(()) => Err(format!("Operación revertida: {e}")),
            Err(r) => Err(format!("Error {e}; recuperación pendiente: {r}")),
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashMap, sync::Mutex};
    #[derive(Default)]
    struct Memory {
        files: Mutex<HashMap<String, Vec<u8>>>,
        fail: Mutex<bool>,
    }
    fn key(slot: Slot) -> String {
        format!("{slot:?}")
    }
    impl Store for Memory {
        fn read(&self, s: Slot) -> Result<Option<Vec<u8>>> {
            Ok(self.files.lock().unwrap().get(&key(s)).cloned())
        }
        fn write(&self, s: Slot, d: &[u8]) -> Result<()> {
            if matches!(s, Slot::Part(Part::Launcher)) && *self.fail.lock().unwrap() {
                *self.fail.lock().unwrap() = false;
                return Err("fallo simulado".into());
            }
            self.files.lock().unwrap().insert(key(s), d.to_vec());
            Ok(())
        }
        fn remove(&self, s: Slot) -> Result<()> {
            self.files.lock().unwrap().remove(&key(s));
            Ok(())
        }
    }
    #[test]
    fn failure_restores_previous_files() {
        let s = Memory::default();
        s.write(Slot::Part(Part::Executable), b"old").unwrap();
        let rev = revision(&s).unwrap();
        *s.fail.lock().unwrap() = true;
        assert!(
            execute(
                &s,
                &rev,
                &[
                    (Part::Executable, Some(b"new".to_vec())),
                    (Part::Launcher, Some(b"script".to_vec()))
                ]
            )
            .is_err()
        );
        assert_eq!(
            s.read(Slot::Part(Part::Executable)).unwrap(),
            Some(b"old".to_vec())
        );
        assert!(!pending(&s).unwrap());
    }
    #[test]
    fn interrupted_transaction_recovers_and_refuses_external_edits() {
        let s = Memory::default();
        s.write(Slot::Backup(0), b"old").unwrap();
        let j = Journal {
            format: 1,
            records: vec![Record {
                part: Part::Executable,
                old: Some(digest(b"old")),
                new: Some(digest(b"new")),
            }],
        };
        s.write(Slot::Journal, &serde_json::to_vec(&j).unwrap())
            .unwrap();
        s.write(Slot::Part(Part::Executable), b"foreign").unwrap();
        assert!(recover(&s).is_err());
        s.write(Slot::Part(Part::Executable), b"new").unwrap();
        recover(&s).unwrap();
        assert_eq!(
            s.read(Slot::Part(Part::Executable)).unwrap(),
            Some(b"old".to_vec())
        );
    }
}
