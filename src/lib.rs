pub mod filesystem;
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
