use std::time::Duration;

use memforge_core::{CancellationToken, Platform, Result, Value};
use memforge_freeze::{FreezeEntry, FreezeRequest, FreezeStatus, Freezer};
use serde_json::json;

use super::{confirm, memory::current_value, optional};
use crate::args::FreezeArguments;
use crate::interrupt::cancellable;
use crate::output::Output;

/// How often to look for news. The value itself has its own interval.
const POLL: Duration = Duration::from_millis(50);

pub fn run(
    arguments: &FreezeArguments,
    platform: &dyn Platform,
    output: &mut Output,
) -> Result<()> {
    let target = &arguments.target;
    let value = Value::parse(target.data_type, &target.value)?;
    let interval = Duration::from_millis(arguments.interval);
    // Everything but the scheduler gets by without the right to write.
    let memory = platform.attach(target.pid)?;
    let process = memory.process().identity();
    if !target.yes {
        let current = current_value(memory.as_ref(), target.address, &value)?;
        confirm(&format!(
            "This keeps the {} at {} in {process} at {value}, until you press Ctrl+C.\n\
             It is {} now. A wrong change can crash the process or damage its data.",
            target.data_type,
            target.address,
            optional(current)
        ))?;
    }
    let request = FreezeRequest {
        process,
        address: target.address,
        value,
        interval,
        allow_shared: target.allow_shared,
    };
    cancellable(|token| hold(request, &token, platform, output))
}

/// Reports what happens to the value until the process exits or the user has
/// had enough. Leaving drops the freezer, which ends the writing.
fn hold(
    request: FreezeRequest,
    token: &CancellationToken,
    platform: &dyn Platform,
    output: &mut Output,
) -> Result<()> {
    let freezer = Freezer::new();
    let id = freezer.add(platform, request)?;
    let mut reported = FreezeStatus::Starting;
    while let Some(entry) = freezer.entry(id) {
        if entry.status != reported {
            report(&entry, entry.status == FreezeStatus::Exited, output)?;
            reported = entry.status.clone();
        }
        if entry.status == FreezeStatus::Exited {
            break;
        }
        // Ctrl+C is the normal way to stop, not a failure.
        if token.is_cancelled() {
            freezer.remove(id)?;
            return stopped(&entry, output);
        }
        std::thread::sleep(POLL);
    }
    Ok(())
}

fn report(entry: &FreezeEntry, exited: bool, output: &mut Output) -> Result<()> {
    if output.is_json() {
        let (status, reason) = match &entry.status {
            FreezeStatus::Failed(reason) => ("failed", Some(reason)),
            FreezeStatus::Exited => ("exited", None),
            _ => ("holding", None),
        };
        return document(entry, status, reason, output);
    }
    if exited {
        output.line("the process has exited")?;
    } else if let FreezeStatus::Failed(_) = &entry.status {
        output.line(format_args!("{}; trying again", entry.status))?;
    } else {
        output.line(format_args!("holding {} at {}", entry.address, entry.value))?;
    }
    output.finish()
}

fn stopped(entry: &FreezeEntry, output: &mut Output) -> Result<()> {
    if output.is_json() {
        return document(entry, "stopped", None, output);
    }
    output.line(format_args!("stopped after {} writes", entry.writes))
}

fn document(
    entry: &FreezeEntry,
    status: &str,
    reason: Option<&String>,
    output: &mut Output,
) -> Result<()> {
    let data = json!({
        "status": status,
        "reason": reason,
        "address": entry.address.to_string(),
        "type": entry.value.data_type().name(),
        "value": entry.value.to_string(),
        "current": entry.current.as_ref().map(Value::to_string),
        "interval_ms": entry.interval.as_millis() as u64,
        "writes": entry.writes,
    });
    output.document("freeze", data)
}
