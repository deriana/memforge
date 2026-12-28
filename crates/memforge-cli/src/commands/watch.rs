use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use memforge_app::format_timestamp;
use memforge_core::{CancellationToken, Platform, ProcessMemory, Result, Value};
use memforge_monitor::{Monitor, Watch, WatchId, WatchRequest, WatchStatus};
use serde_json::json;

use crate::args::WatchArguments;
use crate::interrupt::cancellable;
use crate::output::Output;

/// How often to look for news. The values themselves have their own interval.
const POLL: Duration = Duration::from_millis(50);

pub fn run(arguments: &WatchArguments, platform: &dyn Platform, output: &mut Output) -> Result<()> {
    let memory: Arc<dyn ProcessMemory> = platform.attach(arguments.pid)?.into();
    let monitor = Monitor::new();
    let mut followed = Vec::new();
    for place in &arguments.places {
        let data_type = place.data_type.unwrap_or(arguments.data_type);
        let data_type = data_type.resolve(memory.process())?;
        let request = WatchRequest {
            address: memforge_app::locate(memory.as_ref(), &place.address)?,
            data_type,
            len: data_type.width().unwrap_or(arguments.length),
            name: place.name.clone(),
            group: String::new(),
            interval: Duration::from_millis(arguments.interval),
        };
        followed.push(Followed {
            id: monitor.add(memory.clone(), request)?,
            reported: WatchStatus::Starting,
            changes: None,
        });
    }
    // From now on only the monitor holds the process.
    drop(memory);
    cancellable(|token| follow(&monitor, &mut followed, &token, output))
}

/// What has already been told about a value.
struct Followed {
    id: WatchId,
    reported: WatchStatus,
    /// Number of the latest change, once a first value was shown.
    changes: Option<u64>,
}

/// Reports news until the process exits or the user has had enough.
fn follow(
    monitor: &Monitor,
    followed: &mut [Followed],
    token: &CancellationToken,
    output: &mut Output,
) -> Result<()> {
    loop {
        // Asked first, so that the latest news are still told at the end.
        let stop = token.is_cancelled();
        let mut running = false;
        for entry in followed.iter_mut() {
            if let Some(watch) = monitor.watch(entry.id) {
                running |= watch.status != WatchStatus::Exited;
                entry.report(monitor, &watch, output)?;
            }
        }
        output.finish()?;
        if !running && !output.is_json() {
            output.line("the process has exited")?;
        }
        // Ctrl+C is the normal way to stop, not a failure.
        if stop || !running {
            return Ok(());
        }
        std::thread::sleep(POLL);
    }
}

impl Followed {
    fn report(&mut self, monitor: &Monitor, watch: &Watch, output: &mut Output) -> Result<()> {
        let changes = monitor.changes_after(self.id, self.changes.unwrap_or(0));
        let returned = watch.status == WatchStatus::Watching && watch.status != self.reported;
        if self.changes.is_none() {
            // The value may have changed since it was first read.
            let first = changes.first().map(|change| &change.old);
            if let Some(value) = first.or(watch.current.as_ref()) {
                self.changes = Some(0);
                show(watch, "value", None, Some(value), watch.updated, output)?;
            }
        } else if returned && changes.is_empty() {
            let value = watch.current.as_ref();
            show(watch, "value", None, value, watch.updated, output)?;
        }
        for change in changes {
            self.changes = Some(change.number);
            let (old, new) = (Some(&change.old), Some(&change.new));
            show(watch, "changed", old, new, Some(change.time), output)?;
        }
        if watch.status != self.reported {
            self.reported = watch.status.clone();
            match watch.status {
                WatchStatus::Unreadable => show(watch, "unreadable", None, None, None, output)?,
                WatchStatus::Failed(_) => show(watch, "failed", None, None, None, output)?,
                // For people it is said once at the end.
                WatchStatus::Exited if output.is_json() => {
                    show(watch, "exited", None, None, None, output)?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn show(
    watch: &Watch,
    event: &str,
    old: Option<&Value>,
    new: Option<&Value>,
    time: Option<SystemTime>,
    output: &mut Output,
) -> Result<()> {
    let time = time.unwrap_or_else(SystemTime::now);
    let time = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    if output.is_json() {
        let reason = match &watch.status {
            WatchStatus::Failed(reason) if event == "failed" => Some(reason),
            _ => None,
        };
        let data = json!({
            "event": event,
            "time_ms": time.as_millis() as u64,
            "address": watch.address.to_string(),
            "name": watch.name,
            "type": watch.data_type.name(),
            "previous": old.map(Value::to_string),
            "value": new.map(Value::to_string),
            "reason": reason,
        });
        return output.document("memory_watch", data);
    }
    let mut place = watch.address.to_string();
    if !watch.name.is_empty() {
        place += &format!(" {}", watch.name);
    }
    let news = match (old, new) {
        (Some(old), Some(new)) => format!("{old} -> {new}"),
        (None, Some(new)) => new.to_string(),
        _ => watch.status.to_string(),
    };
    let time = format_timestamp(time.as_secs());
    output.line(format_args!("{time}  {place}  {news}"))
}
