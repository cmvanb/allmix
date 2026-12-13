//! Sources of mixer events. The UI depends only on `Backend` and the event receiver.

pub mod demo;
mod pulse;

use crate::domain::model::{Command, Event};

/// Sends commands to whichever event source is running.
#[derive(Clone)]
pub struct Backend {
    commands: async_channel::Sender<Command>,
}

impl Backend {
    pub fn send(&self, command: Command) {
        let _ = self.commands.try_send(command);
    }
}

/// Connects to the PulseAudio server (or pipewire-pulse) on a background thread.
pub fn spawn() -> (Backend, async_channel::Receiver<Event>) {
    let (commands, command_rx) = async_channel::unbounded();
    let events = pulse::spawn(command_rx);
    (Backend { commands }, events)
}
