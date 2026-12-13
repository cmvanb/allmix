//! A fake sound server for `--demo`: fixture devices and streams that echo commands.

use super::Backend;
use crate::domain::model::Event;

pub fn spawn() -> (Backend, async_channel::Receiver<Event>) {
    let (commands, _command_rx) = async_channel::unbounded();
    let (_events, event_rx) = async_channel::unbounded();
    (Backend { commands }, event_rx)
}
