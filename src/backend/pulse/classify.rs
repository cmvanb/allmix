//! Rules that decide how server objects appear in the mixer.

use libpulse_binding::proplist::Proplist;
use libpulse_binding::proplist::properties::{
    APPLICATION_ICON_NAME, APPLICATION_ID, APPLICATION_NAME, MEDIA_ICON_NAME, MEDIA_NAME,
};

use super::session::APP_ID;
use crate::domain::model::{DeviceKind, StreamKind};
use crate::domain::routing::AuxSend;

pub fn device_kind(monitor_of_sink: Option<u32>, hardware: bool) -> DeviceKind {
    if monitor_of_sink.is_some() {
        DeviceKind::Monitor
    } else if hardware {
        DeviceKind::Hardware
    } else {
        DeviceKind::Virtual
    }
}

pub fn stream_kind(client: Option<u32>, send: Option<AuxSend>) -> StreamKind {
    match (send, client) {
        (Some(send), _) => StreamKind::Send(send),
        (None, Some(_)) => StreamKind::Application,
        (None, None) => StreamKind::Virtual,
    }
}

/// Streams opened by volume controls, such as peak meters, which no mixer shows.
pub fn is_mixer_stream(props: &Proplist) -> bool {
    const MIXERS: [&str; 4] = [
        APP_ID,
        "org.PulseAudio.pavucontrol",
        "org.gnome.VolumeControl",
        "org.kde.kmixd",
    ];
    props
        .get_str(APPLICATION_ID)
        .is_some_and(|id| MIXERS.contains(&id.as_str()))
}

/// pipewire-pulse gives sample playback the cached sample's properties, so a
/// feedback sound is recognizable only by the client that requested it.
pub fn is_own_stream(client: Option<u32>, own_client: Option<u32>) -> bool {
    client.is_some() && client == own_client
}

#[derive(Debug, PartialEq, Eq)]
pub struct StreamLabels {
    pub app_name: String,
    pub title: String,
    pub icon_name: Option<String>,
}

pub fn stream_labels(name: Option<&str>, props: &Proplist) -> StreamLabels {
    let or_name = |value: Option<String>| {
        value
            .or_else(|| name.map(str::to_owned))
            .unwrap_or_default()
    };
    StreamLabels {
        app_name: or_name(props.get_str(APPLICATION_NAME)),
        title: or_name(props.get_str(MEDIA_NAME)),
        icon_name: props
            .get_str(APPLICATION_ICON_NAME)
            .or_else(|| props.get_str(MEDIA_ICON_NAME)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(pairs: &[(&str, &str)]) -> Proplist {
        let mut props = Proplist::new().unwrap_or_else(|| panic!("proplist allocation"));
        for (key, value) in pairs {
            let _ = props.set_str(key, value);
        }
        props
    }

    #[test]
    fn monitor_of_a_hardware_sink_is_a_monitor() {
        assert_eq!(device_kind(Some(4), true), DeviceKind::Monitor);
    }

    #[test]
    fn hardware_device_is_hardware() {
        assert_eq!(device_kind(None, true), DeviceKind::Hardware);
    }

    #[test]
    fn device_without_hardware_flag_is_virtual() {
        assert_eq!(device_kind(None, false), DeviceKind::Virtual);
    }

    #[test]
    fn stream_without_client_is_virtual() {
        assert_eq!(stream_kind(None, None), StreamKind::Virtual);
    }

    #[test]
    fn stream_carrying_a_send_is_a_send() {
        let send = AuxSend::new(crate::domain::routing::DeviceName::input("mic"), "headset");
        assert_eq!(
            stream_kind(None, Some(send.clone())),
            StreamKind::Send(send)
        );
    }

    #[test]
    fn streams_of_volume_controls_are_hidden() {
        for id in [
            "darkfader",
            "org.PulseAudio.pavucontrol",
            "org.gnome.VolumeControl",
            "org.kde.kmixd",
        ] {
            assert!(is_mixer_stream(&props(&[(APPLICATION_ID, id)])), "{id}");
        }
    }

    #[test]
    fn streams_of_our_own_connection_are_hidden() {
        assert!(is_own_stream(Some(7), Some(7)));
        assert!(!is_own_stream(Some(8), Some(7)));
    }

    #[test]
    fn clientless_streams_are_not_ours() {
        assert!(!is_own_stream(None, None));
        assert!(!is_own_stream(None, Some(7)));
    }

    #[test]
    fn application_streams_are_shown() {
        assert!(!is_mixer_stream(&props(&[(
            APPLICATION_ID,
            "org.mozilla.firefox"
        )])));
        assert!(!is_mixer_stream(&props(&[])));
    }

    #[test]
    fn stream_is_labelled_by_application_and_media() {
        let props = props(&[
            (APPLICATION_NAME, "Firefox"),
            (MEDIA_NAME, "Video"),
            (APPLICATION_ICON_NAME, "firefox"),
            (MEDIA_ICON_NAME, "video"),
        ]);
        assert_eq!(
            stream_labels(Some("AudioStream"), &props),
            StreamLabels {
                app_name: "Firefox".into(),
                title: "Video".into(),
                icon_name: Some("firefox".into()),
            }
        );
    }

    #[test]
    fn unlabelled_stream_falls_back_to_its_name_and_media_icon() {
        let props = props(&[(MEDIA_ICON_NAME, "audio-card")]);
        assert_eq!(
            stream_labels(Some("loopback"), &props),
            StreamLabels {
                app_name: "loopback".into(),
                title: "loopback".into(),
                icon_name: Some("audio-card".into()),
            }
        );
    }
}
