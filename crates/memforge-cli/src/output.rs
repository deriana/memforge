//! Output for people and for scripts.

use std::fmt::Display;
use std::io::{BufWriter, IsTerminal, Stdout, Write};
use std::time::{Duration, Instant};

use memforge_app::printable;
use memforge_core::{Error, Progress, Result};
use serde_json::{Value, json};

use crate::json;

/// Version of the JSON output. A change that could break a script raises it.
const SCHEMA: u32 = 1;

pub struct Output {
    json: bool,
    out: BufWriter<Stdout>,
}

fn failed(error: std::io::Error) -> Error {
    Error::os("write the output", error)
}

impl Output {
    pub fn new(json: bool) -> Self {
        Self {
            json,
            out: BufWriter::new(std::io::stdout()),
        }
    }

    pub fn is_json(&self) -> bool {
        self.json
    }

    /// Writes one JSON document on a line of its own.
    pub fn document(&mut self, kind: &str, data: Value) -> Result<()> {
        let document = json!({ "schema": SCHEMA, "kind": kind, "data": data });
        writeln!(self.out, "{document}").map_err(failed)?;
        self.finish()
    }

    /// Writes a line of text, which may contain names chosen by others.
    pub fn line(&mut self, text: impl Display) -> Result<()> {
        writeln!(self.out, "{}", printable(&text.to_string())).map_err(failed)
    }

    /// Writes `name: value` with the values below each other.
    pub fn field(&mut self, name: &str, value: impl Display) -> Result<()> {
        self.line(format_args!("{:<14} {value}", format!("{name}:")))
    }

    /// Writes aligned columns.
    pub fn table<const N: usize>(
        &mut self,
        headers: [&str; N],
        rows: impl IntoIterator<Item = [String; N]>,
    ) -> Result<()> {
        let rows: Vec<[String; N]> = rows
            .into_iter()
            .map(|row| row.map(|cell| printable(&cell)))
            .collect();
        let mut widths = headers.map(str::len);
        for row in &rows {
            for (width, cell) in widths.iter_mut().zip(row) {
                *width = (*width).max(cell.chars().count());
            }
        }
        let mut write_row = |cells: [&str; N]| {
            let line: Vec<String> = cells
                .iter()
                .zip(widths)
                .map(|(cell, width)| format!("{cell:<width$}"))
                .collect();
            writeln!(self.out, "{}", line.join("  ").trim_end()).map_err(failed)
        };
        write_row(headers)?;
        for row in &rows {
            write_row(row.each_ref().map(String::as_str))?;
        }
        Ok(())
    }

    pub fn finish(&mut self) -> Result<()> {
        self.out.flush().map_err(failed)
    }

    pub fn error(&mut self, error: &Error) {
        // Show what came before the error first. If that fails, so be it.
        let _ = self.finish();
        if self.json {
            let error = json!({ "kind": json::error_kind(error), "message": error.to_string() });
            eprintln!("{}", json!({ "schema": SCHEMA, "error": error }));
        } else {
            eprintln!("error: {}", printable(&error.to_string()));
        }
    }
}

/// A line on the terminal that shows how far an operation is.
///
/// It goes to the standard error, and only if that is a terminal.
pub struct ProgressLine {
    label: &'static str,
    found: Option<&'static str>,
    enabled: bool,
    next: Instant,
    shown: bool,
}

impl ProgressLine {
    /// `found` names what is being counted, if anything.
    pub fn new(label: &'static str, found: Option<&'static str>, output: &Output) -> Self {
        Self {
            label,
            found,
            enabled: !output.is_json() && std::io::stderr().is_terminal(),
            // Quick operations are done before a line would help.
            next: Instant::now() + Duration::from_millis(200),
            shown: false,
        }
    }

    pub fn update(&mut self, progress: Progress) {
        if !self.enabled || Instant::now() < self.next {
            return;
        }
        self.next = Instant::now() + Duration::from_millis(100);
        self.shown = true;
        let percent = (progress.completed as f64 / progress.total.max(1) as f64 * 100.0).min(100.0);
        let found = self
            .found
            .map_or(String::new(), |name| format!(", {} {name}", progress.found));
        eprint!("\r\x1b[K{} {percent:.0}%{found}", self.label);
    }
}

impl Drop for ProgressLine {
    fn drop(&mut self) {
        if self.shown {
            eprint!("\r\x1b[K");
        }
    }
}
