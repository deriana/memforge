//! The window of MemForge.
//!
//! It leads through one task: choose a program, find a number in it, and then
//! change or freeze that number. [`saved`] finds it again in the next run. [`app`]
//! holds the state and does the work with the same services as the other
//! interfaces, and [`view`] draws it.

#![forbid(unsafe_code)]

mod app;
mod saved;
#[cfg(test)]
mod tests;
mod view;

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{Context, ViewportBuilder};
use memforge_core::Platform;

struct Window(app::App);

impl eframe::App for Window {
    fn update(&mut self, context: &Context, _: &mut eframe::Frame) {
        view::draw(&mut self.0, context);
    }
}

/// The usual place of the system for the data of a program.
fn data_folder() -> Option<PathBuf> {
    let from = |name| {
        let folder = std::env::var_os(name).map(PathBuf::from);
        folder.filter(|folder| folder.is_absolute())
    };
    if cfg!(windows) {
        return Some(from("APPDATA")?.join("MemForge"));
    }
    if cfg!(target_os = "macos") {
        return Some(from("HOME")?.join("Library/Application Support/MemForge"));
    }
    let shared = from("XDG_DATA_HOME").or_else(|| Some(from("HOME")?.join(".local/share")));
    Some(shared?.join("memforge"))
}

/// Shows the window until the user closes it. Frozen values are let go then.
pub fn run(platform: Arc<dyn Platform>) -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/logo.png"));
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([720.0, 640.0])
            .with_min_inner_size([560.0, 420.0])
            // Without an icon, the window still works.
            .with_icon(icon.unwrap_or_default()),
        ..Default::default()
    };
    eframe::run_native(
        "MemForge",
        options,
        Box::new(|creation| {
            let context = creation.egui_ctx.clone();
            view::set_style(&context);
            let repaint = Arc::new(move || context.request_repaint());
            Ok(Box::new(Window(app::App::new(
                platform,
                repaint,
                data_folder(),
            ))))
        }),
    )
}
