use std::collections::{HashMap, HashSet};

use crate::profile::{Hand, Profile};
use crate::protocol::KeyEvent;

const MAX_CREDIBLE_HOLD_MS: u32 = 12 * 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub total_presses: u64,
    pub active_positions: Vec<u16>,
    pub left_presses: u64,
    pub right_presses: u64,
    pub unknown_hand_presses: u64,
    pub completed_holds: u64,
    pub total_hold_ms: u64,
    pub ignored_holds: u64,
    pub heatmap: Vec<(u16, u64)>,
}

impl Summary {
    pub fn average_hold_ms(&self) -> Option<u64> {
        (self.completed_holds > 0).then_some(self.total_hold_ms / self.completed_holds)
    }
}

#[derive(Debug, Clone)]
pub struct SummaryAggregator {
    profile: Profile,
    active_down_times: HashMap<u16, u32>,
    active_positions: HashSet<u16>,
    press_counts: HashMap<u16, u64>,
    total_presses: u64,
    left_presses: u64,
    right_presses: u64,
    unknown_hand_presses: u64,
    completed_holds: u64,
    total_hold_ms: u64,
    ignored_holds: u64,
}

impl SummaryAggregator {
    pub fn new(profile: Profile) -> Self {
        Self {
            profile,
            active_down_times: HashMap::new(),
            active_positions: HashSet::new(),
            press_counts: HashMap::new(),
            total_presses: 0,
            left_presses: 0,
            right_presses: 0,
            unknown_hand_presses: 0,
            completed_holds: 0,
            total_hold_ms: 0,
            ignored_holds: 0,
        }
    }

    pub fn ingest(&mut self, event: KeyEvent) {
        if event.pressed {
            self.record_press(event);
        } else {
            self.record_release(event);
        }
    }

    pub fn summary(&self) -> Summary {
        let mut active_positions = self.active_positions.iter().copied().collect::<Vec<_>>();
        active_positions.sort_unstable();

        let mut heatmap = self
            .press_counts
            .iter()
            .map(|(position, count)| (*position, *count))
            .collect::<Vec<_>>();
        heatmap.sort_unstable_by_key(|(position, _)| *position);

        Summary {
            total_presses: self.total_presses,
            active_positions,
            left_presses: self.left_presses,
            right_presses: self.right_presses,
            unknown_hand_presses: self.unknown_hand_presses,
            completed_holds: self.completed_holds,
            total_hold_ms: self.total_hold_ms,
            ignored_holds: self.ignored_holds,
            heatmap,
        }
    }

    fn record_press(&mut self, event: KeyEvent) {
        self.total_presses += 1;
        *self.press_counts.entry(event.position).or_default() += 1;
        self.active_down_times
            .insert(event.position, event.device_time_ms);
        self.active_positions.insert(event.position);

        match self.profile.hand_for_position(event.position) {
            Hand::Left => self.left_presses += 1,
            Hand::Right => self.right_presses += 1,
            Hand::Unknown => self.unknown_hand_presses += 1,
        }
    }

    fn record_release(&mut self, event: KeyEvent) {
        self.active_positions.remove(&event.position);

        let Some(start_ms) = self.active_down_times.remove(&event.position) else {
            return;
        };

        let elapsed_ms = event.device_time_ms.wrapping_sub(start_ms);
        if elapsed_ms > MAX_CREDIBLE_HOLD_MS {
            self.ignored_holds += 1;
            return;
        }

        self.completed_holds += 1;
        self.total_hold_ms += u64::from(elapsed_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::known_profiles;
    use crate::protocol::SourceSide;

    fn event(position: u16, time: u32, pressed: bool) -> KeyEvent {
        KeyEvent {
            sequence: 0,
            header_flags: 0,
            device_time_ms: time,
            position,
            row: None,
            col: None,
            pressed,
            active_layer: None,
            layer_state: None,
            keycode: None,
            source_side: SourceSide::Single,
            event_flags: 0,
        }
    }

    #[test]
    fn summarizes_presses_active_keys_and_holds() {
        let mut aggregator = SummaryAggregator::new(known_profiles::xtips_minix());
        aggregator.ingest(event(0, 100, true));
        aggregator.ingest(event(5, 150, true));
        aggregator.ingest(event(0, 180, false));

        let summary = aggregator.summary();

        assert_eq!(summary.total_presses, 2);
        assert_eq!(summary.left_presses, 1);
        assert_eq!(summary.right_presses, 1);
        assert_eq!(summary.active_positions, vec![5]);
        assert_eq!(summary.completed_holds, 1);
        assert_eq!(summary.total_hold_ms, 80);
        assert_eq!(summary.average_hold_ms(), Some(80));
        assert_eq!(summary.heatmap, vec![(0, 1), (5, 1)]);
    }

    #[test]
    fn handles_u32_timer_wrap() {
        let mut aggregator = SummaryAggregator::new(known_profiles::xtips_minix());
        aggregator.ingest(event(0, u32::MAX - 10, true));
        aggregator.ingest(event(0, 20, false));

        let summary = aggregator.summary();

        assert_eq!(summary.completed_holds, 1);
        assert_eq!(summary.total_hold_ms, 31);
        assert_eq!(summary.ignored_holds, 0);
    }

    #[test]
    fn ignores_implausible_hold_after_restart() {
        let mut aggregator = SummaryAggregator::new(known_profiles::xtips_minix());
        aggregator.ingest(event(0, 10_000, true));
        aggregator.ingest(event(0, 5_000, false));

        let summary = aggregator.summary();

        assert_eq!(summary.completed_holds, 0);
        assert_eq!(summary.total_hold_ms, 0);
        assert_eq!(summary.ignored_holds, 1);
    }
}
