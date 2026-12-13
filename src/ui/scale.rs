//! Where marks and lit segments go on faders and meters.

use crate::domain::volume::Volume;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tick {
    pub label: &'static str,
    /// Fader travel from 0.0 (bottom) to 1.0 (top).
    pub position: f32,
    pub unity: bool,
}

/// Fader scale marks, top to bottom.
pub fn fader_ticks() -> Vec<Tick> {
    const MARKS: [(&str, f64); 9] = [
        ("+10", 10.0),
        ("+6", 6.0),
        ("0", 0.0),
        ("-6", -6.0),
        ("-12", -12.0),
        ("-20", -20.0),
        ("-30", -30.0),
        ("-40", -40.0),
        ("-60", -60.0),
    ];
    MARKS
        .iter()
        .map(|&(label, db)| Tick {
            label,
            position: Volume::from_db(db).fader_position(),
            unity: db == 0.0,
        })
        .chain([Tick {
            label: "-∞",
            position: Volume::MUTED.fader_position(),
            unity: false,
        }])
        .collect()
}

/// Marks that fit a fader of `travel` pixels without labels closer than `min_gap` pixels.
/// Unity and silence always stay; other marks yield to them, then to marks above.
pub fn legible_ticks(travel: f32, min_gap: f32) -> Vec<Tick> {
    let all = fader_ticks();
    let pinned = |t: &Tick| t.unity || t.position == 0.0;
    let mut kept: Vec<Tick> = all.iter().copied().filter(pinned).collect();
    for tick in all.iter().filter(|t| !pinned(t)) {
        if kept
            .iter()
            .all(|k| (k.position - tick.position).abs() * travel >= min_gap)
        {
            kept.push(*tick);
        }
    }
    kept.sort_by(|a, b| b.position.total_cmp(&a.position));
    kept
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Safe,
    Hot,
    Clip,
}

/// The meter ladder spans this many dBFS below full scale.
pub const METER_FLOOR_DB: f32 = -60.0;

/// How many segments, counted from the bottom, a linear peak lights.
pub fn lit_segments(peak: f32, segments: usize) -> usize {
    if peak <= 0.0 {
        return 0;
    }
    let dbfs = 20.0 * peak.log10();
    let fraction = (1.0 - dbfs / METER_FLOOR_DB).clamp(0.0, 1.0);
    (fraction * segments as f32).round() as usize
}

/// Color zone of a segment, counted from the bottom.
pub fn zone(segment: usize, segments: usize) -> Zone {
    let step = -METER_FLOOR_DB / segments as f32;
    let lower_db = METER_FLOOR_DB + segment as f32 * step;
    if lower_db >= -3.0 {
        Zone::Clip
    } else if lower_db >= -18.0 {
        Zone::Hot
    } else {
        Zone::Safe
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tick(label: &str) -> Option<Tick> {
        fader_ticks().into_iter().find(|t| t.label == label)
    }

    #[test]
    fn scale_shows_console_marks_top_to_bottom() {
        let labels: Vec<_> = fader_ticks().iter().map(|t| t.label).collect();
        assert_eq!(
            labels,
            [
                "+10", "+6", "0", "-6", "-12", "-20", "-30", "-40", "-60", "-∞"
            ]
        );
    }

    #[test]
    fn unity_mark_sits_where_the_fader_gives_zero_db() {
        let unity = tick("0");
        assert_eq!(
            unity.map(|t| t.position),
            Some(Volume::NORM.fader_position())
        );
        assert_eq!(unity.map(|t| t.unity), Some(true));
        assert_eq!(fader_ticks().iter().filter(|t| t.unity).count(), 1);
    }

    #[test]
    fn silence_mark_is_at_the_bottom() {
        assert_eq!(tick("-∞").map(|t| t.position), Some(0.0));
    }

    #[test]
    fn marks_descend_monotonically() {
        let ticks = fader_ticks();
        assert!(ticks.windows(2).all(|w| w[0].position > w[1].position));
    }

    #[test]
    fn tall_fader_shows_every_mark() {
        assert_eq!(legible_ticks(600.0, 10.0), fader_ticks());
    }

    #[test]
    fn short_fader_drops_crowded_marks_but_keeps_unity_and_silence() {
        let travel = 140.0;
        let gap = 10.0;
        let ticks = legible_ticks(travel, gap);
        assert!(ticks.len() < fader_ticks().len());
        assert!(ticks.iter().any(|t| t.unity));
        assert!(ticks.iter().any(|t| t.label == "-∞"));
        assert!(
            ticks
                .windows(2)
                .all(|w| (w[0].position - w[1].position) * travel >= gap)
        );
    }

    #[test]
    fn silence_lights_nothing() {
        assert_eq!(lit_segments(0.0, 24), 0);
    }

    #[test]
    fn full_scale_lights_everything() {
        assert_eq!(lit_segments(1.0, 24), 24);
        assert_eq!(lit_segments(1.5, 24), 24);
    }

    #[test]
    fn half_way_in_db_lights_half_the_ladder() {
        let minus_30_dbfs = 10f32.powf(-30.0 / 20.0);
        assert_eq!(lit_segments(minus_30_dbfs, 24), 12);
    }

    #[test]
    fn below_floor_lights_nothing() {
        let minus_70_dbfs = 10f32.powf(-70.0 / 20.0);
        assert_eq!(lit_segments(minus_70_dbfs, 24), 0);
    }

    #[test]
    fn ladder_runs_safe_then_hot_then_clip() {
        let zones: Vec<_> = (0..24).map(|s| zone(s, 24)).collect();
        assert_eq!(zones.first(), Some(&Zone::Safe));
        assert_eq!(zones.last(), Some(&Zone::Clip));
        assert!(zones.contains(&Zone::Hot));
        assert!(zones.windows(2).all(|w| w[0] as u8 <= w[1] as u8));
    }

    #[test]
    fn hot_zone_starts_at_minus_eighteen_dbfs() {
        // Segment 17 of 24 covers -17.5..-15 dBFS; segment 16 covers -20..-17.5.
        assert_eq!(zone(16, 24), Zone::Safe);
        assert_eq!(zone(17, 24), Zone::Hot);
    }
}
