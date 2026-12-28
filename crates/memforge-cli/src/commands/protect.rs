use std::time::{Duration, Instant};

use memforge_core::{AddressRange, CancellationToken, Error, Platform, Result};
use memforge_protection::{Part, Plan, Protector};
use serde_json::{Value, json};

use super::confirm;
use crate::args::ProtectArguments;
use crate::interrupt::cancellable;
use crate::json;
use crate::output::Output;

/// How often to look whether the user has had enough.
const POLL: Duration = Duration::from_millis(50);
const EXIT_CHECK: Duration = Duration::from_secs(1);

pub fn run(
    arguments: &ProtectArguments,
    platform: &dyn Platform,
    output: &mut Output,
) -> Result<()> {
    let memory = platform.attach(arguments.pid)?;
    let process = memory.process().identity();
    let address = memforge_app::locate(memory.as_ref(), &arguments.address)?;
    drop(memory);
    // Fails if the range is empty or leaves the address space.
    let range = AddressRange::new(address, arguments.length)?;
    let protector = Protector::open(platform, &process)?;
    let plan = protector.plan(range, arguments.protection, arguments.allow_shared)?;
    if !arguments.yes {
        let lines: String = plan
            .parts
            .iter()
            .map(|part| describe(part, &plan) + "\n")
            .collect();
        let end = if arguments.keep {
            "It stays that way until something else changes it."
        } else {
            "It is restored when you press Ctrl+C."
        };
        confirm(&format!(
            "This changes the protection of memory in {process}:\n{lines}{end}\n\
             A process that uses memory in a way that is not allowed crashes."
        ))?;
    }
    cancellable(|token| {
        protector.apply(&plan)?;
        report("changed", &plan, output)?;
        if arguments.keep {
            protector.keep();
            return Ok(());
        }
        hold(&protector, &plan, &token, output)
    })
}

/// Waits until the user has had enough or the process exits.
fn hold(
    protector: &Protector,
    plan: &Plan,
    token: &CancellationToken,
    output: &mut Output,
) -> Result<()> {
    let mut checked = Instant::now();
    let restored = loop {
        // Ctrl+C is the normal way to stop, not a failure.
        if token.is_cancelled() {
            break protector.restore_all();
        }
        if checked.elapsed() >= EXIT_CHECK {
            checked = Instant::now();
            if let Err(error) = protector.regions() {
                break Err(error);
            }
        }
        std::thread::sleep(POLL);
    };
    let restored = match restored {
        Err(Error::ProcessExited(_)) => return report("exited", plan, output),
        restored => restored?,
    };
    report("restored", plan, output)?;
    if output.is_json() {
        return Ok(());
    }
    for range in restored.skipped {
        output.line(format_args!(
            "{range} was left alone, because the process has changed it"
        ))?;
    }
    Ok(())
}

fn describe(part: &Part, plan: &Plan) -> String {
    let size = memforge_app::format_size(part.range.size());
    format!(
        "  {} ({size}) from {} to {}",
        part.range, part.before, plan.requested
    )
}

fn report(event: &str, plan: &Plan, output: &mut Output) -> Result<()> {
    if output.is_json() {
        let parts: Vec<Value> = plan
            .parts
            .iter()
            .map(|part| {
                json!({
                    "range": json::range(part.range),
                    "before": part.before.to_string(),
                })
            })
            .collect();
        let data = json!({
            "event": event,
            "range": json::range(plan.range),
            "protection": plan.requested.to_string(),
            "parts": parts,
        });
        return output.document("protection", data);
    }
    match event {
        "changed" => {
            output.line("changed the protection:")?;
            for part in &plan.parts {
                output.line(describe(part, plan))?;
            }
        }
        "exited" => output.line("the process has exited")?,
        _ => output.line("restored the protection")?,
    }
    output.finish()
}
