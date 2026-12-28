//! Lets AI agents use MemForge through the Model Context Protocol.
//!
//! The agent's program starts MemForge and talks to it over the standard
//! streams, with one JSON-RPC message on each line. Both the stateless protocol
//! of 2026-07-28 and the older ones with a handshake are understood.
//!
//! An agent only reaches the processes that the user chose, and only changes
//! memory if the user allowed that as well.

#![forbid(unsafe_code)]

mod access;
mod arguments;
mod protocol;
mod tools;

use std::io::{BufRead, Read, Write};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};

use memforge_core::{CancellationToken, Error, Platform, Result};
use serde_json::Value;

use access::Access;
use protocol::Protocol;
use tools::Tools;

/// Longest message that is read.
const MAX_LINE: u64 = 1 << 20;

/// Requests that wait for their turn. They are answered one after the other.
const MAX_WAITING: usize = 64;

/// What the user allows agents to do.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Process ids, or names of processes in full. An id only stands for the
    /// process that has it at the start.
    pub allowed: Vec<String>,
    /// Whether values may be changed and frozen.
    pub write: bool,
}

enum Incoming {
    Request(Value, CancellationToken),
    /// Not JSON, or too long.
    Unreadable,
}

/// The requests that have no answer yet.
#[derive(Clone, Default)]
struct Pending(Arc<Mutex<Vec<(Value, CancellationToken)>>>);

impl Pending {
    fn with<T>(&self, action: impl FnOnce(&mut Vec<(Value, CancellationToken)>) -> T) -> T {
        action(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn add(&self, id: Value) -> CancellationToken {
        let token = CancellationToken::new();
        self.with(|pending| pending.push((id, token.clone())));
        token
    }

    fn remove(&self, id: &Value) {
        self.with(|pending| pending.retain(|(other, _)| other != id));
    }

    /// Cancels one request, or all of them.
    fn cancel(&self, id: Option<&Value>) {
        self.with(|pending| {
            for (other, token) in pending.iter() {
                if id.is_none_or(|id| id == other) {
                    token.cancel();
                }
            }
        });
    }
}

/// Answers requests until `input` ends. Values that are frozen by then are let
/// go. `log` gets a line for every change, without the values.
pub fn serve(
    platform: &dyn Platform,
    options: &Options,
    input: impl BufRead + Send + 'static,
    output: &mut dyn Write,
    log: &mut dyn Write,
) -> Result<()> {
    let access = Access::new(platform, &options.allowed)?;
    let mut protocol = Protocol::new(Tools::new(platform, access, options.write, log));
    let pending = Pending::default();
    let (sender, receiver) = sync_channel(MAX_WAITING);
    // Reading goes on during a scan, so that the scan can be cancelled.
    std::thread::Builder::new()
        .name("mcp input".into())
        .spawn({
            let pending = pending.clone();
            move || receive(input, &pending, &sender)
        })
        .map_err(|error| Error::os("start a thread", error))?;
    answer(&mut protocol, &receiver, &pending, output)
}

fn receive(mut input: impl BufRead, pending: &Pending, sender: &SyncSender<Incoming>) {
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = input
            .by_ref()
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut line);
        if !matches!(read, Ok(1..)) {
            break;
        }
        if line.len() as u64 > MAX_LINE {
            // Where the next message begins is unknown.
            let _ = sender.send(Incoming::Unreadable);
            break;
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        let incoming = match serde_json::from_slice::<Value>(&line) {
            Err(_) => Incoming::Unreadable,
            Ok(message) => {
                if message["method"] == "notifications/cancelled" {
                    let id = &message["params"]["requestId"];
                    if !id.is_null() {
                        pending.cancel(Some(id));
                    }
                    continue;
                }
                // Notifications are not answered, and no other one matters.
                if message.get("id").is_none() && message["method"].is_string() {
                    continue;
                }
                let token = pending.add(message["id"].clone());
                Incoming::Request(message, token)
            }
        };
        if sender.send(incoming).is_err() {
            break;
        }
    }
    // Nobody waits for the answers anymore.
    pending.cancel(None);
}

fn answer(
    protocol: &mut Protocol,
    receiver: &Receiver<Incoming>,
    pending: &Pending,
    output: &mut dyn Write,
) -> Result<()> {
    for incoming in receiver {
        let response = match incoming {
            Incoming::Unreadable => protocol::unreadable(),
            Incoming::Request(message, token) => {
                // A request that was cancelled while it waited must not run.
                let response = (!token.is_cancelled()).then(|| protocol.handle(&message, &token));
                pending.remove(&message["id"]);
                match response {
                    Some(response) if !token.is_cancelled() => response,
                    _ => continue,
                }
            }
        };
        writeln!(output, "{response}")
            .and_then(|()| output.flush())
            .map_err(|error| Error::os("write the output", error))?;
    }
    Ok(())
}
