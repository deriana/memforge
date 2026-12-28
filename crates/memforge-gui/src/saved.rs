//! Values that the window finds again by itself.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use memforge_app::{
    Place, SavedValue, find_paths, load_values, locate, parse_location, read_bytes, save_values,
    values_file_name,
};
use memforge_core::{Error, MemoryDataType, ProcessMemory, Result, Value};
use memforge_pointer::Layout;

use crate::app::{App, Focus, Outcome, Repaint};

const FOLLOW_INTERVAL: Duration = Duration::from_millis(500);

/// Where a saved value is and what it holds.
type Found = Option<(Place, Value)>;

/// A saved value of the open program.
pub struct Saved {
    pub value: SavedValue,
    pub found: Found,
    pub new_value: String,
    /// It was frozen at this when its place got lost.
    waiting: Option<(Value, bool)>,
}

impl Saved {
    fn new(value: SavedValue) -> Self {
        Self {
            value,
            found: None,
            new_value: String::new(),
            waiting: None,
        }
    }
}

/// A path that is being typed in.
pub struct NewPath {
    pub name: String,
    pub path: String,
    pub data_type: MemoryDataType,
}

/// Lets a thread follow the paths, because the program can move its values.
#[derive(Default)]
pub struct Follower(Mutex<Following>);

#[derive(Default)]
struct Following {
    /// Tells results for an older list apart.
    revision: u64,
    values: Arc<Vec<SavedValue>>,
    found: Option<Vec<Found>>,
}

impl Follower {
    pub fn follow(self: &Arc<Self>, memory: Arc<dyn ProcessMemory>, repaint: Repaint) {
        let follower: Weak<Self> = Arc::downgrade(self);
        std::thread::spawn(move || {
            // Once nobody is interested anymore, the thread ends.
            while let Some(follower) = follower.upgrade() {
                let (revision, values) = {
                    let state = follower.lock();
                    (state.revision, state.values.clone())
                };
                if !values.is_empty() {
                    let found = find_all(memory.as_ref(), &values);
                    let mut state = follower.lock();
                    if state.revision == revision {
                        state.found = Some(found);
                    }
                    drop(state);
                    repaint();
                }
                drop(follower);
                std::thread::sleep(FOLLOW_INTERVAL);
            }
        });
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Following> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, values: Vec<SavedValue>) {
        let mut state = self.lock();
        state.revision += 1;
        state.values = Arc::new(values);
        state.found = None;
    }
}

fn find_all(memory: &dyn ProcessMemory, values: &[SavedValue]) -> Vec<Found> {
    let layout = Layout::new(memory).ok();
    let find = |value| {
        layout
            .as_ref()
            .and_then(|layout| find(memory, layout, value))
    };
    values.iter().map(find).collect()
}

fn find(memory: &dyn ProcessMemory, layout: &Layout, value: &SavedValue) -> Found {
    let place = value.find(memory, layout).ok()??;
    // No number is longer.
    let bytes = read_bytes(memory, place.address, 8).ok()?;
    let bytes: Vec<u8> = bytes.into_iter().map_while(|byte| byte).collect();
    Some((place, Value::decode(value.data_type, &bytes)?))
}

impl App {
    fn values_file(&self) -> Result<PathBuf> {
        let missing = || Error::InvalidInput("there is no folder for saved values".into());
        let folder = self.folder.as_ref().ok_or_else(missing)?;
        let target = self.target.as_ref().ok_or(Error::Cancelled)?;
        Ok(folder.join(values_file_name(&target.process.name)))
    }

    /// Shows the values that were saved for the program.
    pub(crate) fn load_saved(&mut self) {
        if self.folder.is_none() {
            return;
        }
        let values = self.values_file().and_then(|file| load_values(&file));
        if let Some(values) = self.check(values) {
            self.saved = values.into_iter().map(Saved::new).collect();
            self.follow_saved();
        }
    }

    fn follow_saved(&self) {
        if let Some(target) = &self.target {
            let values = self.saved.iter().map(|saved| saved.value.clone());
            target.follower.set(values.collect());
        }
    }

    /// Changes the list and the file. If the file cannot be written, both stay.
    fn store(&mut self, change: impl FnOnce(&mut Vec<SavedValue>)) -> Option<()> {
        // Another window may have added something, and a damaged file is kept.
        let file = self.values_file();
        let result = file.and_then(|file| {
            let mut values = load_values(&file)?;
            change(&mut values);
            save_values(&file, &values)?;
            Ok(values)
        });
        let values = self.check(result)?;
        let mut old = std::mem::take(&mut self.saved);
        self.saved = values
            .into_iter()
            .map(|value| {
                let same = old.iter().position(|saved| saved.value == value);
                same.map_or_else(|| Saved::new(value), |index| old.swap_remove(index))
            })
            .collect();
        self.follow_saved();
        Some(())
    }

    /// Takes over where the values are by now. A frozen value moves along.
    pub(crate) fn update_saved(&mut self) {
        let Some(found) = self
            .target
            .as_ref()
            .and_then(|target| target.follower.lock().found.take())
        else {
            return;
        };
        for (index, found) in found.into_iter().enumerate() {
            self.place(index, found);
        }
    }

    fn place(&mut self, index: usize, found: Found) {
        let Some(saved) = self.saved.get_mut(index) else {
            return;
        };
        let data_type = saved.value.data_type;
        let old = saved.found.as_ref().map(|(place, _)| place.address);
        let new = found.as_ref().map(|(place, _)| *place);
        saved.found = found;
        // Something else may be there now, so it must not be written anymore.
        if let Some(old) = old
            && new.map(|place| place.address) != Some(old)
            && let Some(entry) = self.frozen_at(old, data_type)
        {
            self.unfreeze(&entry);
            self.saved[index].waiting = Some((entry.value, entry.enabled));
        }
        // Without the user, only a place without doubt is changed.
        if let Some(place) = new.filter(|place| place.certain)
            && let Some((value, enabled)) = self.saved[index].waiting.take()
        {
            self.keep(place.address, value);
            if !enabled && let Some(entry) = self.frozen_at(place.address, data_type) {
                self.set_frozen(&entry, false);
            }
        }
    }

    /// Looks for a saved value right now, and not up to half a second ago.
    fn locate_saved(&mut self, index: usize) -> Option<(Place, Value)> {
        let memory = self.target.as_ref()?.memory.clone();
        let value = &self.saved.get(index)?.value;
        let layout = Layout::new(memory.as_ref());
        let found = layout.map(|layout| find(memory.as_ref(), &layout, value));
        let found = self.check(found)?;
        self.place(index, found.clone());
        if found.is_none() {
            self.error("the value is not there at the moment");
        }
        found
    }

    /// Whether a saved value is frozen, or will be once it is there again.
    pub fn is_saved_frozen(&self, saved: &Saved) -> bool {
        saved.waiting.as_ref().is_some_and(|(_, enabled)| *enabled)
            || saved.found.as_ref().is_some_and(|(place, _)| {
                self.frozen_at(place.address, saved.value.data_type)
                    .is_some_and(|entry| entry.enabled)
            })
    }

    pub fn toggle_saved(&mut self, index: usize, frozen: bool) {
        if !frozen
            && let Some(saved) = self.saved.get_mut(index)
            && saved.waiting.take().is_some()
        {
            self.inform("Not frozen anymore.");
            return;
        }
        let Some((place, value)) = self.locate_saved(index) else {
            return;
        };
        if frozen {
            self.keep(place.address, value);
        } else if let Some(entry) = self.frozen_at(place.address, value.data_type()) {
            self.unfreeze(&entry);
            self.inform("Not frozen anymore.");
        }
    }

    pub fn change_saved(&mut self, index: usize) {
        let Some(saved) = self.saved.get(index) else {
            return;
        };
        if saved.new_value.trim().is_empty() {
            self.error("type the new value first");
            return;
        }
        let value = Value::parse(saved.value.data_type, &saved.new_value);
        if let Some(value) = self.check(value)
            && let Some((place, _)) = self.locate_saved(index)
        {
            self.write(place.address, value);
            self.saved[index].new_value.clear();
        }
    }

    /// Removes a saved value. It also stops being frozen.
    pub fn forget(&mut self, index: usize) {
        self.forgetting = None;
        let Some(value) = self.saved.get(index).map(|saved| saved.value.clone()) else {
            return;
        };
        if self.is_saved_frozen(&self.saved[index]) {
            self.toggle_saved(index, false);
        }
        if self
            .store(|values| values.retain(|other| *other != value))
            .is_some()
        {
            self.inform(format!("Forgot {}.", value.name));
        }
    }

    /// Finds paths to the selected match, so that the next run knows it.
    pub fn remember(&mut self) {
        let Some(name) = self.naming.clone() else {
            return;
        };
        if self.job.is_some() {
            return;
        }
        let (Some(address), Some(session), Some(target)) =
            (self.selected, &self.session, &self.target)
        else {
            return;
        };
        if name.trim().is_empty() {
            self.error("type a name first");
            return;
        }
        let data_type = session.data_type();
        let memory = target.memory.clone();
        // With the paths from before, each restart leaves only better ones.
        let known = self
            .saved
            .iter()
            .find(|saved| saved.value.name == name.trim() && saved.value.data_type == data_type)
            .map(|saved| saved.value.paths.clone())
            .unwrap_or_default();
        self.start("Looking for the way to this value", move |control| {
            let value = find_paths(memory.as_ref(), address, &known, control)
                .and_then(|paths| SavedValue::new(&name, data_type, paths));
            Outcome::Remembered(value)
        });
    }

    pub(crate) fn remembered(&mut self, result: Result<SavedValue>) {
        self.focus = None;
        let value = match result {
            Ok(value) => value,
            Err(Error::Cancelled) => return self.inform("Stopped."),
            Err(error) => return self.error(error),
        };
        let name = value.name.clone();
        let stored =
            self.store(
                |values| match values.iter_mut().find(|other| other.name == value.name) {
                    Some(other) => *other = value,
                    None => values.push(value),
                },
            );
        if stored.is_some() {
            self.naming = None;
            self.inform(format!(
                "Saved {name}. It will be at the top when you open this program again."
            ));
        }
    }

    /// Begins to type in a path.
    pub fn start_path(&mut self) {
        self.adding = Some(NewPath {
            name: String::new(),
            path: String::new(),
            data_type: MemoryDataType::I32,
        });
        self.focus = Some(Focus::Name);
    }

    /// Saves the path that was typed in.
    pub fn add_path(&mut self) {
        let (Some(new), Some(target)) = (&self.adding, &self.target) else {
            return;
        };
        let memory = target.memory.clone();
        let value = parse_location(&new.path)
            .and_then(|path| SavedValue::new(&new.name, new.data_type, vec![path]));
        let Some(value) = self.check(value) else {
            return;
        };
        if self
            .saved
            .iter()
            .any(|saved| saved.value.name == value.name)
        {
            self.error("there is already a value with this name");
            return;
        }
        let place = locate(memory.as_ref(), &value.paths[0]);
        let name = value.name.clone();
        if self.store(|values| values.push(value)).is_none() {
            return;
        }
        self.adding = None;
        match place {
            Ok(_) => self.inform(format!("Saved {name}.")),
            // The program may not have loaded it yet.
            Err(error) => self.inform(format!("Saved {name}, but for now: {error}")),
        }
    }
}
