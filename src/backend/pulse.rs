//! PulseAudio protocol backend; also serves PipeWire through pipewire-pulse.
//!
//! Everything runs on one thread around a standard libpulse mainloop. The
//! loop blocks in `poll` until the server, the retry timer, or the command
//! pipe has work, so an idle mixer costs no CPU.

mod classify;
mod commands;
mod convert;
mod feedback;
mod formats;
mod meters;
mod routing;
mod session;
mod state;
mod volume;
mod waker;

#[cfg(test)]
mod live_tests;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::thread;

use libpulse_binding::mainloop::api::Mainloop as _;
use libpulse_binding::mainloop::events::io::FlagSet as IoFlags;
use libpulse_binding::mainloop::events::timer::TimeEvent;
use libpulse_binding::mainloop::standard::{IterateResult, Mainloop};
use libpulse_binding::time::{MicroSeconds, MonotonicTs};

use self::session::Session;
use self::state::Shared;
use self::waker::CommandQueue;
use crate::domain::model::{Command, Event};

const RETRY_INTERVAL: MicroSeconds = MicroSeconds::SECOND;

type Timer = TimeEvent<<Mainloop as libpulse_binding::mainloop::api::Mainloop>::MI>;

pub fn spawn(commands: async_channel::Receiver<Command>) -> async_channel::Receiver<Event> {
    let (events, event_rx) = async_channel::unbounded();
    let spawned = thread::Builder::new()
        .name("darkfader-pulse".into())
        .spawn(move || run(commands, events));
    if let Err(e) = spawned {
        eprintln!("darkfader: cannot start the pulse backend: {e}");
    }
    event_rx
}

fn run(commands: async_channel::Receiver<Command>, events: async_channel::Sender<Event>) {
    let Some(mut mainloop) = Mainloop::new() else {
        eprintln!("darkfader: cannot create a pulse mainloop");
        return;
    };
    let queue = match CommandQueue::forward(commands) {
        Ok(queue) => Rc::new(RefCell::new(queue)),
        Err(e) => {
            eprintln!("darkfader: cannot create the command pipe: {e}");
            return;
        }
    };
    let hung_up = Rc::new(Cell::new(false));
    let fd = queue.borrow().fd();
    let wake = {
        let queue = Rc::clone(&queue);
        let hung_up = Rc::clone(&hung_up);
        mainloop.new_io_event(
            fd,
            IoFlags::INPUT,
            Box::new(move |_, _, _| {
                if !queue.borrow_mut().acknowledge() {
                    hung_up.set(true);
                }
            }),
        )
    };
    if wake.is_none() {
        eprintln!("darkfader: cannot watch the command pipe");
        return;
    }

    let shared = Shared::new_ref(events);
    let retry_due = Rc::new(Cell::new(true));
    let mut retry_timer: Option<Timer> = None;
    let mut session: Option<Session> = None;
    loop {
        if retry_due.replace(false) {
            retry_timer = None;
            session = Session::open(&mainloop);
            if session.is_none() {
                shared.borrow_mut().disconnected();
                retry_timer = schedule_retry(&mut mainloop, &retry_due);
            }
        }
        if !matches!(mainloop.iterate(true), IterateResult::Success(_)) || hung_up.get() {
            break;
        }
        if let Some(live) = session.as_mut() {
            live.start_if_ready(&shared);
            if live.is_dead() {
                if let Some(dead) = session.take() {
                    dead.close(&shared);
                }
                retry_timer = schedule_retry(&mut mainloop, &retry_due);
            }
        }
        while let Some(command) = queue.borrow().try_next() {
            // The routing stays wanted across reconnects, so it is kept even while offline.
            if let Command::SetRouting(routing) = command {
                shared.borrow_mut().routing.set_desired(routing);
            } else if let Some(live) = session.as_mut() {
                live.execute(command, &shared);
            }
        }
        if let Some(live) = session.as_mut() {
            live.update_meters(&shared);
            live.update_feedback();
            live.update_routing(&shared);
        }
    }
    if let Some(live) = session.take() {
        live.close(&shared);
    }
    drop(retry_timer);
}

fn schedule_retry(mainloop: &mut Mainloop, due: &Rc<Cell<bool>>) -> Option<Timer> {
    let due = Rc::clone(due);
    let timer = mainloop.new_timer_event_rt(
        MonotonicTs::now() + RETRY_INTERVAL,
        Box::new(move |_| due.set(true)),
    );
    if timer.is_none() {
        eprintln!("darkfader: cannot schedule a pulse reconnect");
    }
    timer
}
