//! Peak meter ballistics: a meter rises to each peak at once and falls back at a steady rate.

use std::collections::HashMap;
use std::time::Duration;

use crate::domain::model::NodeId;
use crate::ui::scale::METER_FLOOR_DB;

/// Ten times the fall-back rate of an IEC 60268-10 Type I peak programme meter (20 dB in 1.7 s).
const FALL_DB_PER_SECOND: f32 = 200.0 / 1.7;

/// The linear levels the meters show, per node.
#[derive(Debug, Default)]
pub struct Ballistics {
    shown: HashMap<NodeId, f32>,
}

impl Ballistics {
    /// Falls back over `dt`, then rises to the latest `peaks` and to every peak in `hits` since
    /// the last step; returns whether any meter is still falling.
    pub fn step(
        &mut self,
        peaks: &HashMap<NodeId, f32>,
        hits: &[(NodeId, f32)],
        dt: Duration,
    ) -> bool {
        let fall = 10f32.powf(-FALL_DB_PER_SECOND * dt.as_secs_f32() / 20.0);
        let floor = 10f32.powf(METER_FLOOR_DB / 20.0);
        self.shown.retain(|node, _| peaks.contains_key(node));
        for (&node, &peak) in peaks {
            let shown = self.shown.entry(node).or_default();
            *shown = peak.max(*shown * fall);
        }
        for (node, hit) in hits {
            if let Some(shown) = self.shown.get_mut(node) {
                *shown = shown.max(*hit);
            }
        }
        for shown in self.shown.values_mut() {
            if *shown < floor {
                *shown = 0.0;
            }
        }
        self.shown.iter().any(|(node, shown)| *shown > peaks[node])
    }

    pub fn level(&self, node: NodeId) -> f32 {
        self.shown.get(&node).copied().unwrap_or(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::{DeviceId, Direction};

    const NODE: NodeId = NodeId::Device(DeviceId {
        direction: Direction::Output,
        index: 1,
    });

    fn db(level: f32) -> f32 {
        20.0 * level.log10()
    }

    fn peaks(level: f32) -> HashMap<NodeId, f32> {
        HashMap::from([(NODE, level)])
    }

    #[test]
    fn rise_is_immediate() {
        let mut meters = Ballistics::default();
        meters.step(&peaks(0.0), &[], Duration::ZERO);
        assert!(!meters.step(&peaks(0.5), &[], Duration::from_millis(1)));
        assert_eq!(meters.level(NODE), 0.5);
    }

    #[test]
    fn falls_at_a_steady_rate() {
        let mut meters = Ballistics::default();
        meters.step(&peaks(1.0), &[], Duration::ZERO);
        for _ in 0..10 {
            assert!(meters.step(&peaks(0.0), &[], Duration::from_millis(17)));
        }
        let expected = -FALL_DB_PER_SECOND * 0.17;
        assert!((db(meters.level(NODE)) - expected).abs() < 0.01);
    }

    #[test]
    fn falls_no_lower_than_the_current_peak() {
        let mut meters = Ballistics::default();
        meters.step(&peaks(1.0), &[], Duration::ZERO);
        assert!(!meters.step(&peaks(0.5), &[], Duration::from_secs(1)));
        assert_eq!(meters.level(NODE), 0.5);
    }

    #[test]
    fn settles_at_silence_below_the_ladder() {
        let mut meters = Ballistics::default();
        meters.step(&peaks(1.0), &[], Duration::ZERO);
        assert!(!meters.step(&peaks(0.0), &[], Duration::from_secs(6)));
        assert_eq!(meters.level(NODE), 0.0);
    }

    #[test]
    fn removed_node_shows_nothing() {
        let mut meters = Ballistics::default();
        meters.step(&peaks(1.0), &[], Duration::ZERO);
        assert!(!meters.step(&HashMap::new(), &[], Duration::ZERO));
        assert_eq!(meters.level(NODE), 0.0);
    }
}
