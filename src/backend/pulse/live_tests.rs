//! Exercises the backend against the running sound server through `backend::spawn()`.
//!
//! Run with `cargo test -- --ignored`. The only change to the live system is a
//! uniquely named null sink that is always unloaded again.

use std::process::Command as Process;
use std::time::{Duration, Instant};

use crate::domain::model::{Command, Device, Direction, Event, NodeId};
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
                    assert_ne!(stream.app_name, "allmix", "own meter stream shown");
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
    let name = format!("allmix_test_{}", std::process::id());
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
