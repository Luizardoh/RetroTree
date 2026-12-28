//! Digital navigation derived from D-Pad and left-stick input.
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Default)]
struct Device {
    sources: [u8; 4],
    x: i16,
    y: i16,
    stick: Option<Direction>,
    repeat_at: Option<Instant>,
}

#[derive(Default)]
pub struct NavigationEdges(HashMap<u32, Device>);

fn slot(direction: Direction) -> usize {
    match direction {
        Direction::Up => 0,
        Direction::Down => 1,
        Direction::Left => 2,
        Direction::Right => 3,
    }
}

fn trace(id: u32, source: &str, direction: Direction, down: bool) {
    if std::env::var_os("RETROTREE_INPUT_TRACE").is_some() {
        eprintln!(
            "RETROTREE_INPUT_TRACE device={id} source={source} direction={direction:?} down={down}"
        );
    }
}

impl NavigationEdges {
    fn source(
        &mut self,
        id: u32,
        direction: Direction,
        source: u8,
        down: bool,
    ) -> Option<Direction> {
        let device = self.0.entry(id).or_default();
        let index = slot(direction);
        let was_down = device.sources[index] != 0;
        if down {
            device.sources[index] |= source;
        } else {
            device.sources[index] &= !source;
        }
        let is_down = device.sources[index] != 0;
        if !was_down && is_down {
            device.repeat_at = Some(Instant::now() + Duration::from_millis(350));
            trace(
                id,
                if source == 1 { "dpad" } else { "left_stick" },
                direction,
                true,
            );
            Some(direction)
        } else {
            if was_down && !is_down {
                device.repeat_at = None;
                trace(
                    id,
                    if source == 1 { "dpad" } else { "left_stick" },
                    direction,
                    false,
                );
            }
            None
        }
    }

    pub fn dpad(&mut self, id: u32, direction: Direction, down: bool) -> Option<Direction> {
        self.source(id, direction, 1, down)
    }

    pub fn axis(&mut self, id: u32, horizontal: bool, value: i16) -> Option<Direction> {
        let device = self.0.entry(id).or_default();
        if horizontal {
            device.x = value;
        } else {
            device.y = value;
        }
        let previous = device.stick;
        let magnitude = |d: Direction, x: i16, y: i16| -> i32 {
            match d {
                Direction::Left | Direction::Right => i32::from(x).abs(),
                Direction::Up | Direction::Down => i32::from(y).abs(),
            }
        };
        let signed = |d: Direction, x: i16, y: i16| -> i16 {
            match d {
                Direction::Left | Direction::Right => x,
                Direction::Up | Direction::Down => y,
            }
        };
        let keep = previous.filter(|d| {
            magnitude(*d, device.x, device.y) > 9_830
                && match d {
                    Direction::Left => signed(*d, device.x, device.y) < 0,
                    Direction::Right => signed(*d, device.x, device.y) > 0,
                    Direction::Up => signed(*d, device.x, device.y) < 0,
                    Direction::Down => signed(*d, device.x, device.y) > 0,
                }
        });
        let selected = keep.or_else(|| {
            let x = i32::from(device.x).abs();
            let y = i32::from(device.y).abs();
            if x.max(y) < 16_384 {
                None
            } else if x >= y {
                Some(if device.x < 0 {
                    Direction::Left
                } else {
                    Direction::Right
                })
            } else {
                Some(if device.y < 0 {
                    Direction::Up
                } else {
                    Direction::Down
                })
            }
        });
        device.stick = selected;
        if previous != selected && std::env::var_os("RETROTREE_INPUT_TRACE").is_some() {
            eprintln!(
                "RETROTREE_INPUT_TRACE device={id} source=axis_transition x={} y={} from={previous:?} to={selected:?}",
                device.x, device.y
            );
        }
        let released = previous
            .filter(|old| Some(*old) != selected)
            .and_then(|old| self.source(id, old, 2, false));
        let pressed = selected
            .filter(|new| Some(*new) != previous)
            .and_then(|new| self.source(id, new, 2, true));
        pressed.or(released)
    }

    pub fn repeats(&mut self, now: Instant) -> Vec<(u32, Direction)> {
        let mut result = Vec::new();
        for (&id, device) in &mut self.0 {
            let Some(at) = device.repeat_at else { continue };
            if now < at {
                continue;
            }
            if let Some((index, _)) = device
                .sources
                .iter()
                .enumerate()
                .find(|(_, bits)| **bits != 0)
            {
                let direction = [
                    Direction::Up,
                    Direction::Down,
                    Direction::Left,
                    Direction::Right,
                ][index];
                if std::env::var_os("RETROTREE_INPUT_TRACE").is_some() {
                    eprintln!(
                        "RETROTREE_INPUT_TRACE device={id} source=repeat direction={direction:?}"
                    );
                }
                result.push((id, direction));
                device.repeat_at = Some(now + Duration::from_millis(120));
            }
        }
        result
    }

    pub fn remove(&mut self, id: u32) {
        self.0.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hysteresis_dominance_and_sources_are_deduplicated() {
        let mut n = NavigationEdges::default();
        assert_eq!(n.axis(1, true, 16_000), None);
        assert_eq!(n.axis(1, true, 16_384), Some(Direction::Right));
        assert_eq!(n.dpad(1, Direction::Right, true), None);
        assert_eq!(n.axis(1, false, -32_000), None);
        assert_eq!(n.axis(1, true, 9_000), Some(Direction::Up));
        assert_eq!(n.dpad(1, Direction::Right, false), None);
        assert_eq!(n.axis(1, false, 0), None);
    }
}
