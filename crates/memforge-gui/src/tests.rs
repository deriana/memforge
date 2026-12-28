//! Uses the window like a person does, by what it shows, but without opening it.

#[path = "../../memforge-app/tests/common/mod.rs"]
mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{FakePlatform, FakeProcess};
use eframe::egui::{
    Context, Event, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, vec2,
};
use memforge_core::{MemoryAddress, ProcessMemory};

use crate::{app::App, view};

struct Window {
    platform: Arc<FakePlatform>,
    memory: Arc<FakeProcess>,
    app: App,
    context: Context,
    /// What is shown, and where.
    texts: Vec<(String, Rect)>,
}

fn collect(shape: &Shape, texts: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, texts)),
        Shape::Text(text) => texts.push((
            text.galley.text().to_owned(),
            text.galley.rect.translate(text.pos.to_vec2()),
        )),
        _ => {}
    }
}

impl Window {
    fn open() -> Self {
        let platform = Arc::new(FakePlatform::default());
        let memory = Arc::new(FakeProcess::new().map(0x1000, vec![0; 0x2000]));
        platform.start(7, 1, Some(memory.clone()));
        platform.start(8, 2, None);
        platform.rename(8, "locked");
        let context = Context::default();
        view::set_style(&context);
        let mut app = App::new(platform.clone(), Arc::new(|| {}));
        // The processes of the tests have no architecture.
        app.show_all = true;
        Self {
            platform,
            memory,
            app,
            context,
            texts: Vec::new(),
        }
    }

    fn frame(&mut self, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(720.0, 640.0))),
            events,
            ..RawInput::default()
        };
        let app = &mut self.app;
        let output: FullOutput = self.context.run(input, |context| view::draw(app, context));
        self.texts.clear();
        for shape in &output.shapes {
            collect(&shape.shape, &mut self.texts);
        }
    }

    fn find(&self, text: &str) -> Option<Pos2> {
        let mut texts = self.texts.iter();
        let found = texts.find(|(shown, _)| shown.contains(text));
        found.map(|(_, place)| place.center())
    }

    /// Waits until the window shows a text.
    fn see(&mut self, text: &str) -> Pos2 {
        let started = Instant::now();
        loop {
            // The layout needs a second frame to settle.
            self.frame(Vec::new());
            self.frame(Vec::new());
            if let Some(place) = self.find(text) {
                return place;
            }
            let shown = &self.texts;
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "`{text}` is missing in {shown:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn click(&mut self, text: &str) {
        let place = self.see(text);
        self.frame(vec![Event::PointerMoved(place)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: place,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    /// Types into the field that has the focus.
    fn type_in(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.into())]);
    }

    fn enter(&mut self) {
        self.frame(vec![Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
    }

    fn value(&self, address: u64) -> i32 {
        let mut bytes = [0; 4];
        let address = MemoryAddress::new(address);
        self.memory.read(address, &mut bytes).unwrap();
        i32::from_ne_bytes(bytes)
    }

    fn wait_for(&mut self, address: u64, value: i32) {
        let started = Instant::now();
        while self.value(address) != value {
            assert!(started.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn a_number_is_found_changed_and_frozen() {
    let mut window = Window::open();
    for index in 0..20 {
        window
            .memory
            .write(0x1000 + index * 4, &128i32.to_ne_bytes());
    }
    // The search field has the focus, and Enter takes the first program.
    window.see("app   (7)");
    window.type_in("ap");
    window.enter();
    window.see("1. Find the number");
    window.type_in("128");
    window.enter();
    window.see("2. Narrow it down: 20 matches");

    window.memory.write(0x1010, &120i32.to_ne_bytes());
    // The focus is still there.
    window.type_in("120");
    window.click("Search again");
    window.see("3. Change it: 1 match");
    // The only match is chosen already, and its field has the focus.
    window.type_in("9999");
    window.click("Change");
    window.see("Changed to 9999");
    assert_eq!(window.value(0x1010), 9999);
    assert_eq!(window.value(0x1014), 128);

    window.click("Undo: back to 120");
    window.see("Changed to 120");
    assert_eq!(window.value(0x1010), 120);
    assert!(window.find("Undo").is_none());

    window.click("Change and freeze");
    window.see("Frozen values");
    window.wait_for(0x1010, 9999);
    window.memory.write(0x1010, &5i32.to_ne_bytes());
    window.wait_for(0x1010, 9999);
    // It stays while something else is searched.
    window.click("Start over");
    window.see("1. Find the number");
    window.see("Frozen values");
    window.click("Remove");
    window.frame(Vec::new());
    window.memory.write(0x1010, &5i32.to_ne_bytes());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(window.value(0x1010), 5);
}

#[test]
fn a_match_is_frozen_and_let_go_with_its_box() {
    let mut window = Window::open();
    window.memory.write(0x1010, &900i32.to_ne_bytes());
    window.click("app   (7)");
    window.see("1. Find the number");
    window.type_in("900");
    window.enter();
    window.see("3. Change it: 1 match");
    // It is kept at what it is by now, not at what was found.
    window.memory.write(0x1010, &850i32.to_ne_bytes());
    window.see("850");
    window.click("Freeze");
    window.see("Frozen at 850");
    for spent in [1i32, 849] {
        window.memory.write(0x1010, &(850 - spent).to_ne_bytes());
        window.wait_for(0x1010, 850);
    }
    window.see("put back 2 times");

    window.click("Freeze");
    window.see("Not frozen anymore.");
    assert!(window.find("Frozen values").is_none());
    window.memory.write(0x1010, &5i32.to_ne_bytes());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(window.value(0x1010), 5);
}

#[test]
fn a_decimal_number_is_suggested_and_found() {
    let mut window = Window::open();
    window.memory.write(0x1010, &128.4f32.to_ne_bytes());
    window.click("app   (7)");
    window.click("Number");
    window.type_in("128");
    window.click("Search");
    window.see("Nothing found");
    // The number is still there.
    window.click("Try as decimal number");
    window.see("3. Change it: 1 match");
    window.see("128.4");
}

#[test]
fn an_unknown_number_is_found_by_how_it_changes() {
    let mut window = Window::open();
    window.click("app   (7)");
    window.click("I don't know the number");
    window.see("2. Narrow it down: 2,048 matches");
    window.memory.write(0x1010, &3i32.to_ne_bytes());
    window.click("gone up");
    window.see("3. Change it: 1 match");
    window.memory.write(0x1010, &2i32.to_ne_bytes());
    window.click("gone down");
    window.see("3. Change it: 1 match");
    window.click("gone up");
    window.see("Nothing found");
    window.click("Start over");
    window.see("1. Find the number");
}

#[test]
fn problems_are_shown() {
    let mut window = Window::open();
    window.click("locked   (8)");
    window.see("permission denied");
    window.click("app   (7)");
    window.see("1. Find the number");
    window.click("Search");
    window.see("type the number first");
    window.click("Number");
    window.type_in("abc");
    window.enter();
    window.see("invalid input");
    window.click("I don't know the number");
    window.see("2. Narrow it down");
    // Without a match to change, there is nothing to type into.
    window.see("Choose a match to change it");
    window.click("0x000000001000");
    window.see("New value");
    window.type_in("x");
    window.click("Change");
    window.see("invalid input");

    window.platform.stop(7);
    window.see("was closed");
    window.click("Other program");
    window.see("Which program?");
}

#[test]
fn a_search_can_be_stopped() {
    let mut window = Window::open();
    window.click("app   (7)");
    window.see("1. Find the number");
    window.memory.slow_down(Duration::from_millis(500));
    window.click("I don't know the number");
    window.click("Stop");
    window.see("Stopped.");
    window.see("1. Find the number");
}
