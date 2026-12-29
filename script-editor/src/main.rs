//! The wReady script editor: *Her Majesty's Displeasure* as one continuous screenplay, read
//! from and saved to the scene files in `src/content/scenes`.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use dioxus::desktop::{Config, LogicalSize, WindowBuilder};

mod blocks;
mod files;
mod insight;
mod pages;
mod state;
mod threads;
mod view;
mod window;

/// The styles with the fonts inside, so the app is one file.
fn head() -> String {
    let face = |family: &str, style: &str, weight: u16, data: &[u8]| {
        let data = STANDARD.encode(data);
        format!(
            "@font-face {{ font-family: '{family}'; font-style: {style}; font-weight: {weight}; src: url(data:font/any;base64,{data}); }}"
        )
    };
    let fonts = [
        face("Courier Prime", "normal", 400, pages::PLAIN),
        face("Courier Prime", "normal", 700, pages::BOLD),
        face(
            "Atkinson",
            "normal",
            400,
            include_bytes!("../fonts/AtkinsonHyperlegible-Regular.ttf"),
        ),
        face(
            "Atkinson",
            "normal",
            700,
            include_bytes!("../fonts/AtkinsonHyperlegible-Bold.ttf"),
        ),
    ];
    format!(
        "<style>{}{}</style>",
        fonts.concat(),
        include_str!("style.css")
    )
}

fn main() {
    let window = WindowBuilder::new()
        .with_title("wReady Script")
        .with_inner_size(LogicalSize::new(1500.0, 1000.0));
    let config = Config::new()
        .with_menu(None)
        .with_background_color((15, 15, 15, 255))
        .with_disable_context_menu(false)
        .with_custom_head(head())
        .with_window(window);
    dioxus::LaunchBuilder::desktop()
        .with_cfg(config)
        .launch(view::Root);
}
