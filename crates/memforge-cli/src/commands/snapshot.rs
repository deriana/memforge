use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use memforge_app::{
    default_snapshot_name, format_size, format_timestamp, save_snapshot, selected_bytes,
};
use memforge_core::{
    AddressRange, Control, Error, IdentityMatch, Platform, ProcessId, RegionFilter, Result,
};
use memforge_snapshot::{
    CaptureOptions, CompareOptions, SnapshotInfo, compare, extract, open_snapshot,
    write_private_file,
};
use serde_json::json;

use super::optional;
use super::process::describe_regions;
use super::region_table;
use crate::args::SnapshotCommand;
use crate::interrupt::cancellable;
use crate::json;
use crate::output::{Output, ProgressLine};

pub fn run(command: SnapshotCommand, platform: &dyn Platform, output: &mut Output) -> Result<()> {
    match command {
        SnapshotCommand::Create {
            pid,
            output: path,
            yes,
            force,
            no_compression,
            max_size,
            filter,
        } => {
            let options = CaptureOptions {
                compress: !no_compression,
                max_bytes: max_size,
            };
            let file = Destination { path, force, yes };
            create(pid, &filter.into(), &options, file, platform, output)
        }
        SnapshotCommand::Inspect { file, regions } => inspect(&file, regions, output),
        SnapshotCommand::Compare {
            old,
            new,
            range,
            limit,
        } => {
            let options = CompareOptions {
                range,
                max_changes: limit,
            };
            differences(&old, &new, &options, output)
        }
        SnapshotCommand::Export {
            file,
            range,
            output: path,
            force,
        } => export(&file, range, &path, force, output),
    }
}

struct Destination {
    path: Option<PathBuf>,
    force: bool,
    yes: bool,
}

fn create(
    pid: ProcessId,
    filter: &RegionFilter,
    options: &CaptureOptions,
    file: Destination,
    platform: &dyn Platform,
    output: &mut Output,
) -> Result<()> {
    let memory = platform.attach(pid)?;
    let memory = memory.as_ref();
    let regions = memforge_app::regions(memory, filter)?;
    let path = file.path.unwrap_or_else(|| {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        default_snapshot_name(pid, now.map_or(0, |time| time.as_secs())).into()
    });
    if !file.yes {
        confirm(&format!(
            "This copies {} from {} to {}.\n\
             The file can contain passwords and other secrets, and it is not encrypted.",
            format_size(selected_bytes(&regions)),
            memforge_app::printable(&memory.process().identity().to_string()),
            path.display()
        ))?;
    }
    let mut line = ProgressLine::new("capturing", None, output);
    let summary = cancellable(|token| {
        let mut update = |progress| line.update(progress);
        let mut control = Control::new(token).with_progress(&mut update);
        save_snapshot(memory, &regions, options, &path, file.force, &mut control)
    })?;
    drop(line);
    let size = std::fs::metadata(&path)
        .map_err(|error| Error::os(format!("read {}", path.display()), error))?
        .len();
    if output.is_json() {
        let data = json!({
            "file": path.to_string_lossy(),
            "file_size": size,
            "bytes_unreadable": summary.bytes_unreadable,
            "snapshot": json::snapshot(&summary.info, false),
        });
        return output.document("snapshot_created", data);
    }
    output.line(format_args!(
        "saved {} of memory to {} ({})",
        format_size(summary.info.captured_bytes),
        path.display(),
        format_size(size)
    ))?;
    if summary.bytes_unreadable > 0 {
        let size = format_size(summary.bytes_unreadable);
        output.line(format_args!("{size} could not be read."))?;
    }
    Ok(())
}

fn confirm(question: &str) -> Result<()> {
    if !std::io::stdin().is_terminal() {
        return Err(Error::InvalidInput(
            "saving memory to a file has to be confirmed; add --yes to do so in a script".into(),
        ));
    }
    eprint!("{question}\nContinue? [y/N] ");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    std::io::stdin()
        .read_line(&mut answer)
        .map_err(|error| Error::os("read the answer", error))?;
    if matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
        Ok(())
    } else {
        Err(Error::Cancelled)
    }
}

fn inspect(path: &Path, with_regions: bool, output: &mut Output) -> Result<()> {
    let reader = open_snapshot(path)?;
    let mut line = ProgressLine::new("verifying", None, output);
    let info = cancellable(|token| {
        let mut update = |progress| line.update(progress);
        reader.verify(&mut Control::new(token).with_progress(&mut update))
    })?;
    drop(line);
    if output.is_json() {
        return output.document("snapshot", json::snapshot(&info, with_regions));
    }
    let metadata = &info.metadata;
    output.field("Process", metadata.process.identity())?;
    output.field("Path", optional(metadata.process.path.as_deref()))?;
    output.field("Architecture", optional(metadata.process.architecture))?;
    output.field("System", &metadata.operating_system)?;
    output.field("Captured", format_timestamp(metadata.timestamp))?;
    output.field("Regions", metadata.captured_regions.len())?;
    output.field("Memory", format_size(info.captured_bytes))?;
    output.field("Format", format!("version {}", metadata.format_version))?;
    output.field(
        "Integrity",
        format!("intact, SHA-256 {}", info.integrity_hash),
    )?;
    if with_regions {
        output.line("")?;
        region_table(&metadata.captured_regions, output)?;
    }
    Ok(())
}

fn differences(
    old: &Path,
    new: &Path,
    options: &CompareOptions,
    output: &mut Output,
) -> Result<()> {
    let (old, new) = (open_snapshot(old)?, open_snapshot(new)?);
    let mut line = ProgressLine::new("comparing", Some("changes"), output);
    let result = cancellable(|token| {
        let mut update = |progress| line.update(progress);
        let mut control = Control::new(token).with_progress(&mut update);
        compare(old, new, options, &mut control)
    })?;
    drop(line);
    if output.is_json() {
        return output.document("comparison", json::comparison(&result));
    }
    let describe = |info: &SnapshotInfo| {
        let time = format_timestamp(info.metadata.timestamp);
        format!("{}, {time}", info.metadata.process.identity())
    };
    output.field("Old", describe(&result.old))?;
    output.field("New", describe(&result.new))?;
    match result.process {
        IdentityMatch::Same => {}
        IdentityMatch::Different => {
            output.line("The snapshots show different runs, so addresses may not correspond.")?;
        }
        IdentityMatch::Unverifiable => {
            output.line("It is unknown whether the snapshots show the same run.")?;
        }
    }
    output.field("Changed", format_size(result.bytes_changed))?;
    output.field("Unchanged", format_size(result.bytes_unchanged()))?;
    output.field("Only in old", format_size(result.bytes_only_in_old))?;
    output.field("Only in new", format_size(result.bytes_only_in_new))?;
    if !result.regions.is_empty() {
        output.line("")?;
        output.line("Regions:")?;
        describe_regions(&result.regions, output)?;
    }
    if result.change_count > 0 {
        output.line("")?;
        let bytes = |shown: &[u8], range: AddressRange| {
            let more = if range.size() > shown.len() as u64 {
                "…"
            } else {
                ""
            };
            format!("{}{more}", json::hex(shown))
        };
        let rows = result.changes.iter().map(|change| {
            [
                change.range.start().to_string(),
                change.range.size().to_string(),
                bytes(&change.old, change.range),
                bytes(&change.new, change.range),
            ]
        });
        output.table(["ADDRESS", "BYTES", "OLD", "NEW"], rows)?;
        let shown = result.changes.len() as u64;
        if shown < result.change_count {
            output.line(format_args!(
                "{} changes, the first {shown} are shown",
                result.change_count
            ))?;
        }
    }
    Ok(())
}

fn export(
    file: &Path,
    range: AddressRange,
    path: &Path,
    force: bool,
    output: &mut Output,
) -> Result<()> {
    let reader = open_snapshot(file)?;
    let mut line = ProgressLine::new("exporting", None, output);
    cancellable(|token| {
        let mut update = |progress| line.update(progress);
        let mut control = Control::new(token).with_progress(&mut update);
        write_private_file(path, force, |out| extract(reader, range, out, &mut control))
    })?;
    drop(line);
    if output.is_json() {
        let data = json!({ "file": path.to_string_lossy(), "file_size": range.size() });
        return output.document("exported", data);
    }
    let size = format_size(range.size());
    output.line(format_args!("wrote {size} to {}", path.display()))
}
