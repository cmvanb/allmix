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
        let (backend, events, store) = if demo {
            let (backend, events) = backend::demo::spawn();
            (backend, events, None)
        } else {
            let (backend, events) = backend::spawn();
            (backend, events, order_store::Store::locate())
        };
        ui::open(cx, backend, events, store);
    });
}
