mod backend;
mod config;
mod domain;
mod file_stamp;
mod order_store;
mod routing_store;
mod state_file;
mod ui;

fn main() {
    let demo = std::env::args().any(|arg| arg == "--demo");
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
}
