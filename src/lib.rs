pub mod filesystem;
#[path = "gui/render.rs"]
pub mod graphics;
pub mod startup_trace;
pub mod storage;

/// Convert a signed SDL axis value into a digital direction with a dead zone.
pub fn digital_axis(value: i16) -> i8 {
    const DEAD_ZONE: i16 = 16_000;
    if value > DEAD_ZONE {
        1
    } else if value < -DEAD_ZONE {
        -1
    } else {
        0
    }
}

/// Scale the diagnostic UI from its 640×360 reference canvas to a window.
pub fn ui_scale(width: u32, height: u32) -> f32 {
    (width as f32 / 640.0).min(height as f32 / 360.0).max(0.5)
}

#[cfg(test)]
mod tests {
    use super::{digital_axis, ui_scale};

    #[test]
    fn digital_axis_ignores_neutral_and_dead_zone() {
        assert_eq!(digital_axis(0), 0);
        assert_eq!(digital_axis(15_999), 0);
        assert_eq!(digital_axis(-16_000), 0);
    }

    #[test]
    fn digital_axis_reports_both_directions() {
        assert_eq!(digital_axis(16_001), 1);
        assert_eq!(digital_axis(20_000), 1);
        assert_eq!(digital_axis(-16_001), -1);
        assert_eq!(digital_axis(-20_000), -1);
    }

    #[test]
    fn ui_scale_tracks_window_size_and_stays_usable() {
        assert_eq!(ui_scale(640, 360), 1.0);
        assert_eq!(ui_scale(1280, 720), 2.0);
        assert_eq!(ui_scale(320, 180), 0.5);
        assert_eq!(ui_scale(160, 90), 0.5);
    }
}
pub mod browser;
pub mod controller;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub mod treemap;

#[cfg(test)]
pub(crate) mod test_support {
    use crate::filesystem::index::{Index, NodeId};
    use crate::storage::{Entry, EntryKind};
    pub fn add(
        index: &mut Index,
        parent: NodeId,
        name: &str,
        kind: EntryKind,
        size: u64,
    ) -> NodeId {
        index.add(
            parent,
            Entry {
                name: name.into(),
                kind,
                logical: Some(size),
                allocated: None,
                identity: None,
                links: None,
                modified_ns: Some(1),
            },
            true,
        )
    }
    pub fn sample() -> Index {
        let mut index = Index::new("root".into());
        let dir = add(&mut index, 0, "Carpeta ñ", EntryKind::Directory, 0);
        add(&mut index, dir, "日本語.rom", EntryKind::File, 60);
        add(&mut index, dir, "vacío", EntryKind::File, 0);
        add(&mut index, 0, "suelto.rom", EntryKind::File, 40);
        index.nodes[dir as usize].logical = 60;
        index.nodes[0].logical = 100;
        index
    }
}
