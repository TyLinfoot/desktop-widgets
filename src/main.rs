#![windows_subsystem = "windows"]

fn main() {
    let background = std::env::args().any(|a| a == "--background");
    if let Err(e) = desktop_widgets::app::run(background) {
        desktop_widgets::app::fatal(&e.to_string());
    }
}
