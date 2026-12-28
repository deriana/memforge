//! The memory editor: bytes with a cursor, and the value under it.

use std::time::Duration;

use memforge_app::{locate, parse_location, read_bytes};
use memforge_core::{MemoryAddress, MemoryDataType, Result, Value};
use memforge_monitor::{Watch, WatchId, WatchRequest};
use memforge_pointer::PointerPath;
use ratatui::crossterm::event::KeyCode;

use super::{App, Field, Pending, PendingWrite, Screen, WATCHED_BYTES};

/// Bytes that are read at once, and how far a page scrolls.
const BYTES: usize = 1024;
const PAGE: u64 = 256;
const ROW: u64 = 16;

/// How often to look at the value under the cursor.
const INTERVAL: Duration = Duration::from_millis(100);

/// Bytes of the attached process, starting at `address`.
pub struct Editor {
    pub address: MemoryAddress,
    pub bytes: Vec<Option<u8>>,
    pub cursor: MemoryAddress,
    pub data_type: MemoryDataType,
    /// Lines of bytes on the screen, as of the latest drawing.
    pub rows: usize,
    /// The value under the cursor in the monitor of the editor.
    watch: Option<WatchId>,
    /// The latest change that was made here.
    pub written: Option<PendingWrite>,
}

impl Editor {
    /// Size of the value under the cursor.
    pub fn len(&self) -> usize {
        self.data_type.width().unwrap_or(WATCHED_BYTES)
    }

    /// The bytes from the cursor on, as they were read.
    pub fn under_cursor(&self) -> &[Option<u8>] {
        let offset = self.cursor.offset_from(self.address);
        let offset = offset.and_then(|offset| usize::try_from(offset).ok());
        offset
            .and_then(|offset| self.bytes.get(offset..))
            .unwrap_or_default()
    }

    /// The value of another type at the cursor.
    pub fn decode(&self, data_type: MemoryDataType) -> Option<Value> {
        let len = data_type.width().unwrap_or(WATCHED_BYTES);
        let bytes: Option<Vec<u8>> = self.under_cursor().get(..len)?.iter().copied().collect();
        Value::decode(data_type, &bytes?)
    }

    /// Takes over bytes that were seen later than the rest.
    pub fn update(&mut self, address: MemoryAddress, bytes: &[u8]) {
        for (index, byte) in (0u64..).zip(bytes) {
            let place = address.checked_add(index);
            let place = place.and_then(|place| place.offset_from(self.address));
            let place = place.and_then(|place| usize::try_from(place).ok());
            if let Some(shown) = place.and_then(|place| self.bytes.get_mut(place)) {
                *shown = Some(*byte);
            }
        }
    }

    /// Where the bytes have to start for `cursor` to be on the screen. The
    /// columns stay as they are.
    fn start_for(&self, cursor: MemoryAddress) -> MemoryAddress {
        let rows = self.rows.max(1) as u64;
        let (start, cursor) = (self.address.get(), cursor.get());
        MemoryAddress::new(if cursor < start {
            let lines = (start - cursor).div_ceil(ROW);
            start.saturating_sub(lines * ROW)
        } else {
            let line = (cursor - start) / ROW;
            start + line.saturating_sub(rows - 1) * ROW
        })
    }
}

impl App {
    /// The value under the cursor as of the latest look at it.
    pub fn edited(&self) -> Option<Watch> {
        let editor = self.memory.editor.as_ref()?;
        self.edited.watch(editor.watch?)
    }

    pub(super) fn close_editor(&mut self) {
        self.memory.editor = None;
        self.edited.clear();
    }

    pub(super) fn edit(&mut self, address: MemoryAddress, data_type: MemoryDataType) {
        self.read_editor(address, address, data_type);
    }

    fn read_editor(
        &mut self,
        start: MemoryAddress,
        cursor: MemoryAddress,
        data_type: MemoryDataType,
    ) {
        let Some(memory) = self.attached() else {
            return;
        };
        self.start(
            "reading memory",
            move |_| read_bytes(memory.as_ref(), start, BYTES),
            move |app, result| {
                if let Some(bytes) = app.check(result) {
                    app.show_editor(start, bytes, cursor, data_type);
                }
            },
        );
    }

    fn show_editor(
        &mut self,
        address: MemoryAddress,
        bytes: Vec<Option<u8>>,
        cursor: MemoryAddress,
        data_type: MemoryDataType,
    ) {
        let previous = self.memory.editor.take();
        let (rows, written) = previous.map_or((ROW as usize, None), |previous| {
            (previous.rows, previous.written)
        });
        self.memory.editor = Some(Editor {
            address,
            bytes,
            cursor,
            data_type,
            rows,
            watch: None,
            written,
        });
        self.follow_cursor();
        self.screen = Screen::Memory;
    }

    /// Keeps an eye on the value that is now under the cursor.
    fn follow_cursor(&mut self) {
        self.edited.clear();
        let memory = self.target.as_ref().map(|target| target.memory.clone());
        let (Some(editor), Some(memory)) = (&mut self.memory.editor, memory) else {
            return;
        };
        let request = WatchRequest {
            address: editor.cursor,
            data_type: editor.data_type,
            len: editor.len(),
            name: String::new(),
            group: String::new(),
            interval: INTERVAL,
        };
        // Fails at the very end of the address space, where nothing is mapped.
        editor.watch = self.edited.add(memory, request).ok();
    }

    fn current_value(&self) -> Option<Value> {
        let live = self.edited().and_then(|watch| watch.current);
        live.or_else(|| {
            let editor = self.memory.editor.as_ref()?;
            editor.decode(editor.data_type)
        })
    }

    pub(super) fn editor_key(&mut self, key: KeyCode) {
        let Some(editor) = &self.memory.editor else {
            return;
        };
        let (cursor, data_type, len) = (editor.cursor, editor.data_type, editor.len());
        let (start, at) = (editor.address, cursor.get());
        let next = match key {
            KeyCode::Left => at.saturating_sub(1),
            KeyCode::Right => at.saturating_add(1),
            KeyCode::Up => at.saturating_sub(ROW),
            KeyCode::Down => at.saturating_add(ROW),
            KeyCode::PageUp => at.saturating_sub(PAGE),
            KeyCode::PageDown => at.saturating_add(PAGE),
            KeyCode::Char('t') => return self.set_edited_type(1),
            KeyCode::Char('T') => return self.set_edited_type(MemoryDataType::ALL.len() - 1),
            KeyCode::Char('r') => return self.read_editor(start, cursor, data_type),
            KeyCode::Char('g') => return self.ask_for_place(),
            KeyCode::Char('w') => {
                self.memory.input.clear();
                self.field = Some(Field::EditedValue);
                return;
            }
            KeyCode::Char('f') => {
                let current = self.current_value();
                self.memory.input = current.map_or_else(String::new, |value| value.to_string());
                self.field = Some(Field::EditedFreeze);
                return;
            }
            KeyCode::Char('m') => return self.watch(cursor, data_type, len),
            KeyCode::Char('p') => return self.find_paths(cursor),
            _ => return,
        };
        self.move_cursor(MemoryAddress::new(next));
    }

    fn move_cursor(&mut self, cursor: MemoryAddress) {
        let Some(editor) = &mut self.memory.editor else {
            return;
        };
        let start = editor.start_for(cursor);
        if start == editor.address {
            editor.cursor = cursor;
            self.follow_cursor();
        } else if self.task.is_none() {
            // Holding a key down is faster than reading, which is fine.
            let data_type = editor.data_type;
            self.read_editor(start, cursor, data_type);
        }
    }

    fn set_edited_type(&mut self, step: usize) {
        if let Some(editor) = &mut self.memory.editor {
            let types = MemoryDataType::ALL;
            let current = types.iter().position(|entry| *entry == editor.data_type);
            editor.data_type = types[(current.unwrap_or(0) + step) % types.len()];
            self.follow_cursor();
        }
    }

    /// Asks what the value under the cursor is to become, or be kept at.
    pub(super) fn propose_edit(&mut self, freeze: bool) {
        let old = self.current_value();
        let Some(editor) = &self.memory.editor else {
            return;
        };
        let address = editor.cursor;
        let new = Value::parse(editor.data_type, &self.memory.input);
        if let Some(new) = self.check(new) {
            let write = PendingWrite { address, old, new };
            self.pending = Some(if freeze {
                Pending::Freeze(write)
            } else {
                Pending::Write(write)
            });
        }
    }

    pub(super) fn ask_for_place(&mut self) {
        self.memory.input.clear();
        self.field = Some(Field::Place);
    }

    /// Goes to the address or pointer path that was typed.
    pub(super) fn go_to_place(&mut self) {
        let parsed = parse_location(&self.memory.input);
        let Some(location) = self.check(parsed) else {
            return;
        };
        let editor = self.memory.editor.as_ref();
        let data_type = editor.map_or(self.scanner.data_type, |editor| editor.data_type);
        self.at_place(location, move |app, address| app.edit(address, data_type));
    }

    /// Finds out where a location is and does something with the address.
    pub(super) fn at_place(
        &mut self,
        location: PointerPath,
        then: impl FnOnce(&mut Self, MemoryAddress) + Send + 'static,
    ) {
        let Some(memory) = self.attached() else {
            return;
        };
        self.start(
            "following pointers",
            move |_| locate(memory.as_ref(), &location),
            move |app, result: Result<_>| {
                if let Some(address) = app.check(result) {
                    then(app, address);
                }
            },
        );
    }
}
