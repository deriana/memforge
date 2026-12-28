use std::time::Duration;

use memforge_app::locate;
use memforge_core::{
    AddressRange, CancellationToken, Error, Platform, ProcessMemory, Result, Value,
};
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
    // Everything but the scheduler gets by without the right to write.
    let memory = platform.attach(target.pid)?;
    let first = (&target.address, target.data_type, &target.value);
    let others = arguments.also.iter().map(|also| {
        let data_type = also.data_type.unwrap_or(target.data_type);
        (&also.address, data_type, &also.value)
    });
    let requests = std::iter::once(first)
        .chain(others)
        .map(|(location, data_type, value)| {
            Ok(FreezeRequest {
                process: memory.process().identity(),
                address: locate(memory.as_ref(), location)?,
                value: Value::parse(data_type.resolve(memory.process())?, value)?,
                interval: Duration::from_millis(arguments.interval),
                allow_shared: target.allow_shared,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    check(memory.as_ref(), &requests)?;
    if !target.yes {
        let lines = requests.iter().map(|request| {
            let current = current_value(memory.as_ref(), request.address, &request.value)?;
            Ok(format!(
                "  {} at {} is {} and is kept at {}\n",
                request.value.data_type(),
                request.address,
                optional(current),
                request.value
            ))
        });
        let lines = lines.collect::<Result<String>>()?;
        confirm(&format!(
            "This keeps values in {} from changing, until you press Ctrl+C:\n{lines}\
             A wrong change can crash the process or damage its data.",
            memory.process().identity()
        ))?;
    }
    drop(memory);
    cancellable(|token| hold(requests, &token, platform, output))
}

/// Finds out whether all of them can be frozen, before the first one is.
fn check(memory: &dyn ProcessMemory, requests: &[FreezeRequest]) -> Result<()> {
    let regions = memory.regions()?;
    let mut ranges: Vec<AddressRange> = Vec::with_capacity(requests.len());
    for request in requests {
        let size = request.value.to_bytes().len() as u64;
        let range = AddressRange::new(request.address, size)?;
        memforge_memory::check(&regions, range, request.allow_shared)?;
        if ranges
            .iter()
            .any(|other| other.intersection(range).is_some())
        {
            return Err(Error::InvalidInput(format!(
                "two of the values share memory at {range}"
            )));
        }
        ranges.push(range);
    }
    Ok(())
}

/// Reports what happens to the values until the process exits or the user has
/// had enough. Leaving drops the freezer, which ends the writing.
fn hold(
    requests: Vec<FreezeRequest>,
    token: &CancellationToken,
    platform: &dyn Platform,
    output: &mut Output,
) -> Result<()> {
    let freezer = Freezer::new();
    let mut reported = Vec::with_capacity(requests.len());
    for request in requests {
        freezer.add(platform, request)?;
        reported.push(FreezeStatus::Starting);
    }
    loop {
        // Nothing is removed before the end, so the order stays the same.
        let entries = freezer.entries();
        for (entry, reported) in entries.iter().zip(&mut reported) {
            if entry.status != *reported {
                reported.clone_from(&entry.status);
                report(entry, output)?;
            }
        }
        if entries
            .iter()
            .all(|entry| entry.status == FreezeStatus::Exited)
        {
            if !output.is_json() {
                output.line("the process has exited")?;
            }
            return Ok(());
        }
        // Ctrl+C is the normal way to stop, not a failure.
        if token.is_cancelled() {
            freezer.clear();
            return stopped(&entries, output);
        }
        std::thread::sleep(POLL);
    }
}

fn report(entry: &FreezeEntry, output: &mut Output) -> Result<()> {
    if output.is_json() {
        let (status, reason) = match &entry.status {
            FreezeStatus::Failed(reason) => ("failed", Some(reason)),
            FreezeStatus::Exited => ("exited", None),
            _ => ("holding", None),
        };
        return document(entry, status, reason, output);
    }
    match &entry.status {
        // Said once at the end, as it is the same for all of them.
        FreezeStatus::Exited => {}
        FreezeStatus::Failed(_) => {
            let (address, status) = (entry.address, &entry.status);
            output.line(format_args!("{address} {status}; trying again"))?;
        }
        _ => output.line(format_args!("holding {} at {}", entry.address, entry.value))?,
    }
    output.finish()
}

fn stopped(entries: &[FreezeEntry], output: &mut Output) -> Result<()> {
    if output.is_json() {
        return entries
            .iter()
            .try_for_each(|entry| document(entry, "stopped", None, output));
    }
    let writes: u64 = entries.iter().map(|entry| entry.writes).sum();
    output.line(format_args!("stopped after {writes} writes"))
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
