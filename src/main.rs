mod backend;
mod config;
mod domain;
mod ui;

fn main() {
    let demo = std::env::args().any(|arg| arg == "--demo");
    gpui_platform::application().run(move |cx| {
        let (backend, events) = if demo {
            backend::demo::spawn()
        } else {
            backend::spawn()
        };
        ui::open(cx, backend, events);
    });
}
