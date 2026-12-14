//! Exercises the backend against the running sound server through `backend::spawn()`.
//!
//! Run with `cargo test -- --ignored`. The only change to the live system is a
//! uniquely named null sink that is always unloaded again.

use std::process::Command as Process;
use std::time::{Duration, Instant};

use crate::domain::model::{Command, Device, Direction, Event, NodeId, Sound};
use crate::domain::volume::Volume;

const TIMEOUT: Duration = Duration::from_secs(5);

fn pactl(args: &[&str]) -> String {
    let output = Process::new("pactl")
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("pactl {args:?}: {e}"));
    assert!(output.status.success(), "pactl {args:?} failed");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// Unloads the null sink and restores the default sink however the test ends.
struct NullSink {
    module: String,
    default_sink: String,
}

impl NullSink {
    fn load(name: &str, default_sink: &str) -> NullSink {
        let module = pactl(&[
            "load-module",
            "module-null-sink",
            &format!("sink_name={name}"),
        ]);
        NullSink {
            module,
            default_sink: default_sink.to_owned(),
        }
    }
}

impl Drop for NullSink {
    fn drop(&mut self) {
        let _ = Process::new("pactl")
            .args(["unload-module", &self.module])
            .status();
        if pactl(&["get-default-sink"]) != self.default_sink {
            let _ = Process::new("pactl")
                .args(["set-default-sink", &self.default_sink])
                .status();
        }
    }
}

fn wait_for<T>(
    events: &async_channel::Receiver<Event>,
    what: &str,
    mut pick: impl FnMut(&Event) -> Option<T>,
) -> T {
    let deadline = Instant::now() + TIMEOUT;
    while Instant::now() < deadline {
        match events.try_recv() {
            Ok(event) => {
                if let Event::StreamChanged(stream) = &event {
                    assert_ne!(stream.app_name, "darkfader", "own meter stream shown");
                }
                if let Some(found) = pick(&event) {
                    return found;
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    panic!("timed out waiting for {what}");
}

fn changed(name: &str) -> impl FnMut(&Event) -> Option<Device> + '_ {
    move |event| match event {
        Event::DeviceChanged(d) if d.name == name && d.id.direction == Direction::Output => {
            Some(d.clone())
        }
        _ => None,
    }
}

#[test]
#[ignore = "needs a running PulseAudio or pipewire-pulse server"]
fn null_sink_follows_volume_and_mute_commands() {
    let default_sink = pactl(&["get-default-sink"]);
    let name = format!("darkfader_test_{}", std::process::id());
    let (backend, events) = crate::backend::spawn();
    wait_for(&events, "Connected", |e| {
        (*e == Event::Connected).then_some(())
    });

    let sink = NullSink::load(&name, &default_sink);
    let device = wait_for(&events, "null sink", changed(&name));

    let quieter = device.volume.with_overall(Volume(0x8000));
    backend.send(Command::SetVolume(
        NodeId::Device(device.id),
        quieter.clone(),
    ));
    wait_for(&events, "volume change", |e| match e {
        Event::DeviceChanged(d) if d.id == device.id && d.volume == quieter => Some(()),
        _ => None,
    });

    backend.send(Command::SetMute(NodeId::Device(device.id), true));
    wait_for(&events, "mute", |e| match e {
        Event::DeviceChanged(d) if d.id == device.id && d.muted => Some(()),
        _ => None,
    });

    wait_for(&events, "a device peak", |e| match e {
        Event::Peak(NodeId::Device(_), level) => Some(*level),
        _ => None,
    });

    drop(sink);
    wait_for(&events, "removal", |e| {
        (*e == Event::DeviceRemoved(device.id)).then_some(())
    });
    assert_eq!(pactl(&["get-default-sink"]), default_sink);
}

/// Plays `sound` on a fresh null sink until its monitor meter hears it.
fn feedback_is_heard(sound: Sound, suffix: &str) {
    const AUDIBLE: f32 = 0.01;
    const RESEND: Duration = Duration::from_millis(300);
    const SETTLE: Duration = Duration::from_millis(500);

    let default_sink = pactl(&["get-default-sink"]);
    let name = format!("darkfader_test_{}_{suffix}", std::process::id());
    let (backend, events) = crate::backend::spawn();
    wait_for(&events, "Connected", |e| {
        (*e == Event::Connected).then_some(())
    });
    let sink = NullSink::load(&name, &default_sink);
    let device = wait_for(&events, "null sink", changed(&name));

    let no_feedback_stream = |event: &Event| {
        if let Event::StreamChanged(stream) = event {
            assert_ne!(stream.device, Some(device.id), "feedback stream shown");
        }
    };
    let deadline = Instant::now() + TIMEOUT;
    let mut next_send = Instant::now();
    let mut heard = None;
    while heard.is_none() && Instant::now() < deadline {
        if Instant::now() >= next_send {
            backend.send(Command::PlayFeedback {
                device: device.id,
                sound: sound.clone(),
            });
            next_send += RESEND;
        }
        match events.try_recv() {
            Ok(event) => {
                no_feedback_stream(&event);
                if let Event::Peak(NodeId::Device(id), level) = event
                    && id == device.id
                    && level > AUDIBLE
                {
                    heard = Some(level);
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    let settle = Instant::now() + SETTLE;
    while Instant::now() < settle {
        match events.try_recv() {
            Ok(event) => no_feedback_stream(&event),
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }

    drop(sink);
    assert_eq!(pactl(&["get-default-sink"]), default_sink);
    let level = heard.unwrap_or_else(|| panic!("{sound:?} was not heard on {name}"));
    eprintln!("{sound:?} peaked at {level:.3} on {name}");
}

#[test]
#[ignore = "needs a running PulseAudio or pipewire-pulse server"]
fn feedback_plays_the_cached_event_sound() {
    feedback_is_heard(Sound::Event("audio-volume-change".into()), "cached");
}

#[test]
#[ignore = "needs a running PulseAudio or pipewire-pulse server"]
fn feedback_falls_back_to_the_builtin_sound_for_unknown_sounds() {
    feedback_is_heard(Sound::Event("darkfader-no-such-sound".into()), "fallback");
}

#[test]
#[ignore = "needs a running PulseAudio or pipewire-pulse server"]
fn feedback_plays_the_builtin_sound() {
    feedback_is_heard(Sound::Builtin, "builtin");
}

#[test]
#[ignore = "needs a running PulseAudio or pipewire-pulse server"]
fn device_meter_falls_silent_after_feedback_ends() {
    const AUDIBLE: f32 = 0.01;
    const SETTLE: Duration = Duration::from_secs(2);

    let default_sink = pactl(&["get-default-sink"]);
    let name = format!("darkfader_test_{}_silence", std::process::id());
    let (backend, events) = crate::backend::spawn();
    wait_for(&events, "Connected", |e| {
        (*e == Event::Connected).then_some(())
    });
    let sink = NullSink::load(&name, &default_sink);
    let device = wait_for(&events, "null sink", changed(&name));

    backend.send(Command::PlayFeedback {
        device: device.id,
        sound: Sound::Builtin,
    });
    let mut last = wait_for(&events, "an audible peak", |e| match e {
        Event::Peak(NodeId::Device(id), level) if *id == device.id && *level > AUDIBLE => {
            Some(*level)
        }
        _ => None,
    });
    let settle = Instant::now() + SETTLE;
    while Instant::now() < settle {
        match events.try_recv() {
            Ok(Event::Peak(NodeId::Device(id), level)) if id == device.id => last = level,
            Ok(_) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }

    drop(sink);
    assert!(
        last < AUDIBLE,
        "meter stuck at {last:.3} after the sound ended"
    );
}
