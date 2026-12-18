//! Exercises the backend against the running sound server through `backend::spawn()`.
//!
//! Run with `cargo test -- --ignored`, with darkfader closed so it does not hold its own
//! routing against the tests'. The only changes to the live system are uniquely named null
//! sinks, remapped sources and loopbacks that are always unloaded again.

use std::collections::{HashMap, HashSet};
use std::process::Command as Process;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::domain::model::{
    Command, Device, DeviceKind, Direction, Event, NodeId, Sound, StreamKind,
};
use crate::domain::routing::{AuxSend, DeviceName};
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

/// Each backend owns all of darkfader's modules and removes those its routing lacks, so
/// routing tests take turns.
static ROUTING: Mutex<()> = Mutex::new(());

fn take_routing_turn() -> MutexGuard<'static, ()> {
    ROUTING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Unloads every module whose arguments mention `tag`, however the test ends.
struct Unload(String);

impl Drop for Unload {
    fn drop(&mut self) {
        let modules = pactl(&["list", "modules", "short"]);
        for line in modules.lines().filter(|line| line.contains(&self.0)) {
            if let Some(index) = line.split_whitespace().next() {
                let _ = Process::new("pactl")
                    .args(["unload-module", index])
                    .status();
            }
        }
    }
}

#[test]
#[ignore = "needs a running PulseAudio or pipewire-pulse server"]
fn routing_makes_buses_mics_and_sends_and_takes_them_away() {
    let _turn = take_routing_turn();
    // The user's own routing stays wanted, so the test leaves it as it found it.
    let base = crate::routing_store::Store::locate()
        .map(|mut store| store.load())
        .unwrap_or_default();
    let tag = format!("darkfader-test-{}", std::process::id());
    let _unload = Unload(tag.clone());
    let (backend, events) = crate::backend::spawn();
    wait_for(&events, "Connected", |e| {
        (*e == Event::Connected).then_some(())
    });

    let mut routing = base.clone();
    let music = routing.add_bus(&format!("{tag} music"));
    let mix = routing.add_bus(&format!("{tag} mix"));
    routing.set_mic(&mix, true);
    let bus = |id: &str| {
        routing
            .bus(id)
            .cloned()
            .unwrap_or_else(|| panic!("bus {id}"))
    };
    let (music, mix) = (bus(&music), bus(&mix));
    let send = AuxSend::new(DeviceName::output(music.sink()), mix.sink());
    assert!(routing.add_send(send.clone()));
    backend.send(Command::SetRouting(routing));

    let mut devices: HashMap<DeviceName, Device> = HashMap::new();
    let mut sends = Vec::new();
    wait_for(&events, "the routing to settle", |e| match e {
        Event::DeviceChanged(d) => {
            let name = DeviceName {
                direction: d.id.direction,
                name: d.name.clone(),
            };
            devices.insert(name, d.clone());
            None
        }
        Event::StreamChanged(s) => {
            if let StreamKind::Send(send) = &s.kind {
                sends.push((send.clone(), s.device));
            }
            None
        }
        Event::RoutingSettled => Some(()),
        _ => None,
    });
    let device = |name: DeviceName| {
        devices
            .get(&name)
            .cloned()
            .unwrap_or_else(|| panic!("{name:?} missing"))
    };
    let made = [
        device(DeviceName::output(music.sink())),
        device(DeviceName::output(mix.sink())),
        device(DeviceName::input(mix.mic_source())),
    ];
    assert!(
        made.iter().all(|d| d.kind == DeviceKind::Virtual),
        "{made:?}"
    );
    assert_eq!(made[1].description, mix.label);
    assert!(sends.iter().any(|(s, _)| *s == send), "send missing");
    // The server links the send's stream to its output a moment after making it.
    let linked = (send.clone(), Some(made[1].id));
    if !sends.contains(&linked) {
        wait_for(&events, "the send to reach the mix", |e| match e {
            Event::StreamChanged(s) if s.kind == StreamKind::Send(send.clone()) => {
                (s.device == linked.1).then_some(())
            }
            _ => None,
        });
    }

    backend.send(Command::SetRouting(base));
    let mut gone: HashSet<_> = made.iter().map(|d| d.id).collect();
    wait_for(&events, "the buses to go", |e| {
        if let Event::DeviceRemoved(id) = e {
            gone.remove(id);
        }
        gone.is_empty().then_some(())
    });
    let left = pactl(&["list", "modules", "short"]);
    assert!(!left.contains(&tag), "modules left behind:\n{left}");
}

/// A silent playback stream under `app`'s name, stopped however the test ends.
struct Player(std::process::Child);

impl Player {
    fn start(app: &str) -> Player {
        let child = Process::new("pacat")
            .args(["--playback", "--raw", "--volume=0"])
            .arg(format!("--property=application.name={app}"))
            .arg("/dev/zero")
            .spawn()
            .unwrap_or_else(|e| panic!("pacat: {e}"));
        Player(child)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "needs a running PulseAudio or pipewire-pulse server"]
fn app_routed_to_a_new_bus_moves_onto_it() {
    let _turn = take_routing_turn();
    let base = crate::routing_store::Store::locate()
        .map(|mut store| store.load())
        .unwrap_or_default();
    // The server remembers where each app played, so one fixed name keeps one memory.
    const APP: &str = "darkfader-test-player";
    let tag = format!("darkfader-test-{}-route", std::process::id());
    let _unload = Unload(tag.clone());
    let (backend, events) = crate::backend::spawn();
    wait_for(&events, "Connected", |e| {
        (*e == Event::Connected).then_some(())
    });
    let _player = Player::start(APP);
    let stream = wait_for(&events, "the player", |e| match e {
        Event::StreamChanged(s) if s.app_name == APP => Some(s.id),
        _ => None,
    });

    let mut routing = base.clone();
    let id = routing.add_bus(&tag);
    routing.route(APP, Some(&id));
    let sink = routing.bus(&id).map(|b| b.sink()).unwrap_or_default();
    backend.send(Command::SetRouting(routing));
    let bus = wait_for(&events, "the bus", |e| match e {
        Event::DeviceChanged(d) if d.name == sink => Some(d.id),
        _ => None,
    });
    wait_for(&events, "the player on the bus", |e| match e {
        Event::StreamChanged(s) if s.id == stream && s.device == Some(bus) => Some(()),
        _ => None,
    });

    backend.send(Command::SetRouting(base));
    wait_for(&events, "the bus to go", |e| {
        (*e == Event::DeviceRemoved(bus)).then_some(())
    });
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
