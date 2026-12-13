mod classify;
mod convert;
mod state;
mod volume;
mod waker;

use crate::domain::model::{Command, Event};

pub fn spawn(_commands: async_channel::Receiver<Command>) -> async_channel::Receiver<Event> {
    let (_events, event_rx) = async_channel::unbounded();
    event_rx
}
