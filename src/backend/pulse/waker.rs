//! Hands UI commands to the mainloop thread and wakes its `poll` through a pipe.

use std::io::{self, PipeReader, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::sync::mpsc;
use std::thread;

use crate::domain::model::Command;

pub struct CommandQueue {
    commands: mpsc::Receiver<Command>,
    wake: PipeReader,
}

impl CommandQueue {
    pub fn forward(commands: async_channel::Receiver<Command>) -> io::Result<Self> {
        let (wake, mut writer) = io::pipe()?;
        let (tx, queue) = mpsc::channel();
        thread::Builder::new()
            .name("darkfader-commands".into())
            .spawn(move || {
                while let Ok(command) = commands.recv_blocking() {
                    if tx.send(command).is_err() || writer.write_all(&[0]).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            commands: queue,
            wake,
        })
    }

    pub fn fd(&self) -> RawFd {
        self.wake.as_raw_fd()
    }

    /// Consumes pending wake-ups; call only when the fd is readable.
    /// Returns `false` once the UI side has hung up.
    pub fn acknowledge(&mut self) -> bool {
        let mut buf = [0; 64];
        !matches!(self.wake.read(&mut buf), Ok(0))
    }

    pub fn try_next(&self) -> Option<Command> {
        self.commands.try_recv().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::{DeviceId, Direction, NodeId};

    const MUTE: Command = Command::SetMute(
        NodeId::Device(DeviceId {
            direction: Direction::Output,
            index: 1,
        }),
        true,
    );

    #[test]
    fn sent_command_wakes_the_queue_and_is_delivered() {
        let (tx, rx) = async_channel::unbounded();
        let mut queue = CommandQueue::forward(rx).unwrap_or_else(|e| panic!("{e}"));
        let _ = tx.send_blocking(MUTE);
        assert!(queue.acknowledge());
        assert_eq!(queue.try_next(), Some(MUTE));
    }

    #[test]
    fn closing_the_ui_side_is_reported() {
        let (tx, rx) = async_channel::unbounded::<Command>();
        let mut queue = CommandQueue::forward(rx).unwrap_or_else(|e| panic!("{e}"));
        drop(tx);
        assert!(!queue.acknowledge());
    }
}
