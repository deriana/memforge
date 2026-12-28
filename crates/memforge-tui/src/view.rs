//! Drawing.
//!
//! Only the 16 basic colors are used, which follow the theme of the terminal.
//! No information is given by color alone.

use std::time::{SystemTime, UNIX_EPOCH};

use memforge_app::{format_protection, format_size, format_timestamp, hex_line, printable};
use memforge_core::{IdentityMatch, MemoryAddress, MemoryDataType, Support, Value};
use memforge_freeze::{FreezeEntry, FreezeStatus};
use memforge_monitor::{Watch, WatchStatus};
use memforge_snapshot::SnapshotComparison;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Gauge, Paragraph, Row, Table, Tabs, Wrap};

use crate::app::{App, Field, Pending, PendingWrite, Screen};
use crate::list::Selection;

/// Below this width, columns that matter less are left out.
const WIDE: u16 = 100;

pub fn draw(frame: &mut Frame, app: &mut App) {
    let [tabs, header, body, status, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    let titles = Screen::ALL.map(|screen| {
        let title = if frame.area().width >= WIDE {
            screen.title()
        } else {
            screen.short_title()
        };
        format!("{} {title}", screen.index() + 1)
    });
    let selected = Style::new().add_modifier(Modifier::REVERSED);
    frame.render_widget(
        Tabs::new(titles)
            .select(app.screen.index())
            // All of them fit 80 columns this way.
            .padding("", "")
            .divider(" ")
            .highlight_style(selected),
        tabs,
    );
    frame.render_widget(target_line(app), header);
    match app.screen {
        Screen::Processes => processes(frame, body, app),
        Screen::Memory => memory(frame, body, app),
        Screen::Scanner => scanner(frame, body, app),
        Screen::Freeze => freeze(frame, body, app),
        Screen::Pointers => pointers(frame, body, app),
        Screen::Monitor => monitor(frame, body, app),
        Screen::Snapshots => snapshots(frame, body, app),
        Screen::Capabilities => capabilities(frame, body, app),
        Screen::Settings => settings(frame, body, app),
    }
    status_line(frame, status, app);
    frame.render_widget(Line::from(key_hints(app)).style(dim()), keys);

    if app.help {
        popup(frame, "Help", HELP);
    }
    match &app.pending {
        Some(Pending::Write(write)) => {
            let what = "This changes";
            popup(frame, "Change memory", &question(what, "", write));
        }
        Some(Pending::Freeze(write) | Pending::Refreeze(_, write)) => {
            let until = "\nand keeps it there until you turn that off, detach or quit";
            popup(
                frame,
                "Freeze a value",
                &question("This sets", until, write),
            );
        }
        Some(Pending::Protect(plan)) => {
            // All parts are in one region, so they had the same protection.
            let before = plan.parts.first().map(|part| part.before.to_string());
            let text = format!(
                "This changes the protection of {} at {}\n\n\
                 now:       {}\nrequested: {}\n\n\
                 It is restored when you press u, detach or quit. A process that \
                 uses memory in a way that is not allowed crashes.\n\n\
                 Press y to continue or any other key to cancel.",
                format_size(plan.range.size()),
                plan.range.start(),
                before.unwrap_or_default(),
                plan.requested
            );
            popup(frame, "Change the protection", &text);
        }
        Some(pending @ (Pending::Replace(path) | Pending::ReplaceResults(path))) => {
            let text = format!(
                "{}\nexists already.\n\nPress y to replace it or any other key to cancel.",
                printable(&path.to_string_lossy())
            );
            let title = match pending {
                Pending::Replace(_) => "Save the pointer paths",
                _ => "Save the results",
            };
            popup(frame, title, &text);
        }
        Some(Pending::Snapshot(_)) | None => {}
    }
    if let Some(Pending::Snapshot(pending)) = &app.pending {
        let text = format!(
            "This copies {} of the regions on the memory screen to\n{}\n\n\
             The file can contain passwords and other secrets, and it is not \
             encrypted.\n\nPress y to continue or any other key to cancel.",
            format_size(pending.size),
            printable(&pending.path.to_string_lossy())
        );
        popup(frame, "Create a snapshot", &text);
    }
}

/// Asks whether to go ahead with a change.
fn question(what: &str, more: &str, write: &PendingWrite) -> String {
    let old = write.old.as_ref();
    let old = old.map_or_else(|| "an unknown value".into(), ToString::to_string);
    format!(
        "{what} the {} at {}\nfrom {old} to {}{more}\n\n\
         A wrong change can crash the process or damage its data.\n\n\
         Press y to continue or any other key to cancel.",
        write.new.data_type(),
        write.address,
        write.new
    )
}

const HELP: &str = "\
1-9, Tab      switch between screens
Arrows, PgUp, PgDn, Home, End   move
/             filter the list
Esc           cancel the running operation, or go back; q quits

Processes     Enter attach, x detach, s sort, r refresh
Memory        Enter edit, g go to an address or a pointer path,
              r w x p m o filter, c change the protection, u restore it
Editor        Arrows, t type, w change, f freeze, m monitor, p pointers
Scanner       t type, e condition, s scan, n new, S save, l load,
              Enter bytes, w change, f freeze, m monitor, p find pointers
Freeze        Space on or off, a all, e change value, i interval, d remove
Pointers      r follow, k keep this target, s save, l load, Enter bytes
Monitor       a add an address, n name, g group, i interval, d remove
Snapshots     c create, Enter verify, b set as base, d compare with base

Conditions    100   100 +- 0.5   > 5   <= 5   1..10   unknown
              increased   decreased   increased by 5   changed   unchanged
Bytes         48 8B ?? 0?

Press any key to close this help.";

fn dim() -> Style {
    Style::new().add_modifier(Modifier::DIM)
}

fn colored(app: &App, color: Color) -> Style {
    if app.settings.color {
        Style::new().fg(color)
    } else {
        Style::new()
    }
}

fn target_line(app: &App) -> Line<'static> {
    let Some(target) = &app.target else {
        return Line::styled("no process attached", dim());
    };
    let process = target.memory.process();
    let name = printable(&process.identity().to_string());
    let mut spans = vec![Span::raw("attached to "), Span::raw(name)];
    if let Some(architecture) = process.architecture {
        spans.push(Span::raw(format!(", {architecture}")));
    }
    if target.exited {
        spans.push(Span::styled(" (exited)", colored(app, Color::Red)));
    }
    let entries = app.freeze.engine.entries();
    let active = entries
        .iter()
        .filter(|entry| entry.enabled && entry.status != FreezeStatus::Exited)
        .count();
    if active > 0 {
        spans.push(Span::raw(format!(", {active} frozen")));
    }
    if !app.memory.changed.is_empty() && !target.exited {
        spans.push(Span::raw(", protection changed"));
    }
    Line::from(spans)
}

fn key_hints(app: &App) -> &'static str {
    if app.field.is_some() {
        return "Enter accept  Esc cancel";
    }
    match app.screen {
        Screen::Processes => "Enter attach  x detach  / filter  s sort  r refresh  ? help  q quit",
        Screen::Memory if app.memory.editor.is_some() => {
            "Arrows move  g go to  t type  w change  f freeze  m monitor  p paths  Esc back"
        }
        Screen::Memory => {
            "Enter edit  g go to  / filter  r w x p m o only  c protect  u restore  ? help"
        }
        Screen::Scanner => {
            "e edit  t type  s scan  n new  w change  f freeze  m monitor  p pointers  ? help"
        }
        Screen::Freeze => "Space on/off  a all  e value  i interval  d remove  ? help  q quit",
        Screen::Pointers => "r follow  k keep target  s save  l load  Enter bytes  ? help  q quit",
        Screen::Monitor => "a add  n name  g group  i interval  d remove  Enter bytes  ? help",
        Screen::Snapshots if app.snapshots.comparison.is_some() => "Up Down move  Esc back  ? help",
        Screen::Snapshots => "c create  Enter verify  b base  d compare  r refresh  ? help  q quit",
        Screen::Capabilities => "? help  q quit",
        Screen::Settings => "Left Right Space change  ? help  q quit",
    }
}

fn status_line(frame: &mut Frame, area: Rect, app: &App) {
    if let Some(task) = &app.task {
        let seconds = task.started.elapsed().as_secs_f64();
        let Some(progress) = task.progress else {
            let text = format!("{}… {seconds:.1} s", task.label);
            frame.render_widget(Line::from(text), area);
            return;
        };
        let ratio = progress.completed as f64 / progress.total.max(1) as f64;
        let label = format!(
            "{} {:.0}%, {} found, {seconds:.1} s, Esc cancels",
            task.label,
            ratio.min(1.0) * 100.0,
            progress.found
        );
        let gauge = Gauge::default()
            .ratio(ratio.clamp(0.0, 1.0))
            .label(label)
            .gauge_style(colored(app, Color::Blue));
        frame.render_widget(gauge, area);
    } else if let Some(status) = &app.status {
        let text = printable(&status.text);
        let line = if status.is_error {
            Line::styled(format!("Error: {text}"), colored(app, Color::Red))
        } else {
            Line::from(text)
        };
        // Reasons for a refusal can be long, and the end tells what to do.
        let width = usize::from(area.width).max(1);
        let lines = line.width().div_ceil(width).clamp(1, 4) as u16;
        let area = Rect {
            y: area.y.saturating_sub(lines - 1),
            height: lines.min(area.y + 1),
            ..area
        };
        frame.render_widget(Clear, area);
        frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: true }), area);
    }
}

fn popup(frame: &mut Frame, title: &str, text: &str) {
    let area = frame.area();
    let width = area.width.min(76);
    let inner = usize::from(width.saturating_sub(4)).max(1);
    let lines: usize = text
        .lines()
        .map(|line| line.chars().count().div_ceil(inner).max(1))
        .sum();
    let height = area.height.min(lines as u16 + 3);
    let area = Rect {
        x: (area.width - width) / 2,
        y: (area.height - height) / 2,
        width,
        height,
    };
    let block = Block::bordered()
        .title(title.to_owned())
        .padding(ratatui::widgets::Padding::horizontal(1));
    frame.render_widget(Clear, area);
    let paragraph = Paragraph::new(text.to_owned()).wrap(Wrap { trim: false });
    frame.render_widget(paragraph.block(block), area);
}

/// Draws the visible part of a list and marks the selected line.
fn table<const N: usize>(
    frame: &mut Frame,
    area: Rect,
    title: String,
    (headers, widths): ([&'static str; N], [Constraint; N]),
    len: usize,
    selection: &mut Selection,
    row: impl Fn(usize) -> [String; N],
) {
    // The border and the header take up three lines.
    let page = usize::from(area.height.saturating_sub(3));
    let rows = selection.window(len, page).map(|index| {
        let style = if index == selection.index {
            Style::new().add_modifier(Modifier::REVERSED)
        } else {
            Style::new()
        };
        Row::new(row(index).map(|cell| printable(&cell))).style(style)
    });
    let rows: Vec<Row> = rows.collect();
    let table = Table::new(rows, widths)
        .header(Row::new(headers).style(Style::new().add_modifier(Modifier::BOLD)))
        .block(Block::bordered().title(title));
    frame.render_widget(table, area);
}

/// Shows where the user is typing.
fn input(text: &str, active: bool) -> String {
    let text = printable(text);
    if active { format!("{text}▏") } else { text }
}

fn processes(frame: &mut Frame, area: Rect, app: &mut App) {
    let editing = app.field == Some(Field::ProcessFilter);
    let list = &mut app.processes;
    let mut title = format!("{} processes by {}", list.shown.len(), list.sort.name());
    if editing || !list.filter.is_empty() {
        title += &format!(", filter: {}", input(&list.filter, editing));
    }
    let wide = area.width >= WIDE;
    let hidden = Constraint::Length(0);
    let widths = [
        Constraint::Length(8),
        Constraint::Fill(2),
        Constraint::Length(8),
        Constraint::Length(10),
        if wide { Constraint::Length(20) } else { hidden },
        if wide { Constraint::Fill(4) } else { hidden },
    ];
    let headers = ["PID", "NAME", "ARCH", "ACCESS", "OWNER", "PATH"];
    let (shown, access) = (&list.shown, &list.access);
    let row = |index: usize| {
        let process = &shown[index];
        // Trying every process would look suspicious to security software.
        let access = match access.get(&process.pid) {
            Some(true) => "allowed",
            Some(false) => "denied",
            None => "not tried",
        };
        let owner = process.owner.clone();
        let architecture = process.architecture.map(|entry| entry.to_string());
        [
            process.pid.to_string(),
            process.name.clone(),
            architecture.unwrap_or_else(|| "-".into()),
            access.into(),
            owner.unwrap_or_else(|| "-".into()),
            process.path.clone().unwrap_or_else(|| "-".into()),
        ]
    };
    let selection = &mut list.selection;
    table(
        frame,
        area,
        title,
        (headers, widths),
        shown.len(),
        selection,
        row,
    );
}

fn memory(frame: &mut Frame, area: Rect, app: &mut App) {
    if app.memory.editor.is_some() {
        return editor(frame, area, app);
    }
    let editing = app.field == Some(Field::RegionFilter);
    let list = &mut app.memory;
    let filters = [
        (list.filter.readable, "readable"),
        (list.filter.writable, "writable"),
        (list.filter.executable, "executable"),
        (list.filter.private, "private"),
        (list.filter.module, "module"),
    ];
    let active: Vec<&str> = filters
        .iter()
        .filter_map(|(set, name)| set.then_some(*name))
        .collect();
    let mut title = format!("{} regions", list.shown.len());
    if !active.is_empty() {
        title += &format!(", only {}", active.join(" "));
    }
    if editing || !list.text.is_empty() {
        title += &format!(", filter: {}", input(&list.text, editing));
    }
    if let Some(permissions) = list.filter.permissions {
        title += &format!(", only {permissions}");
    }
    if app.field == Some(Field::Place) {
        title = format!("Go to: {}", input(&list.input, true));
    }
    if app.field == Some(Field::Protection) {
        title += &format!(", new protection: {}", input(&list.protection, true));
    }
    let wide = area.width >= WIDE;
    let widths = [
        Constraint::Length(18),
        Constraint::Length(10),
        // Room for "r-- was rw-" only if there is such a region.
        Constraint::Length(if list.changed.is_empty() { 9 } else { 11 }),
        Constraint::Length(if wide { 7 } else { 0 }),
        Constraint::Length(10),
        Constraint::Length(if wide { 10 } else { 0 }),
        Constraint::Length(if wide { 8 } else { 0 }),
        Constraint::Fill(1),
    ];
    let headers = [
        "ADDRESS", "SIZE", "PERM", "INITIAL", "TYPE", "STATE", "SHARING", "NAME",
    ];
    let (shown, changed) = (&list.shown, &list.changed);
    let row = |index: usize| {
        let region = &shown[index];
        let initial = region.initial_permissions;
        let earlier = changed
            .iter()
            .find(|part| part.range.intersection(region.range).is_some());
        [
            region.range.start().to_string(),
            format_size(region.range.size()),
            match earlier {
                Some(part) => format!("{} was {}", region.permissions, part.before),
                None => format_protection(region),
            },
            initial.map_or_else(|| "-".into(), |initial| initial.to_string()),
            region.memory_type.to_string(),
            region.state.to_string(),
            match region.shared {
                Some(true) => "shared".into(),
                Some(false) => "private".into(),
                None => "-".into(),
            },
            region.name().unwrap_or("-").into(),
        ]
    };
    let selection = &mut list.selection;
    table(
        frame,
        area,
        title,
        (headers, widths),
        shown.len(),
        selection,
        row,
    );
}

fn editor(frame: &mut Frame, area: Rect, app: &mut App) {
    let watch = app.edited();
    // Without the panel at least some bytes fit.
    let details = if area.height >= 10 { 6 } else { 0 };
    let [panel, area] =
        Layout::vertical([Constraint::Length(details), Constraint::Min(3)]).areas(area);
    let current = watch.as_ref().and_then(|watch| watch.current.clone());
    if let (Some(editor), Some(value)) = (&mut app.memory.editor, &current) {
        editor.rows = usize::from(area.height.saturating_sub(2));
        editor.update(editor.cursor, &value.to_bytes());
    }
    let Some(editor) = &app.memory.editor else {
        return;
    };
    let mut regions = app.memory.shown.iter();
    let mut place = editor.cursor.to_string();
    let region = regions.find(|region| region.range.contains(editor.cursor));
    if let Some(region) = region {
        place += &format!(", {}", format_protection(region));
        if let Some(name) = region.name() {
            place += &format!(", {}", printable(name));
        }
    }
    let typed = match app.field {
        Some(Field::Place) => "Go to:    ",
        Some(Field::EditedValue) => "New value:",
        Some(Field::EditedFreeze) => "Freeze at:",
        _ => "",
    };
    let value = current.as_ref().map(ToString::to_string);
    let value = value.unwrap_or_else(|| match &watch {
        Some(watch) if watch.status != WatchStatus::Starting => watch.status.to_string(),
        _ => editor
            .decode(editor.data_type)
            .map_or_else(|| "-".into(), |value| value.to_string()),
    });
    let others = [
        MemoryDataType::I8,
        MemoryDataType::I16,
        MemoryDataType::I32,
        MemoryDataType::F32,
        MemoryDataType::I64,
        MemoryDataType::F64,
    ];
    let others = others
        .into_iter()
        .filter(|data_type| *data_type != editor.data_type)
        .filter_map(|data_type| {
            // Plain numbers can have hundreds of digits.
            let value = match editor.decode(data_type)? {
                Value::F32(value) => format!("{value:.4e}"),
                Value::F64(value) => format!("{value:.4e}"),
                value => value.to_string(),
            };
            Some(format!("{data_type} {value}"))
        });
    let others: Vec<String> = others.collect();
    let lines = vec![
        Line::from(format!("Value:     {value} ({})", editor.data_type)),
        Line::from(format!("Also:      {}", others.join("  "))),
        Line::from(format!("Status:    {}", edit_status(app, watch.as_ref()))),
        if typed.is_empty() {
            Line::default()
        } else {
            Line::from(format!("{typed} {}", input(&app.memory.input, true)))
        },
    ];
    let block = Block::bordered().title(place);
    frame.render_widget(Paragraph::new(lines).block(block), panel);

    let title = format!("Bytes at {}", editor.address);
    let cursor = editor.cursor.offset_from(editor.address).unwrap_or(0) as usize;
    let marked = cursor..cursor + editor.len();
    let lines: Vec<Line> = (0..editor.address.get().wrapping_neg())
        .step_by(16)
        .zip(editor.bytes.chunks(16))
        .map(|(offset, bytes)| {
            let address = MemoryAddress::new(editor.address.get() + offset);
            let line = hex_line(address, bytes);
            let first = offset as usize;
            let start = marked.start.max(first);
            let end = marked.end.min(first + bytes.len());
            if start >= end {
                return Line::from(line);
            }
            // Two digits and a space for each byte. The line is ASCII.
            let numbers = address.to_string().len() + 2;
            let (start, end) = (
                numbers + (start - first) * 3,
                numbers + (end - first) * 3 - 1,
            );
            let selected = Style::new().add_modifier(Modifier::REVERSED);
            Line::from(vec![
                Span::raw(line[..start].to_owned()),
                Span::styled(line[start..end].to_owned(), selected),
                Span::raw(line[end..].to_owned()),
            ])
        })
        .collect();
    // Without borders at the sides a line fits 80 columns.
    let block = Block::new()
        .borders(Borders::TOP | Borders::BOTTOM)
        .title(title);
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// Whether the value under the cursor was changed, and by whom.
fn edit_status(app: &App, watch: Option<&Watch>) -> String {
    let Some(editor) = &app.memory.editor else {
        return String::new();
    };
    let entries = app.freeze.engine.entries();
    let frozen = entries
        .iter()
        .find(|entry| entry.enabled && entry.address == editor.cursor);
    if let Some(entry) = frozen {
        return format!("frozen at {}, {}", entry.value, entry.status);
    }
    let current = watch.and_then(|watch| watch.current.as_ref());
    let written = editor.written.as_ref();
    let same_type = |write: &&PendingWrite| {
        write.address == editor.cursor && write.new.data_type() == editor.data_type
    };
    if let Some(write) = written.filter(same_type) {
        let old = write.old.as_ref();
        let old = old.map_or_else(|| "an unknown value".into(), ToString::to_string);
        let end = match current {
            Some(current) if current.to_bytes() != write.new.to_bytes() => {
                ", but the process has replaced it"
            }
            _ => "",
        };
        return format!("you changed it from {old} to {}{end}", write.new);
    }
    match watch {
        Some(watch) if watch.changes > 0 => {
            let time = watch.changed.map(timestamp).unwrap_or_default();
            format!(
                "the process changed it {} times, last {time}",
                watch.changes
            )
        }
        _ => "not changed since you selected it".into(),
    }
}

fn scanner(frame: &mut Frame, area: Rect, app: &mut App) {
    let [form, results] = Layout::vertical([Constraint::Length(5), Constraint::Min(3)]).areas(area);
    let editing = app.field == Some(Field::Condition);
    let scanner = &mut app.scanner;
    let condition = if scanner.condition.is_empty() && !editing {
        "unknown".into()
    } else {
        input(&scanner.condition, editing)
    };
    let state = scanner.session.as_ref().map_or_else(
        || "no scan yet".into(),
        |session| {
            let statistics = session.statistics();
            let more = if session.is_truncated() {
                ", stopped at the match limit"
            } else {
                ""
            };
            format!(
                "scan {}: {} found in {} ({:.1?}){more}",
                session.stage(),
                session.count(),
                format_size(statistics.bytes_read),
                statistics.duration
            )
        },
    );
    let lines = vec![
        Line::from(format!("Type:      {}", scanner.data_type)),
        Line::from(format!("Condition: {condition}")),
        Line::from(match app.field {
            Some(Field::NewValue) => format!("New value: {}", input(&scanner.new_value, true)),
            Some(Field::FreezeValue) => {
                format!("Freeze at: {}", input(&app.freeze.input, true))
            }
            _ => format!("Status:    {state}"),
        }),
    ];
    let title = if scanner.session.is_some() {
        "Next scan"
    } else {
        "First scan"
    };
    let block = Block::bordered().title(title);
    frame.render_widget(Paragraph::new(lines).block(block), form);

    let list = &scanner.results;
    let row = |index: usize| {
        let result = &list[index];
        [result.address.to_string(), result.value.to_string()]
    };
    let total = scanner.session.as_ref().map_or(0, |entry| entry.count());
    let title = if total > list.len() as u64 {
        format!("The first {} results", list.len())
    } else {
        "Results".into()
    };
    let widths = [Constraint::Length(18), Constraint::Fill(1)];
    let headers = ["ADDRESS", "VALUE"];
    let selection = &mut scanner.selection;
    table(
        frame,
        results,
        title,
        (headers, widths),
        list.len(),
        selection,
        row,
    );
}

fn freeze(frame: &mut Frame, area: Rect, app: &mut App) {
    let entries = app.freeze.engine.entries();
    let reason = entries
        .get(app.freeze.selection.index)
        .filter(|entry| matches!(entry.status, FreezeStatus::Failed(_)))
        .map(|entry| {
            format!(
                "Entry {} {}",
                entry.id,
                printable(&entry.status.to_string())
            )
        });
    // The reason for a failure does not fit into the list.
    let details = if reason.is_some() { 5 } else { 0 };
    let [area, below] =
        Layout::vertical([Constraint::Min(3), Constraint::Length(details)]).areas(area);
    if let Some(reason) = reason {
        let paragraph = Paragraph::new(reason).wrap(Wrap { trim: true });
        frame.render_widget(paragraph.block(Block::bordered()), below);
    }

    let mut title = if entries.is_empty() {
        "No frozen values; press f on a scan result".into()
    } else {
        format!("{} frozen values", entries.len())
    };
    let typed = match app.field {
        Some(Field::FrozenValue) => "new value",
        Some(Field::Interval) => "interval in ms",
        _ => "",
    };
    if !typed.is_empty() {
        title += &format!(", {typed}: {}", input(&app.freeze.input, true));
    }
    let widths = [
        Constraint::Length(4),
        Constraint::Length(18),
        Constraint::Length(5),
        Constraint::Fill(1),
        Constraint::Fill(1),
        Constraint::Length(9),
        Constraint::Length(if area.width >= WIDE { 8 } else { 0 }),
        Constraint::Length(8),
    ];
    let headers = [
        "ID",
        "ADDRESS",
        "TYPE",
        "FROZEN AT",
        "CURRENT",
        "INTERVAL",
        "WRITES",
        "STATUS",
    ];
    let row = |index: usize| {
        let entry: &FreezeEntry = &entries[index];
        let current = entry.current.as_ref();
        [
            entry.id.to_string(),
            entry.address.to_string(),
            entry.value.data_type().to_string(),
            entry.value.to_string(),
            current.map_or_else(|| "-".into(), ToString::to_string),
            format!("{} ms", entry.interval.as_millis()),
            entry.writes.to_string(),
            match &entry.status {
                FreezeStatus::Failed(_) => "failed".into(),
                status => status.to_string(),
            },
        ]
    };
    let selection = &mut app.freeze.selection;
    table(
        frame,
        area,
        title,
        (headers, widths),
        entries.len(),
        selection,
        row,
    );
}

fn pointers(frame: &mut Frame, area: Rect, app: &mut App) {
    let list = &mut app.pointers;
    let count = list.paths.len();
    let mut title = match list.common {
        _ if count == 0 => "No pointer paths; press p on a scan result, or l".into(),
        Some((target, common)) => format!("{common} of {count} paths lead to {target}"),
        None => format!("{count} paths"),
    };
    if list.truncated {
        title += ", stopped at a limit";
    }
    let widths = [
        Constraint::Fill(3),
        Constraint::Fill(2),
        Constraint::Length(5),
        Constraint::Length(18),
        Constraint::Length(if area.width >= WIDE { 40 } else { 11 }),
    ];
    let headers = ["BASE", "OFFSETS", "DEPTH", "TARGET", "STATUS"];
    let paths = &list.paths;
    let row = |index: usize| {
        let (path, resolution) = &paths[index];
        let target = resolution.as_ref().and_then(|entry| entry.target());
        let status = match resolution {
            None => "not checked".into(),
            Some(entry) => entry
                .broken
                .map_or_else(|| "valid".into(), |broken| format!("broken: {broken}")),
        };
        [
            path.base.to_string(),
            path.offsets_text(),
            path.depth().to_string(),
            target.map_or_else(|| "-".into(), |target| target.to_string()),
            status,
        ]
    };
    let selection = &mut list.selection;
    table(frame, area, title, (headers, widths), count, selection, row);
}

/// Date and time of day, both in UTC.
fn timestamp(time: SystemTime) -> String {
    let time = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    format_timestamp(time.as_secs())
}

fn monitor(frame: &mut Frame, area: Rect, app: &mut App) {
    let watches = app.monitor.engine.watches();
    let count = watches.len();
    let selection = &mut app.monitor.selection;
    let selected = watches.get(selection.index.min(count.saturating_sub(1)));
    // Only if enough of the list is left.
    let details = if count > 0 && area.height >= 16 { 9 } else { 0 };
    let [area, below] =
        Layout::vertical([Constraint::Min(3), Constraint::Length(details)]).areas(area);
    if let Some(watch) = selected.filter(|_| details > 0) {
        let updated = watch.updated.map(timestamp);
        let title = format!(
            "{} {}, last read {}",
            watch.address,
            watch.status,
            updated.unwrap_or_else(|| "never".into())
        );
        let changes = app.monitor.engine.changes_after(watch.id, 0);
        let lines: Vec<Line> = changes
            .iter()
            .rev()
            .map(|change| {
                let time = timestamp(change.time);
                Line::from(format!("{time}  {} -> {}", change.old, change.new))
            })
            .collect();
        let block = Block::bordered().title(printable(&title));
        frame.render_widget(Paragraph::new(lines).block(block), below);
    }

    let mut title = if count == 0 {
        "No watched values; press a here or m on a scan result".into()
    } else {
        format!("{count} watched values")
    };
    let typed = match app.field {
        Some(Field::WatchPlace) => "address and type",
        Some(Field::WatchName) => "name",
        Some(Field::WatchGroup) => "group",
        Some(Field::WatchInterval) => "interval in ms",
        _ => "",
    };
    if !typed.is_empty() {
        title = format!("New {typed}: {}", input(&app.monitor.input, true));
    }
    let wide = area.width >= WIDE;
    let widths = [
        Constraint::Fill(2),
        Constraint::Fill(3),
        Constraint::Length(18),
        Constraint::Length(5),
        Constraint::Fill(3),
        Constraint::Fill(3),
        Constraint::Length(7),
        Constraint::Length(if wide { 9 } else { 0 }),
        Constraint::Length(if wide { 23 } else { 0 }),
    ];
    let headers = [
        "GROUP",
        "NAME",
        "ADDRESS",
        "TYPE",
        "CURRENT",
        "PREVIOUS",
        "CHANGES",
        "INTERVAL",
        "LAST CHANGE",
    ];
    let row = |index: usize| {
        let watch: &Watch = &watches[index];
        let previous = watch.previous.as_ref();
        [
            watch.group.clone(),
            watch.name.clone(),
            watch.address.to_string(),
            watch.data_type.to_string(),
            match (&watch.status, &watch.current) {
                (WatchStatus::Failed(_), _) => "failed".into(),
                (_, Some(value)) => value.to_string(),
                (status, None) => status.to_string(),
            },
            previous.map_or_else(|| "-".into(), ToString::to_string),
            watch.changes.to_string(),
            format!("{} ms", watch.interval.as_millis()),
            watch.changed.map_or_else(|| "-".into(), timestamp),
        ]
    };
    table(frame, area, title, (headers, widths), count, selection, row);
}

fn snapshots(frame: &mut Frame, area: Rect, app: &mut App) {
    if let Some(result) = &app.snapshots.comparison {
        comparison(frame, area, result, &mut app.snapshots.changes);
        return;
    }
    let list = &mut app.snapshots;
    let folder = printable(&app.folder.to_string_lossy());
    let title = format!("{} snapshots in {folder}", list.files.len());
    let wide = area.width >= WIDE;
    let widths = [
        Constraint::Fill(2),
        Constraint::Length(if wide { 23 } else { 0 }),
        Constraint::Fill(1),
        Constraint::Length(8),
        Constraint::Length(10),
        Constraint::Length(13),
    ];
    let headers = [
        "NAME",
        "CAPTURED",
        "PROCESS",
        "REGIONS",
        "SIZE",
        "INTEGRITY",
    ];
    let (files, intact, base) = (&list.files, &list.intact, &list.base);
    let row = |index: usize| {
        let file = &files[index];
        let mark = if base.as_ref() == Some(&file.path) {
            "base: "
        } else {
            ""
        };
        let name = file.path.file_name().unwrap_or_default().to_string_lossy();
        let name = format!("{mark}{name}");
        let size = format_size(file.size);
        match &file.metadata {
            Ok(metadata) => [
                name,
                format_timestamp(metadata.timestamp),
                metadata.process.identity().to_string(),
                metadata.captured_regions.len().to_string(),
                size,
                match intact.get(&file.path) {
                    Some(true) => "intact",
                    Some(false) => "damaged",
                    None => "not verified",
                }
                .into(),
            ],
            Err(error) => {
                let reason = error.to_string();
                [
                    name,
                    "-".into(),
                    reason,
                    "-".into(),
                    size,
                    "unusable".into(),
                ]
            }
        }
    };
    let selection = &mut list.selection;
    table(
        frame,
        area,
        title,
        (headers, widths),
        files.len(),
        selection,
        row,
    );
}

fn comparison(
    frame: &mut Frame,
    area: Rect,
    result: &SnapshotComparison,
    selection: &mut Selection,
) {
    let [summary, changes] =
        Layout::vertical([Constraint::Length(5), Constraint::Min(3)]).areas(area);
    let process = match result.process {
        IdentityMatch::Same => "the same run of the process",
        IdentityMatch::Different => "different runs, so addresses may not correspond",
        IdentityMatch::Unverifiable => "possibly different runs",
    };
    let regions = &result.regions;
    let lines = vec![
        Line::from(format!(
            "Bytes:   {} changed, {} unchanged, {} only in the base, {} only in the other",
            result.bytes_changed,
            result.bytes_unchanged(),
            result.bytes_only_in_old,
            result.bytes_only_in_new
        )),
        Line::from(format!(
            "Regions: {} added, {} removed, {} altered",
            regions.added.len(),
            regions.removed.len(),
            regions.altered.len()
        )),
        Line::from(format!("Process: {process}")),
    ];
    let block = Block::bordered().title("Comparison");
    frame.render_widget(Paragraph::new(lines).block(block), summary);

    let list = &result.changes;
    let row = |index: usize| {
        let change = &list[index];
        let hex = |bytes: &[u8]| {
            let bytes: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
            bytes
        };
        [
            change.range.start().to_string(),
            change.range.size().to_string(),
            hex(&change.old),
            hex(&change.new),
        ]
    };
    let title = format!("{} changes, {} listed", result.change_count, list.len());
    let widths = [
        Constraint::Length(18),
        Constraint::Length(8),
        Constraint::Fill(1),
        Constraint::Fill(1),
    ];
    let headers = ["ADDRESS", "BYTES", "OLD", "NEW"];
    table(
        frame,
        changes,
        title,
        (headers, widths),
        list.len(),
        selection,
        row,
    );
}

fn capabilities(frame: &mut Frame, area: Rect, app: &App) {
    let mut lines = Vec::new();
    for (capability, support) in app.capabilities.iter() {
        let (status, color, detail) = match support {
            Support::Available { backend } => ("available", Color::Green, backend.clone()),
            Support::Restricted { backend, condition } => {
                let detail = format!("{backend}: {condition}");
                ("restricted", Color::Yellow, detail)
            }
            Support::Unsupported { reason } => ("unsupported", Color::Red, reason.clone()),
        };
        lines.push(Line::from(vec![
            Span::raw(format!("{capability}: ")),
            Span::styled(status, colored(app, color)),
        ]));
        lines.push(Line::from(format!("  {}", printable(&detail))));
    }
    let title = format!("Capabilities on {}", printable(app.capabilities.platform()));
    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false });
    frame.render_widget(paragraph.block(Block::bordered().title(title)), area);
}

fn settings(frame: &mut Frame, area: Rect, app: &mut App) {
    let entries = app.settings.entries();
    let row = |index: usize| {
        let (name, value) = &entries[index];
        [(*name).into(), value.clone()]
    };
    let title = "Settings, until MemForge is closed".to_owned();
    let widths = [Constraint::Length(30), Constraint::Fill(1)];
    let selection = &mut app.settings.selection;
    table(
        frame,
        area,
        title,
        (["SETTING", "VALUE"], widths),
        entries.len(),
        selection,
        row,
    );
}
