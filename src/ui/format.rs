//! Text shown on readouts, scales and labels.

use crate::domain::volume::Volume;

/// One decimal, explicit sign above unity, "-∞" for silence.
pub fn db(volume: Volume) -> String {
    let Some(db) = volume.to_db() else {
        return "-∞".into();
    };
    let tenths = (db * 10.0).round();
    if tenths > 0.0 {
        format!("+{:.1}", tenths / 10.0)
    } else if tenths == 0.0 {
        "0.0".into()
    } else {
        format!("{:.1}", tenths / 10.0)
    }
}

pub fn percent(volume: Volume) -> String {
    format!("{:.0}%", volume.percent())
}

/// Drops the channel-layout boilerplate that every ALSA description repeats.
pub fn short_name(description: &str) -> String {
    const LAYOUTS: [&str; 4] = ["Stereo", "Mono", "Surround", "Multichannel"];
    const KINDS: [&str; 2] = ["Analog", "Digital"];
    let words: Vec<&str> = description.split_whitespace().collect();
    let mut kept = Vec::with_capacity(words.len());
    let mut skip_channels = false;
    for (i, word) in words.iter().enumerate() {
        let next = words.get(i + 1).copied().unwrap_or_default();
        let is_channel_count =
            skip_channels && word.chars().all(|c| c.is_ascii_digit() || c == '.');
        skip_channels = *word == "Surround";
        let connector = word.starts_with('(') && word.ends_with(')');
        let layout_kind = KINDS.contains(word) && LAYOUTS.contains(&next);
        if !(connector || layout_kind || is_channel_count || LAYOUTS.contains(word)) {
            kept.push(*word);
        }
    }
    if kept.is_empty() {
        description.into()
    } else {
        kept.join(" ")
    }
}

/// Lean as a console pan readout: "C" when centered, else side and percent.
pub fn balance(balance: f32) -> String {
    let percent = (balance.clamp(-1.0, 1.0) * 100.0).round() as i32;
    match percent {
        0 => "C".into(),
        p if p < 0 => format!("L{}", -p),
        p => format!("R{p}"),
    }
}

pub fn latency_ms(offset_us: i64) -> String {
    let ms = offset_us as f64 / 1000.0;
    if offset_us % 1000 == 0 {
        format!("{ms:.0} ms")
    } else {
        format!("{ms:.1} ms")
    }
}

/// Shown in place of the balance knob when channels have no left/right pair.
pub fn channel_layout(channels: usize) -> String {
    match channels {
        1 => "MONO".into(),
        n => format!("{n} CH"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_channel_reads_mono() {
        assert_eq!(channel_layout(1), "MONO");
    }

    #[test]
    fn unpositioned_channels_read_their_count() {
        assert_eq!(channel_layout(2), "2 CH");
    }

    #[test]
    fn unity_reads_zero() {
        assert_eq!(db(Volume::NORM), "0.0");
    }

    #[test]
    fn attenuation_reads_negative_with_one_decimal() {
        assert_eq!(db(Volume::from_db(-13.4)), "-13.4");
    }

    #[test]
    fn gain_reads_with_plus_sign() {
        assert_eq!(db(Volume::from_db(6.0)), "+6.0");
    }

    #[test]
    fn silence_reads_negative_infinity() {
        assert_eq!(db(Volume::MUTED), "-∞");
    }

    #[test]
    fn tiny_attenuation_never_reads_negative_zero() {
        assert_eq!(db(Volume(Volume::NORM.0 - 1)), "0.0");
    }

    #[test]
    fn percent_rounds_to_whole_numbers() {
        assert_eq!(percent(Volume::from_percent(68.0)), "68%");
        assert_eq!(percent(Volume::UI_MAX), "153%");
    }

    #[test]
    fn short_name_drops_channel_layout() {
        assert_eq!(
            short_name("HyperX Cloud III Wireless Analog Stereo"),
            "HyperX Cloud III Wireless"
        );
        assert_eq!(
            short_name("HyperX Cloud III Wireless Mono"),
            "HyperX Cloud III Wireless"
        );
    }

    #[test]
    fn short_name_keeps_monitor_model_but_drops_connector() {
        assert_eq!(
            short_name("Navi 31 HDMI/DP Audio Digital Stereo (HDMI) [PL2790QS]"),
            "Navi 31 HDMI/DP Audio [PL2790QS]"
        );
    }

    #[test]
    fn short_name_keeps_descriptions_without_boilerplate() {
        assert_eq!(short_name("USB Audio Speakers"), "USB Audio Speakers");
    }

    #[test]
    fn centered_balance_reads_c() {
        assert_eq!(balance(0.0), "C");
        assert_eq!(balance(0.004), "C");
    }

    #[test]
    fn balance_reads_side_and_percent() {
        assert_eq!(balance(-0.4), "L40");
        assert_eq!(balance(0.25), "R25");
        assert_eq!(balance(1.0), "R100");
    }

    #[test]
    fn latency_reads_in_milliseconds() {
        assert_eq!(latency_ms(12_000), "12 ms");
        assert_eq!(latency_ms(-2_500), "-2.5 ms");
        assert_eq!(latency_ms(0), "0 ms");
    }
}
