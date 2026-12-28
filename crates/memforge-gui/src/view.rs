//! How the window looks.

use std::time::Duration;

use eframe::egui::{
    self, Align, CentralPanel, Checkbox, ComboBox, Context, Key, Layout, ProgressBar, Response,
    RichText, ScrollArea, TextEdit, TextStyle, TopBottomPanel, Ui,
};
use memforge_app::printable;
use memforge_core::{MemoryDataType, Value};
use memforge_freeze::FreezeStatus;

use crate::app::{App, FEW, Focus, MAX_SHOWN, Search};

const WHOLE: MemoryDataType = MemoryDataType::I32;
const DECIMAL: MemoryDataType = MemoryDataType::F32;

/// Types that are rarely needed, with what they are good for.
const OTHER_TYPES: [(MemoryDataType, &str); 8] = [
    (MemoryDataType::I64, "Large whole number (8 bytes)"),
    (MemoryDataType::F64, "Precise decimal number (8 bytes)"),
    (MemoryDataType::I16, "Small whole number (2 bytes)"),
    (MemoryDataType::U8, "Tiny whole number, 0 to 255 (1 byte)"),
    (MemoryDataType::U16, "Unsigned, 2 bytes"),
    (MemoryDataType::U32, "Unsigned, 4 bytes"),
    (MemoryDataType::U64, "Unsigned, 8 bytes"),
    (MemoryDataType::I8, "Signed, 1 byte"),
];

pub fn set_style(context: &Context) {
    context.all_styles_mut(|style| {
        for (text_style, font) in &mut style.text_styles {
            font.size = match text_style {
                TextStyle::Heading => 22.0,
                TextStyle::Small => 12.0,
                _ => 15.0,
            };
        }
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size.y = 28.0;
    });
}

pub fn draw(app: &mut App, context: &Context) {
    app.update();
    // Live values and the list of programs change without any input.
    context.request_repaint_after(Duration::from_millis(if app.job.is_some() {
        100
    } else {
        250
    }));
    message(app, context);
    if app.target.is_none() {
        programs(app, context);
        return;
    }
    program_bar(app, context);
    saved(app, context);
    frozen(app, context);
    change(app, context);
    CentralPanel::default().show(context, |ui| {
        search(app, ui);
        matches(app, ui);
    });
}

fn message(app: &App, context: &Context) {
    let Some(message) = &app.message else {
        return;
    };
    TopBottomPanel::bottom("message").show(context, |ui| {
        ui.add_space(4.0);
        let text = RichText::new(&message.text);
        ui.label(if message.is_error {
            text.color(ui.visuals().error_fg_color)
        } else {
            text
        });
        ui.add_space(4.0);
    });
}

fn programs(app: &mut App, context: &Context) {
    CentralPanel::default().show(context, |ui| {
        ui.heading("Which program?");
        ui.label("Start it first. The ones that were started last are at the top.");
        let mut chosen = None;
        ui.horizontal(|ui| {
            let edit = TextEdit::singleline(&mut app.filter).hint_text("Type a name");
            let field = ui.add(edit.desired_width(280.0));
            if entered(&field, ui) {
                chosen = app.listed_processes().first().map(|process| process.pid);
            }
            // There is nothing else to type into.
            if ui.memory(|memory| memory.focused().is_none()) {
                field.request_focus();
            }
            ui.checkbox(&mut app.show_all, "Show protected ones too");
        });
        ui.separator();
        let processes = app.listed_processes();
        if processes.is_empty() {
            ui.label(if app.processes.is_empty() {
                "Loading…"
            } else {
                "No program with this name is running."
            });
        }
        let height = ui.spacing().interact_size.y;
        ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            height,
            processes.len(),
            |ui, rows| {
                ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| {
                    for process in &processes[rows] {
                        let text = format!("{}   ({})", printable(&process.name), process.pid);
                        if ui.selectable_label(false, text).clicked() {
                            chosen = Some(process.pid);
                        }
                    }
                });
            },
        );
        if let Some(pid) = chosen {
            app.attach(pid);
        }
    });
}

fn program_bar(app: &mut App, context: &Context) {
    TopBottomPanel::top("program").show(context, |ui| {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let Some(target) = &app.target else {
                return;
            };
            ui.label(RichText::new(printable(&target.process.name)).strong());
            if !target.is_running() {
                let color = ui.visuals().error_fg_color;
                ui.colored_label(color, "was closed. Its matches are of no use anymore.");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(app.job.is_none(), |ui| {
                    if ui.button("Other program").clicked() {
                        app.leave();
                    }
                    if app.target.is_some()
                        && app.adding.is_none()
                        && ui
                            .button("Add a path")
                            .on_hover_text("For a pointer path that you already know")
                            .clicked()
                    {
                        app.start_path();
                    }
                });
            });
        });
        ui.add_space(4.0);
    });
}

fn search(app: &mut App, ui: &mut Ui) {
    if let Some(job) = &app.job {
        ui.heading(job.label);
        let done = job.progress().map_or(0.0, |progress| {
            progress.completed as f32 / progress.total.max(1) as f32
        });
        ui.add(ProgressBar::new(done).show_percentage());
        if ui.button("Stop").clicked() {
            job.cancel();
        }
        return;
    }
    let count = app.count();
    match count {
        None => {
            ui.heading("1. Find the number");
            ui.label("Type a number that you see in the program right now, such as your coins.");
        }
        Some(0) => {
            ui.heading("Nothing found");
            nothing_found(app, ui);
            return;
        }
        Some(count) if count > FEW => {
            ui.heading(format!("2. Narrow it down: {} matches", grouped(count)));
            ui.label(
                "Change the number in the program, for example by spending a coin. Then type what \
                 it shows now.",
            );
        }
        Some(count) => {
            ui.heading(format!(
                "3. Change it: {count} {}",
                if count == 1 { "match" } else { "matches" }
            ));
            ui.label(
                "Choose a match below and give it a new value. If the program does not show \
                 it, undo that and try the next one.",
            );
        }
    }
    let is_running = app
        .target
        .as_ref()
        .is_some_and(|target| target.is_running());
    ui.add_enabled_ui(is_running, |ui| {
        ui.horizontal_wrapped(|ui| {
            let entered = number_field(app, ui);
            let label = if count.is_none() {
                "Search"
            } else {
                "Search again"
            };
            if ui.button(label).clicked() || entered {
                app.search(Search::Number);
            }
            if count.is_none() {
                number_type(&mut app.data_type, "type", ui);
            } else if ui.button("Start over").clicked() {
                app.start_over();
            }
        });
        ui.horizontal_wrapped(|ui| {
            if count.is_none() {
                if ui.button("I don't know the number").clicked() {
                    app.search(Search::Unknown);
                }
                return;
            }
            ui.label("Or it has");
            for (text, search) in [
                ("gone up", Search::Increased),
                ("gone down", Search::Decreased),
                ("changed", Search::Changed),
                ("stayed the same", Search::Unchanged),
            ] {
                if ui.button(text).clicked() {
                    app.search(search);
                }
            }
        });
    });
}

/// Whether Enter was pressed in it.
fn number_field(app: &mut App, ui: &mut Ui) -> bool {
    let edit = TextEdit::singleline(&mut app.number).hint_text("Number");
    let field = ui.add(edit.desired_width(160.0));
    if app.focus == Some(Focus::Number) {
        app.focus = None;
        field.request_focus();
    }
    entered(&field, ui)
}

fn entered(field: &Response, ui: &Ui) -> bool {
    field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter))
}

fn number_type(chosen: &mut MemoryDataType, id: &str, ui: &mut Ui) {
    ui.selectable_value(chosen, WHOLE, "Whole number");
    ui.selectable_value(chosen, DECIMAL, "Decimal number");
    let other = OTHER_TYPES.iter().find(|(entry, _)| *entry == *chosen);
    ComboBox::from_id_salt(id)
        .selected_text(other.map_or("Other", |(_, text)| text))
        .show_ui(ui, |ui| {
            for (data_type, text) in OTHER_TYPES {
                ui.selectable_value(chosen, data_type, text);
            }
        });
}

fn nothing_found(app: &mut App, ui: &mut Ui) {
    let is_whole = app.data_type == WHOLE;
    ui.label(if is_whole {
        "Many programs store numbers as decimal numbers, even if they show whole ones. Type what \
         the program shows now and try that."
    } else {
        "Start over with another type, or with a number that is easier to find."
    });
    ui.horizontal(|ui| {
        if is_whole {
            let entered = number_field(app, ui);
            if ui.button("Try as decimal number").clicked() || entered {
                let number = app.number.clone();
                app.retry_as(DECIMAL, number);
            }
        }
        if ui.button("Start over").clicked() {
            app.start_over();
        }
    });
}

fn matches(app: &mut App, ui: &mut Ui) {
    if app.matches.is_empty() || app.job.is_some() {
        return;
    }
    ui.separator();
    if app.count().is_some_and(|count| count > MAX_SHOWN as u64) {
        ui.small(format!("The first {MAX_SHOWN} of them:"));
    }
    let mut chosen = None;
    let mut toggled = None;
    let is_running = app
        .target
        .as_ref()
        .is_some_and(|target| target.is_running());
    let frozen = app.frozen();
    let height = ui.spacing().interact_size.y;
    ScrollArea::vertical().auto_shrink(false).show_rows(
        ui,
        height,
        app.matches.len(),
        |ui, rows| {
            ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| {
                for found in &app.matches[rows] {
                    let live = app.live(found);
                    let current = live.as_ref().and_then(|watch| watch.current.as_ref());
                    let is_new = current.is_some_and(|value| *value != found.value);
                    let mut text = RichText::new(format!(
                        "{:<22}{}",
                        shown(current.unwrap_or(&found.value)),
                        found.address
                    ))
                    .monospace();
                    if is_new {
                        // It moves together with the program, so it stands out.
                        text = text.strong().color(ui.visuals().warn_fg_color);
                    }
                    let mut is_frozen = frozen.iter().any(|entry| {
                        entry.enabled
                            && entry.address == found.address
                            && entry.value.data_type() == found.value.data_type()
                    });
                    ui.horizontal(|ui| {
                        let freeze = Checkbox::new(&mut is_frozen, "Freeze");
                        let freeze = ui.add_enabled(is_running, freeze);
                        if freeze
                            .on_hover_text(
                                "Keeps the value as it is, even if the program changes it",
                            )
                            .changed()
                        {
                            toggled = Some((found.address, is_frozen));
                        }
                        ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| {
                            let is_selected = app.selected == Some(found.address);
                            if ui.selectable_label(is_selected, text).clicked() {
                                chosen = Some(found.address);
                            }
                        });
                    });
                }
            });
        },
    );
    if let Some((address, frozen)) = toggled {
        app.toggle(address, frozen);
    }
    if chosen.is_some() {
        app.selected = chosen;
        app.focus = Some(Focus::NewValue);
    }
}

fn change(app: &mut App, context: &Context) {
    if app.matches.is_empty() || app.job.is_some() {
        return;
    }
    TopBottomPanel::bottom("change").show(context, |ui| {
        ui.add_space(6.0);
        let is_running = app
            .target
            .as_ref()
            .is_some_and(|target| target.is_running());
        ui.add_enabled_ui(is_running, |ui| {
            ui.horizontal(|ui| {
                if app.selected.is_none() {
                    ui.label("Choose a match to change it.");
                } else {
                    let edit = TextEdit::singleline(&mut app.new_value).hint_text("New value");
                    let field = ui.add(edit.desired_width(160.0));
                    if app.focus == Some(Focus::NewValue) {
                        app.focus = None;
                        field.request_focus();
                    }
                    if ui.button("Change").clicked() || entered(&field, ui) {
                        app.change();
                    }
                    let freeze = ui.button("Change and freeze");
                    if freeze
                        .on_hover_text("Also keeps the new value, even if the program changes it")
                        .clicked()
                    {
                        app.freeze();
                    }
                    if app.naming.is_none()
                        && ui
                            .button("Remember")
                            .on_hover_text("Finds it again when you start the program next time")
                            .clicked()
                    {
                        app.naming = Some(String::new());
                        app.focus = Some(Focus::Name);
                    }
                }
                if let Some(change) = &app.change {
                    let text = format!("Undo: back to {}", shown(&change.old));
                    if ui.button(text).clicked() {
                        app.undo();
                    }
                }
            });
        });
        ui.add_enabled_ui(is_running, |ui| naming(app, ui));
        if let Some(change) = &app.change {
            let found = app
                .matches
                .iter()
                .find(|found| found.address == change.address);
            let live = found.and_then(|found| app.live(found));
            // Only what was seen after the change says something about it.
            if live.is_some_and(|watch| {
                watch.previous.as_ref() == Some(&change.new)
                    && watch.current.as_ref() == Some(&change.old)
            }) {
                ui.label(
                    "The program has put the old value back. Freeze it, or try another match.",
                );
            }
        } else if app.count().is_some_and(|count| count > FEW) {
            ui.small("With this many matches, most are something else. Narrow it down first.");
        }
        ui.add_space(6.0);
    });
}

/// The name for the selected match, before it is saved.
fn naming(app: &mut App, ui: &mut Ui) {
    if app.selected.is_none() {
        return;
    }
    let Some(name) = &mut app.naming else {
        return;
    };
    let (mut save, mut cancel) = (false, false);
    ui.horizontal(|ui| {
        ui.label("Remember it as");
        let edit = TextEdit::singleline(name).hint_text("Name, such as Money");
        let field = ui.add(edit.desired_width(180.0));
        if app.focus == Some(Focus::Name) {
            app.focus = None;
            field.request_focus();
        }
        save = ui.button("Save").clicked() || entered(&field, ui);
        cancel = ui.button("Cancel").clicked();
    });
    if save {
        app.remember();
    } else if cancel {
        app.naming = None;
    }
}

/// Values that were found by their paths.
fn saved(app: &mut App, context: &Context) {
    enum Action {
        Freeze(usize, bool),
        Change(usize),
        Forget(usize),
    }
    if app.saved.is_empty() && app.adding.is_none() {
        return;
    }
    let is_running = app
        .target
        .as_ref()
        .is_some_and(|target| target.is_running());
    let frozen: Vec<bool> = app
        .saved
        .iter()
        .map(|saved| app.is_saved_frozen(saved))
        .collect();
    let mut action = None;
    TopBottomPanel::top("saved").show(context, |ui| {
        ui.add_space(4.0);
        if !app.saved.is_empty() {
            ui.label(RichText::new("Saved values").strong());
        }
        let forgetting = app.forgetting;
        ScrollArea::vertical().max_height(170.0).show(ui, |ui| {
            for (index, saved) in app.saved.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let is_there = is_running && saved.found.is_some();
                    let mut is_frozen = frozen[index];
                    let is_enabled = is_there || is_frozen;
                    let freeze = Checkbox::new(&mut is_frozen, "Freeze");
                    if ui
                        .add_enabled(is_enabled, freeze)
                        .on_hover_text("Keeps the value as it is, even if the program changes it")
                        .changed()
                    {
                        action = Some(Action::Freeze(index, is_frozen));
                    }
                    ui.label(RichText::new(printable(&saved.value.name)).strong());
                    match &saved.found {
                        Some((place, value)) => {
                            ui.monospace(shown(value));
                            if !place.certain {
                                ui.colored_label(ui.visuals().warn_fg_color, "is this right?")
                                    .on_hover_text(
                                        "Only some of its paths lead here. If the number is \
                                         wrong, search for it and remember it again with the \
                                         same name.",
                                    );
                            }
                        }
                        None => {
                            ui.weak("not there at the moment");
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let is_sure = forgetting == Some(index);
                        if ui
                            .button(if is_sure { "Really forget?" } else { "Forget" })
                            .clicked()
                        {
                            action = Some(Action::Forget(index));
                        }
                        ui.add_enabled_ui(is_there, |ui| {
                            let set = ui.button("Set").clicked();
                            let edit = TextEdit::singleline(&mut saved.new_value)
                                .hint_text("New value")
                                .id_salt(("saved", index));
                            let field = ui.add(edit.desired_width(110.0));
                            if set || entered(&field, ui) {
                                action = Some(Action::Change(index));
                            }
                        });
                    });
                });
            }
        });
        // Otherwise it is next to the match.
        if app.matches.is_empty()
            && is_running
            && let Some(change) = &app.change
            && ui
                .button(format!("Undo: back to {}", shown(&change.old)))
                .clicked()
        {
            app.undo();
        }
        new_path(app, ui);
        ui.add_space(4.0);
    });
    match action {
        Some(Action::Freeze(index, frozen)) => app.toggle_saved(index, frozen),
        Some(Action::Change(index)) => app.change_saved(index),
        Some(Action::Forget(index)) if app.forgetting == Some(index) => app.forget(index),
        Some(Action::Forget(index)) => app.forgetting = Some(index),
        None => {}
    }
}

fn new_path(app: &mut App, ui: &mut Ui) {
    let Some(new) = &mut app.adding else {
        return;
    };
    let (mut save, mut cancel) = (false, false);
    ui.horizontal_wrapped(|ui| {
        let edit = TextEdit::singleline(&mut new.name).hint_text("Name, such as Money");
        let field = ui.add(edit.desired_width(150.0));
        if app.focus == Some(Focus::Name) {
            app.focus = None;
            field.request_focus();
        }
        let edit = TextEdit::singleline(&mut new.path).hint_text("game.exe+0x1a40,0x10");
        let field = ui.add(edit.desired_width(330.0));
        save = entered(&field, ui);
    });
    ui.horizontal_wrapped(|ui| {
        number_type(&mut new.data_type, "path type", ui);
        save |= ui.button("Save").clicked();
        cancel = ui.button("Cancel").clicked();
    });
    if save {
        app.add_path();
    } else if cancel {
        app.adding = None;
    }
}

fn frozen(app: &mut App, context: &Context) {
    let entries = app.frozen();
    if entries.is_empty() {
        return;
    }
    TopBottomPanel::bottom("frozen").show(context, |ui| {
        ui.add_space(4.0);
        ui.label(RichText::new("Frozen values").strong());
        ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
            for entry in &entries {
                ui.horizontal(|ui| {
                    let mut enabled = entry.enabled;
                    let text = format!("{}   {}", shown(&entry.value), entry.address);
                    if ui
                        .checkbox(&mut enabled, RichText::new(text).monospace())
                        .changed()
                    {
                        app.set_frozen(entry, enabled);
                    }
                    if ui.button("Remove").clicked() {
                        app.unfreeze(entry);
                    }
                    match &entry.status {
                        FreezeStatus::Failed(reason) => {
                            ui.colored_label(ui.visuals().error_fg_color, printable(reason));
                        }
                        FreezeStatus::Off => {
                            ui.weak("paused");
                        }
                        FreezeStatus::Holding if entry.writes > 0 => {
                            ui.weak(format!("put back {} times", grouped(entry.writes)));
                        }
                        _ => {}
                    }
                });
            }
        });
        ui.add_space(4.0);
    });
}

fn shown(value: &Value) -> String {
    value.to_string()
}

/// `1234567` as `1,234,567`.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}
