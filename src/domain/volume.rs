//! PulseAudio volume semantics: raw volumes are cubic, 0x10000 is unity gain.

/// A raw PulseAudio volume (`pa_volume_t`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Volume(pub u32);

impl Volume {
    pub const MUTED: Volume = Volume(0);
    pub const NORM: Volume = Volume(0x10000);
    /// `PA_VOLUME_UI_MAX`, +11 dB: the top of every fader, as in pavucontrol.
    pub const UI_MAX: Volume = Volume(99957);

    pub fn from_db(db: f64) -> Volume {
        let linear = 10f64.powf(db / 20.0);
        Volume((linear.cbrt() * Self::NORM.0 as f64).round() as u32)
    }

    /// Gain in decibels, or `None` for silence.
    pub fn to_db(self) -> Option<f64> {
        if self == Self::MUTED {
            return None;
        }
        let ratio = self.0 as f64 / Self::NORM.0 as f64;
        Some(20.0 * ratio.powi(3).log10())
    }

    pub fn from_percent(percent: f64) -> Volume {
        Volume((percent / 100.0 * Self::NORM.0 as f64).round().max(0.0) as u32)
    }

    pub fn percent(self) -> f64 {
        self.0 as f64 / Self::NORM.0 as f64 * 100.0
    }

    /// Fader travel is linear in raw volume, which is already perceptually cubic.
    pub fn from_fader(position: f32) -> Volume {
        let position = position.clamp(0.0, 1.0) as f64;
        Volume((position * Self::UI_MAX.0 as f64).round() as u32)
    }

    pub fn fader_position(self) -> f32 {
        (self.0 as f64 / Self::UI_MAX.0 as f64).min(1.0) as f32
    }
}

/// Speaker position of one channel; only the side matters to the mixer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Channel {
    Mono,
    FrontLeft,
    FrontRight,
    FrontCenter,
    RearLeft,
    RearRight,
    RearCenter,
    SideLeft,
    SideRight,
    Lfe,
    Other,
}

impl Channel {
    fn is_left(self) -> bool {
        matches!(
            self,
            Channel::FrontLeft | Channel::RearLeft | Channel::SideLeft
        )
    }

    fn is_right(self) -> bool {
        matches!(
            self,
            Channel::FrontRight | Channel::RearRight | Channel::SideRight
        )
    }
}

/// Per-channel volumes in the stream's channel-map order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChannelVolumes {
    channels: Vec<(Channel, Volume)>,
}

impl ChannelVolumes {
    pub fn new(channels: Vec<(Channel, Volume)>) -> Self {
        Self { channels }
    }

    pub fn channels(&self) -> &[(Channel, Volume)] {
        &self.channels
    }

    /// The fader shows the loudest channel, like `pa_cvolume_max`.
    pub fn overall(&self) -> Volume {
        self.channels
            .iter()
            .map(|&(_, v)| v)
            .max()
            .unwrap_or_default()
    }

    /// Moves the fader while keeping per-channel offsets, like `pa_cvolume_scale`.
    pub fn with_overall(&self, target: Volume) -> Self {
        let max = self.overall().0 as u64;
        let channels = self
            .channels
            .iter()
            .map(|&(c, v)| {
                let scaled = if max == 0 {
                    target.0
                } else {
                    (v.0 as u64 * target.0 as u64 / max) as u32
                };
                (c, Volume(scaled))
            })
            .collect();
        Self { channels }
    }

    pub fn has_balance(&self) -> bool {
        let (left, right) = self.side_averages();
        left.is_some() && right.is_some()
    }

    /// -1.0 is hard left, 1.0 hard right, like `pa_cvolume_get_balance`.
    pub fn balance(&self) -> f32 {
        let (Some(left), Some(right)) = self.side_averages() else {
            return 0.0;
        };
        if left == right {
            0.0
        } else if left > right {
            (right / left) as f32 - 1.0
        } else {
            1.0 - (left / right) as f32
        }
    }

    /// Attenuates the side opposite to the lean, like `pa_cvolume_set_balance`.
    pub fn with_balance(&self, balance: f32) -> Self {
        let (Some(left), Some(right)) = self.side_averages() else {
            return self.clone();
        };
        let balance = balance.clamp(-1.0, 1.0) as f64;
        let max = left.max(right);
        let (new_left, new_right) = if balance <= 0.0 {
            (max, (1.0 + balance) * max)
        } else {
            ((1.0 - balance) * max, max)
        };
        let rescale = |v: Volume, old: f64, new: f64| {
            if old == 0.0 {
                Volume(new.round() as u32)
            } else {
                Volume((v.0 as f64 * new / old).round() as u32)
            }
        };
        let channels = self
            .channels
            .iter()
            .map(|&(c, v)| {
                let v = if c.is_left() {
                    rescale(v, left, new_left)
                } else if c.is_right() {
                    rescale(v, right, new_right)
                } else {
                    v
                };
                (c, v)
            })
            .collect();
        Self { channels }
    }

    fn side_averages(&self) -> (Option<f64>, Option<f64>) {
        let average = |side: fn(Channel) -> bool| {
            let values: Vec<f64> = self
                .channels
                .iter()
                .filter(|(c, _)| side(*c))
                .map(|(_, v)| v.0 as f64)
                .collect();
            (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
        };
        (average(Channel::is_left), average(Channel::is_right))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn norm_volume_is_unity_gain() {
        assert_eq!(Volume::NORM.to_db(), Some(0.0));
    }

    #[test]
    fn muted_volume_is_negative_infinity() {
        assert_eq!(Volume::MUTED.to_db(), None);
    }

    #[test]
    fn db_round_trips_through_cubic_mapping() {
        let db = Volume::from_db(-13.4).to_db().unwrap_or(f64::NAN);
        assert!((db - -13.4).abs() < 0.01, "got {db}");
    }

    #[test]
    fn pavucontrol_sixty_percent_matches_its_db_readout() {
        let db = Volume::from_percent(60.0).to_db().unwrap_or(f64::NAN);
        assert!((db - -13.31).abs() < 0.05, "got {db}");
    }

    #[test]
    fn fader_top_is_ui_max() {
        assert_eq!(Volume::from_fader(1.0), Volume::UI_MAX);
    }

    #[test]
    fn fader_clamps_outside_travel() {
        assert_eq!(Volume::from_fader(1.7), Volume::UI_MAX);
        assert_eq!(Volume::from_fader(-0.2), Volume::MUTED);
    }

    #[test]
    fn fader_position_round_trips() {
        let v = Volume::from_percent(68.0);
        assert_eq!(Volume::from_fader(v.fader_position()), v);
    }

    #[test]
    fn ui_max_is_plus_eleven_db() {
        let db = Volume::UI_MAX.to_db().unwrap_or(f64::NAN);
        assert!((db - 11.0).abs() < 0.01, "got {db}");
    }

    fn stereo(l: u32, r: u32) -> ChannelVolumes {
        ChannelVolumes::new(vec![
            (Channel::FrontLeft, Volume(l)),
            (Channel::FrontRight, Volume(r)),
        ])
    }

    #[test]
    fn overall_is_loudest_channel() {
        assert_eq!(stereo(1000, 3000).overall(), Volume(3000));
    }

    #[test]
    fn scaling_overall_keeps_channel_ratio() {
        let v = stereo(1000, 2000).with_overall(Volume(4000));
        assert_eq!(v, stereo(2000, 4000));
    }

    #[test]
    fn scaling_silent_channels_sets_all_to_target() {
        let v = stereo(0, 0).with_overall(Volume(5000));
        assert_eq!(v, stereo(5000, 5000));
    }

    #[test]
    fn equal_channels_are_centered() {
        assert_eq!(stereo(4000, 4000).balance(), 0.0);
    }

    #[test]
    fn quieter_right_leans_left() {
        assert_eq!(stereo(4000, 1000).balance(), -0.75);
    }

    #[test]
    fn quieter_left_leans_right() {
        assert_eq!(stereo(1000, 4000).balance(), 0.75);
    }

    #[test]
    fn setting_balance_attenuates_the_opposite_side() {
        assert_eq!(stereo(4000, 4000).with_balance(-0.5), stereo(4000, 2000));
        assert_eq!(stereo(4000, 4000).with_balance(0.5), stereo(2000, 4000));
    }

    #[test]
    fn setting_balance_preserves_overall() {
        let v = stereo(1000, 4000).with_balance(-0.25);
        assert_eq!(v.overall(), Volume(4000));
    }

    #[test]
    fn mono_has_no_balance() {
        let mono = ChannelVolumes::new(vec![(Channel::Mono, Volume(4000))]);
        assert!(!mono.has_balance());
        assert_eq!(mono.with_balance(-1.0), mono);
    }
}
