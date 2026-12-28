//! The window of MemForge.
//!
//! It leads through one task: choose a program, find a number in it, and then
//! change or freeze that number. [`app`] holds the state and does the work with
//! the same services as the other interfaces, and [`view`] draws it.

#![forbid(unsafe_code)]

mod app;
#[cfg(test)]
mod tests;
mod view;

use std::sync::Arc;

use eframe::egui::{Context, ViewportBuilder};
use memforge_core::Platform;

struct Window(app::App);

impl eframe::App for Window {
    fn update(&mut self, context: &Context, _: &mut eframe::Frame) {
        view::draw(&mut self.0, context);
    }
}

/// Shows the window until the user closes it. Frozen values are let go then.
pub fn run(platform: Arc<dyn Platform>) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([720.0, 640.0])
            .with_min_inner_size([560.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native(
        "MemForge",
        options,
        Box::new(|creation| {
            let context = creation.egui_ctx.clone();
            view::set_style(&context);
            let repaint = Arc::new(move || context.request_repaint());
            Ok(Box::new(Window(app::App::new(platform, repaint))))
        }),
    )
}
