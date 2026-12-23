//! Transaction ordering is independent of the storage backend.
//! A real store must durably journal before changing any installation file.
use crate::contracts::{Component, Result};

pub trait JournalStore {
    fn begin(&mut self, expected_revision: &str) -> Result<()>;
    fn apply(&mut self, component: Component) -> Result<()>;
    fn commit(&mut self) -> Result<()>;
    fn rollback(&mut self) -> Result<()>;
    fn recover(&mut self) -> Result<()>;
}

pub fn execute<S: JournalStore>(store: &mut S, revision: &str, steps: &[Component]) -> Result<()> {
    // begin must reject stale previews and persist recovery information.
    store.begin(revision)?;
    let result = (|| {
        for &step in steps {
            store.apply(step)?;
        }
        store.commit()
    })();
    if let Err(error) = result {
        return match store.rollback() {
            Ok(()) => Err(format!("Instalación revertida: {error}")),
            Err(recovery) => Err(format!(
                "Fallo: {error}. Recuperación pendiente: {recovery}"
            )),
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct MemoryStore {
        events: Vec<&'static str>,
        fail: Option<&'static str>,
        revision: &'static str,
    }
    impl MemoryStore {
        fn event(&mut self, event: &'static str) -> Result<()> {
            self.events.push(event);
            if self.fail == Some(event) {
                Err(event.into())
            } else {
                Ok(())
            }
        }
    }
    impl JournalStore for MemoryStore {
        fn begin(&mut self, revision: &str) -> Result<()> {
            if revision != self.revision {
                return Err("Vista previa obsoleta".into());
            }
            self.event("begin")
        }
        fn apply(&mut self, _: Component) -> Result<()> {
            self.event("apply")
        }
        fn commit(&mut self) -> Result<()> {
            self.event("commit")
        }
        fn rollback(&mut self) -> Result<()> {
            self.event("rollback")
        }
        fn recover(&mut self) -> Result<()> {
            self.event("recover")
        }
    }
    fn store(fail: Option<&'static str>) -> MemoryStore {
        MemoryStore {
            events: vec![],
            fail,
            revision: "r1",
        }
    }
    #[test]
    fn commits_only_after_all_steps() {
        let mut s = store(None);
        execute(&mut s, "r1", &[Component::Executable, Component::Receipt]).unwrap();
        assert_eq!(s.events, ["begin", "apply", "apply", "commit"]);
    }
    #[test]
    fn failed_write_and_commit_roll_back() {
        for fail in ["apply", "commit"] {
            let mut s = store(Some(fail));
            assert!(execute(&mut s, "r1", &[Component::Executable]).is_err());
            assert_eq!(s.events.last(), Some(&"rollback"));
        }
    }
    #[test]
    fn stale_preview_never_starts() {
        let mut s = store(None);
        assert!(execute(&mut s, "r0", &[Component::Executable]).is_err());
        assert!(s.events.is_empty());
    }
    #[test]
    fn failed_begin_never_writes() {
        let mut s = store(Some("begin"));
        assert!(execute(&mut s, "r1", &[Component::Executable]).is_err());
        assert_eq!(s.events, ["begin"]);
    }
}
