use memforge_core::{Control, Error, Platform, ProcessMemory, RegionFilter, Result};
use memforge_pointer::{Layout, PointerPath, PointerScanOptions, Resolution, check, scan, targets};
use serde_json::{Value, json};

use crate::args::{PointerCheckArguments, PointerCommand, PointerScanArguments, Source};
use crate::interrupt::cancellable;
use crate::output::{Output, ProgressLine};

/// Targets that are listed after a check, the most common ones first.
const TARGETS: usize = 5;

pub fn run(command: PointerCommand, platform: &dyn Platform, output: &mut Output) -> Result<()> {
    match command {
        PointerCommand::Scan(arguments) => find(&arguments, platform, output),
        PointerCommand::Check(arguments) => check_list(&arguments, platform, output),
        PointerCommand::Resolve { source, path } => {
            let (memory, layout) = open(&source, platform, output)?;
            let resolution = layout.resolve(memory.as_ref(), &path)?;
            show_steps(&path, &resolution, output)
        }
    }
}

fn open(
    source: &Source,
    platform: &dyn Platform,
    output: &Output,
) -> Result<(Box<dyn ProcessMemory>, Layout)> {
    match source {
        Source::Process(pid) => memforge_app::open_process(platform, *pid),
        Source::Snapshot(path) => {
            let mut line = ProgressLine::new("loading the snapshot", None, output);
            cancellable(|token| {
                let mut update = |progress| line.update(progress);
                let mut control = Control::new(token).with_progress(&mut update);
                memforge_app::load_snapshot(path, &mut control)
            })
        }
    }
}

fn find(
    arguments: &PointerScanArguments,
    platform: &dyn Platform,
    output: &mut Output,
) -> Result<()> {
    let options = PointerScanOptions {
        max_depth: arguments.depth,
        max_offset: arguments.max_offset,
        max_negative_offset: arguments.max_negative_offset,
        module: arguments.module.clone(),
        max_paths: arguments.max_paths,
        max_pointers: arguments.max_pointers,
        ..PointerScanOptions::default()
    };
    let (memory, layout) = open(&arguments.source, platform, output)?;
    let memory = memory.as_ref();
    let filter = RegionFilter {
        writable: !arguments.all_memory,
        ..RegionFilter::default()
    };
    let regions = memforge_app::regions(memory, &filter)?;
    let mut line = ProgressLine::new("scanning", Some("found"), output);
    let found = cancellable(|token| {
        let mut update = |progress| line.update(progress);
        let mut control = Control::new(token).with_progress(&mut update);
        let target = arguments.address;
        scan(memory, &layout, &regions, target, &options, &mut control)
    })?;
    drop(line);
    if let Some(file) = &arguments.output {
        memforge_app::save_paths(file, &found.paths, arguments.force)?;
    }

    let shown = found.paths.iter().take(arguments.limit);
    if output.is_json() {
        let paths: Vec<Value> = shown.map(path).collect();
        let data = json!({
            "target": arguments.address.to_string(),
            "count": found.paths.len(),
            "truncated": found.truncated,
            "pointers": found.pointers,
            "bytes_read": found.bytes_read,
            "duration_ms": found.duration.as_secs_f64() * 1000.0,
            "paths": paths,
        });
        return output.document("pointer_scan", data);
    }
    let rows = shown.map(|path| [path.depth().to_string(), path.to_string()]);
    output.table(["DEPTH", "PATH"], rows)?;
    let count = found.paths.len();
    output.line(format_args!(
        "{count} paths among {} pointers in {} ({:.1?}){}",
        found.pointers,
        memforge_app::format_size(found.bytes_read),
        found.duration,
        first(count, arguments.limit)
    ))?;
    if found.truncated {
        output.line("A limit was reached, so paths are missing. A smaller --max-offset helps.")?;
    }
    if let Some(file) = &arguments.output {
        output.line(format_args!("saved to {}", file.display()))?;
    }
    Ok(())
}

fn check_list(
    arguments: &PointerCheckArguments,
    platform: &dyn Platform,
    output: &mut Output,
) -> Result<()> {
    let paths = memforge_app::load_paths(&arguments.file)?;
    let (memory, layout) = open(&arguments.source, platform, output)?;
    let mut line = ProgressLine::new("checking", Some("valid"), output);
    let resolutions = cancellable(|token| {
        let mut update = |progress| line.update(progress);
        let mut control = Control::new(token).with_progress(&mut update);
        check(memory.as_ref(), &layout, &paths, &mut control)
    })?;
    drop(line);
    let mut common = targets(&resolutions);
    common.truncate(TARGETS);
    let total = paths.len();
    let mut kept: Vec<(PointerPath, Resolution)> = paths.into_iter().zip(resolutions).collect();
    kept.retain(|(_, resolution)| match arguments.target {
        Some(target) => resolution.target() == Some(target),
        None => arguments.broken || resolution.target().is_some(),
    });
    if let Some(file) = &arguments.output {
        if kept.is_empty() {
            return Err(Error::InvalidInput(
                "no path is left, so there is nothing to save".into(),
            ));
        }
        let paths: Vec<PointerPath> = kept.iter().map(|(path, _)| path.clone()).collect();
        memforge_app::save_paths(file, &paths, arguments.force)?;
    }

    let shown = kept.iter().take(arguments.limit);
    if output.is_json() {
        let common: Vec<Value> = common
            .iter()
            .map(|(target, count)| json!({ "target": target.to_string(), "count": count }))
            .collect();
        let paths: Vec<Value> = shown
            .map(|(entry, resolution)| {
                let mut entry = path(entry);
                add_resolution(&mut entry, resolution);
                entry
            })
            .collect();
        let data = json!({
            "checked": total,
            "count": kept.len(),
            "targets": common,
            "paths": paths,
        });
        return output.document("pointer_check", data);
    }
    let rows = shown.map(|(path, resolution)| [state(resolution), path.to_string()]);
    output.table(["TARGET", "PATH"], rows)?;
    output.line(format_args!(
        "{} of {total} paths{}",
        kept.len(),
        first(kept.len(), arguments.limit)
    ))?;
    for (target, count) in common {
        output.line(format_args!("{count} lead to {target}"))?;
    }
    if let Some(file) = &arguments.output {
        output.line(format_args!("saved to {}", file.display()))?;
    }
    Ok(())
}

fn first(count: usize, limit: usize) -> String {
    if count > limit {
        format!(", the first {limit} are shown")
    } else {
        String::new()
    }
}

fn state(resolution: &Resolution) -> String {
    match (resolution.target(), resolution.broken) {
        (Some(target), _) => target.to_string(),
        (None, Some(broken)) => format!("broken: {broken}"),
        (None, None) => "-".into(),
    }
}

fn path(path: &PointerPath) -> Value {
    json!({
        "path": path.to_string(),
        "base": path.base.to_string(),
        "offsets": path.offsets,
        "depth": path.depth(),
    })
}

fn add_resolution(entry: &mut Value, resolution: &Resolution) {
    let steps: Vec<String> = resolution.steps.iter().map(ToString::to_string).collect();
    entry["steps"] = steps.into();
    entry["target"] = resolution.target().map(|target| target.to_string()).into();
    entry["broken"] = resolution.broken.map(|broken| broken.to_string()).into();
}

fn show_steps(entry: &PointerPath, resolution: &Resolution, output: &mut Output) -> Result<()> {
    if output.is_json() {
        let mut entry = path(entry);
        add_resolution(&mut entry, resolution);
        return output.document("pointer", entry);
    }
    let base = entry.base.to_string();
    let offsets = entry.offsets_text();
    let names = std::iter::once(base).chain(offsets.split(',').map(str::to_owned));
    let rows = names
        .zip(&resolution.steps)
        .map(|(name, step)| [name, step.to_string()]);
    output.table(["STEP", "ADDRESS"], rows)?;
    output.line(match (resolution.target(), resolution.broken) {
        (Some(target), _) => format!("leads to {target}"),
        (None, Some(broken)) => format!("broken: {broken}"),
        (None, None) => String::new(),
    })
}
