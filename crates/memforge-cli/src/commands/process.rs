use std::time::{Duration, Instant};

use memforge_app::{WatchEvent, Watcher};
use memforge_core::{CancellationToken, Platform, ProcessFilter, ProcessId, RegionChanges, Result};
use serde_json::{Value, json};

use super::optional;
use crate::args::ProcessCommand;
use crate::interrupt::cancellable;
use crate::json;
use crate::output::Output;

pub fn run(command: ProcessCommand, platform: &dyn Platform, output: &mut Output) -> Result<()> {
    match command {
        ProcessCommand::List { filter, owner } => list(
            &ProcessFilter {
                text: filter,
                owner,
            },
            platform,
            output,
        ),
        ProcessCommand::Inspect { pid } => inspect(pid, platform, output),
        ProcessCommand::Watch {
            pid,
            interval,
            follow,
        } => {
            let interval = Duration::from_millis(interval);
            cancellable(|token| watch(pid, interval, follow, &token, platform, output))
        }
    }
}

fn list(filter: &ProcessFilter, platform: &dyn Platform, output: &mut Output) -> Result<()> {
    let mut processes = platform.processes()?;
    processes.retain(|process| filter.matches(process));
    processes.sort_by_key(|process| process.pid);
    if output.is_json() {
        let data: Value = processes.iter().map(json::process).collect();
        return output.document("processes", data);
    }
    let rows = processes.iter().map(|process| {
        [
            process.pid.to_string(),
            optional(process.architecture),
            optional(process.owner.as_deref()),
            process.name.clone(),
            optional(process.path.as_deref()),
        ]
    });
    output.table(["PID", "ARCH", "OWNER", "NAME", "PATH"], rows)
}

fn inspect(pid: ProcessId, platform: &dyn Platform, output: &mut Output) -> Result<()> {
    let process = platform.process(pid)?;
    let access = platform.attach(pid).and_then(|memory| memory.regions());
    if output.is_json() {
        let access = match &access {
            Ok(regions) => json!({ "allowed": true, "region_count": regions.len() }),
            Err(error) => json!({
                "allowed": false,
                "reason": json::error_kind(error),
                "message": error.to_string(),
            }),
        };
        let data = json!({ "process": json::process(&process), "access": access });
        return output.document("process", data);
    }
    output.field("Pid", process.pid)?;
    output.field("Name", &process.name)?;
    output.field("Path", optional(process.path.as_deref()))?;
    output.field("Architecture", optional(process.architecture))?;
    output.field("Owner", optional(process.owner.as_deref()))?;
    output.field("Parent pid", optional(process.parent_pid))?;
    match access {
        Ok(regions) => output.field("Access", format!("allowed, {} regions", regions.len())),
        Err(error) => output.field("Access", error),
    }
}

fn watch(
    pid: ProcessId,
    interval: Duration,
    follow: bool,
    token: &CancellationToken,
    platform: &dyn Platform,
    output: &mut Output,
) -> Result<()> {
    let mut watcher = Watcher::new(platform, pid)?;
    if output.is_json() {
        let data = json!({
            "event": "started",
            "process": json::process(watcher.process()),
            "watches_memory": watcher.access_error().is_none(),
        });
        output.document("watch", data)?;
    } else {
        output.line(format_args!("watching {}", watcher.process().identity()))?;
        if let Some(error) = watcher.access_error() {
            output.line(format_args!("memory is not watched: {error}"))?;
        }
        output.finish()?;
    }
    loop {
        let next = Instant::now() + interval;
        while let Some(left) = next.checked_duration_since(Instant::now()) {
            // Ctrl+C is the normal way to stop watching, not a failure.
            if token.is_cancelled() {
                return Ok(());
            }
            std::thread::sleep(left.min(Duration::from_millis(50)));
        }
        for event in watcher.poll(platform)? {
            if output.is_json() {
                output.document("watch", json::event(&event))?;
            } else {
                describe(&event, output)?;
                output.finish()?;
            }
        }
        if !watcher.is_running() && !follow {
            return Ok(());
        }
    }
}

fn describe(event: &WatchEvent, output: &mut Output) -> Result<()> {
    match event {
        WatchEvent::Exited => output.line("exited"),
        WatchEvent::Restarted(process) => {
            output.line(format_args!("started again as {}", process.identity()))
        }
        WatchEvent::MetadataChanged { before, after } => output.line(format_args!(
            "details changed: {} {} is now {} {}",
            before.name,
            optional(before.path.as_deref()),
            after.name,
            optional(after.path.as_deref()),
        )),
        WatchEvent::RegionsChanged(changes) => describe_regions(changes, output),
    }
}

/// Lists regions that differ, with the kind of change in front.
pub(super) fn describe_regions(changes: &RegionChanges, output: &mut Output) -> Result<()> {
    let lines = [("+", &changes.added), ("-", &changes.removed)];
    for (sign, regions) in lines {
        for region in regions {
            let name = region.name().unwrap_or("");
            output.line(format_args!(
                "{sign} {} {} {name}",
                region.range, region.permissions
            ))?;
        }
    }
    for (before, after) in &changes.altered {
        output.line(format_args!(
            "~ {} {} is now {} {}",
            before.range, before.permissions, after.range, after.permissions
        ))?;
    }
    Ok(())
}
