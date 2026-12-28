//! The terminal interface of MemForge.
//!
//! [`App`](app::App) holds the state and reacts to keys, `view` draws it. Every
//! operation that can take time runs on a thread of its own and reports back
//! through a channel, so the interface always responds.

#![forbid(unsafe_code)]

mod app;
mod list;
mod task;
#[cfg(test)]
mod tests;
mod view;

use std::io::IsTerminal;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use memforge_core::{Error, Platform, Result};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyEventKind};

use app::App;

/// How long to wait for a key before looking for news from the threads.
const TICK: Duration = Duration::from_millis(50);

/// Shows the interface until the user quits. Snapshots are kept in `folder`.
pub fn run(platform: Arc<dyn Platform>, folder: PathBuf) -> Result<()> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Err(Error::InvalidInput(
            "the terminal interface needs a terminal".into(),
        ));
    }
    let color = std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty());
    let mut app = App::new(platform, folder, color);
    let mut terminal =
        ratatui::try_init().map_err(|error| Error::os("prepare the terminal", error))?;
    let result = show(&mut terminal, &mut app);
    ratatui::restore();
    // A cancelled snapshot has to remove its temporary file.
    app.stop_task();
    result.map_err(|error| Error::os("use the terminal", error))
}

fn show(terminal: &mut DefaultTerminal, app: &mut App) -> std::io::Result<()> {
    app.refresh_processes();
    while !app.quit {
        app.receive();
        terminal.draw(|frame| view::draw(frame, app))?;
        let mut wait = TICK;
        // Handle everything that was typed before drawing again.
        while event::poll(wait)? {
            if let Event::Key(key) = event::read()?
                && key.kind != KeyEventKind::Release
            {
                app.key(key);
            }
            wait = Duration::ZERO;
        }
    }
    Ok(())
}
