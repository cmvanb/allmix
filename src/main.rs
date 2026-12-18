mod backend;
mod config;
mod domain;
mod file_stamp;
mod order_store;
mod routing_store;
mod state_file;
mod ui;

use std::process::ExitCode;
use std::time::{Duration, Instant};

use domain::model::{Command, Event};

/// How long `--restore` waits for the server to take up the routing.
const RESTORE_TIMEOUT: Duration = Duration::from_secs(10);

fn main() -> ExitCode {
    let has = |flag: &str| std::env::args().any(|arg| arg == flag);
    if has("--restore") {
        return restore();
    }
    let demo = has("--demo");
    gpui_platform::application().run(move |cx| {
        let (backend, events, store, routing) = if demo {
            let (backend, events) = backend::demo::spawn();
            (backend, events, None, None)
        } else {
            let (backend, events) = backend::spawn();
            let stores = (order_store::Store::locate(), routing_store::Store::locate());
            (backend, events, stores.0, stores.1)
        };
        ui::open(cx, backend, events, store, routing);
    });
    ExitCode::SUCCESS
}

/// Brings back the saved buses and sends without opening a window, for login autostart.
/// They stay after darkfader exits.
fn restore() -> ExitCode {
    let routing = routing_store::Store::locate()
        .map(|mut store| store.load())
        .unwrap_or_default();
    let (backend, events) = backend::spawn();
    backend.send(Command::SetRouting(routing));
    let deadline = Instant::now() + RESTORE_TIMEOUT;
    loop {
        match events.try_recv() {
            Ok(Event::RoutingSettled) => return ExitCode::SUCCESS,
            Ok(_) => {}
            Err(async_channel::TryRecvError::Closed) => break,
            Err(async_channel::TryRecvError::Empty) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(async_channel::TryRecvError::Empty) => break,
        }
    }
    eprintln!("darkfader: the sound server did not take up the routing");
    ExitCode::FAILURE
}
