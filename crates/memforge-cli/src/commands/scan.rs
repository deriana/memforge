use std::io::{BufRead, IsTerminal, Write};

use memforge_core::{Control, Error, MemoryRegion, Platform, ProcessMemory, RegionFilter, Result};
use memforge_scanner::{
    Comparison, Pattern, ScanOptions, ScanQuery, ScanSession, ScanStatistics, find_patterns,
};
use serde_json::{Value, json};

use crate::args::ScanArguments;
use crate::interrupt::cancellable;
use crate::json;
use crate::output::{Output, ProgressLine};

pub fn run(arguments: ScanArguments, platform: &dyn Platform, output: &mut Output) -> Result<()> {
    let comparison = Comparison::parse(arguments.data_type, &arguments.condition)?;
    let filter: RegionFilter = arguments.filter.into();
    let memory = platform.attach(arguments.pid)?;
    let memory = memory.as_ref();
    let regions = memforge_app::regions(memory, &filter)?;
    if !arguments.pattern.is_empty() {
        return patterns(
            memory,
            &regions,
            &arguments.pattern,
            arguments.limit,
            output,
        );
    }

    let query = ScanQuery {
        alignment: arguments.alignment,
        ..ScanQuery::new(arguments.data_type, comparison)
    };
    let mut line = ProgressLine::new("scanning", Some("matches"), output);
    let mut session = cancellable(|token| {
        let mut update = |progress| line.update(progress);
        let mut control = Control::new(token).with_progress(&mut update);
        ScanSession::start(
            memory,
            &regions,
            &query,
            &ScanOptions::default(),
            &mut control,
        )
    })?;
    drop(line);
    print(&session, &query.comparison, arguments.limit, output)?;
    if arguments.interactive {
        narrow_down(
            &mut session,
            memory,
            query.comparison,
            arguments.limit,
            output,
        )?;
    }
    Ok(())
}

/// Reads further conditions from the standard input.
fn narrow_down(
    session: &mut ScanSession,
    memory: &dyn ProcessMemory,
    mut latest: Comparison,
    limit: usize,
    output: &mut Output,
) -> Result<()> {
    let input = std::io::stdin();
    let by_hand = input.is_terminal();
    let mut lines = input.lock().lines();
    loop {
        output.finish()?;
        if by_hand && !output.is_json() {
            eprint!("next condition, list or quit> ");
            let _ = std::io::stderr().flush();
        }
        let Some(line) = lines.next() else {
            return Ok(());
        };
        let line = line.map_err(|error| Error::os("read the next condition", error))?;
        let result = match line.trim() {
            "" => continue,
            "quit" | "exit" | "q" => return Ok(()),
            "list" => print(session, &latest, limit, output),
            text => Comparison::parse(session.data_type(), text).and_then(|comparison| {
                next(session, memory, &comparison, output)?;
                latest = comparison;
                print(session, &latest, limit, output)
            }),
        };
        match result {
            // A person can try again, while a script has to notice.
            Err(error) if by_hand => output.error(&error),
            result => result?,
        }
    }
}

fn next(
    session: &mut ScanSession,
    memory: &dyn ProcessMemory,
    comparison: &Comparison,
    output: &Output,
) -> Result<()> {
    let mut line = ProgressLine::new("scanning", Some("matches"), output);
    cancellable(|token| {
        let mut update = |progress| line.update(progress);
        session.next(
            memory,
            comparison,
            &mut Control::new(token).with_progress(&mut update),
        )
    })
}

fn print(
    session: &ScanSession,
    comparison: &Comparison,
    limit: usize,
    output: &mut Output,
) -> Result<()> {
    let results = session.results().take(limit);
    if output.is_json() {
        let results: Vec<Value> = results
            .map(|result| {
                json!({ "address": result.address.to_string(), "value": result.value.to_string() })
            })
            .collect();
        let data = json!({
            "pid": session.process().pid.get(),
            "type": session.data_type().name(),
            "condition": comparison.to_string(),
            "stage": session.stage(),
            "count": session.count(),
            "truncated": session.is_truncated(),
            "statistics": json::statistics(session.statistics()),
            "results": results,
        });
        return output.document("scan", data);
    }
    let rows = results.map(|result| [result.address.to_string(), result.value.to_string()]);
    output.table(["ADDRESS", "VALUE"], rows)?;
    summary(
        session.count(),
        limit,
        session.is_truncated(),
        session.statistics(),
        output,
    )
}

fn patterns(
    memory: &dyn ProcessMemory,
    regions: &[MemoryRegion],
    patterns: &[Pattern],
    limit: usize,
    output: &mut Output,
) -> Result<()> {
    let mut line = ProgressLine::new("scanning", Some("matches"), output);
    let scan = cancellable(|token| {
        let mut update = |progress| line.update(progress);
        let mut control = Control::new(token).with_progress(&mut update);
        find_patterns(
            memory,
            regions,
            patterns,
            &ScanOptions::default(),
            &mut control,
        )
    })?;
    drop(line);
    let found = scan.matches.iter().take(limit).map(|found| {
        let region = regions
            .iter()
            .find(|region| region.range.contains(found.address));
        let name = region.and_then(MemoryRegion::name);
        (found, patterns[found.pattern].to_string(), name)
    });
    if output.is_json() {
        let results: Vec<Value> = found
            .map(|(found, pattern, name)| {
                json!({
                    "address": found.address.to_string(),
                    "region_offset": found.region_offset,
                    "region": name,
                    "pattern": pattern,
                })
            })
            .collect();
        let data = json!({
            "pid": memory.process().pid.get(),
            "count": scan.matches.len(),
            "truncated": scan.truncated,
            "statistics": json::statistics(scan.statistics),
            "results": results,
        });
        return output.document("pattern_scan", data);
    }
    let rows = found.map(|(found, pattern, name)| {
        [
            found.address.to_string(),
            format!("+{:#x}", found.region_offset),
            pattern,
            name.unwrap_or("-").into(),
        ]
    });
    output.table(["ADDRESS", "OFFSET", "PATTERN", "REGION"], rows)?;
    let count = scan.matches.len() as u64;
    summary(count, limit, scan.truncated, scan.statistics, output)
}

fn summary(
    count: u64,
    limit: usize,
    truncated: bool,
    statistics: ScanStatistics,
    output: &mut Output,
) -> Result<()> {
    let shown = if count > limit as u64 {
        format!(", the first {limit} are shown")
    } else {
        String::new()
    };
    output.line(format_args!(
        "{count} found in {} ({:.1?}){shown}",
        memforge_app::format_size(statistics.bytes_read),
        statistics.duration
    ))?;
    if truncated {
        output.line("The scan stopped at the match limit, so results are missing.")?;
    }
    if statistics.bytes_unreadable > 0 {
        let size = memforge_app::format_size(statistics.bytes_unreadable);
        output.line(format_args!("{size} could not be read."))?;
    }
    Ok(())
}
