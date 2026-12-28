//! The selected line of a list that may be longer than the screen.

use ratatui::crossterm::event::KeyCode;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Selection {
    pub index: usize,
    /// First line on the screen.
    pub offset: usize,
    /// Lines that fit on the screen, as of the latest drawing.
    page: usize,
}

impl Selection {
    /// Moves the selection if `key` is meant for that.
    pub fn key(&mut self, key: KeyCode, len: usize) -> bool {
        let page = self.page.max(1);
        self.index = match key {
            KeyCode::Up => self.index.saturating_sub(1),
            KeyCode::Down => self.index.saturating_add(1),
            KeyCode::PageUp => self.index.saturating_sub(page),
            KeyCode::PageDown => self.index.saturating_add(page),
            KeyCode::Home => 0,
            KeyCode::End => len,
            _ => return false,
        };
        self.index = self.index.min(len.saturating_sub(1));
        true
    }

    /// Scrolls so that the selection is visible and returns the visible lines.
    pub fn window(&mut self, len: usize, page: usize) -> std::ops::Range<usize> {
        self.page = page;
        self.index = self.index.min(len.saturating_sub(1));
        let lowest = (self.index + 1).saturating_sub(page);
        self.offset = self
            .offset
            .clamp(lowest, self.index.max(lowest))
            .min(len.saturating_sub(page));
        self.offset..len.min(self.offset + page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_selection_stays_visible() {
        let mut selection = Selection::default();
        assert_eq!(selection.window(100, 10), 0..10);
        selection.key(KeyCode::PageDown, 100);
        assert_eq!(selection.window(100, 10), 1..11);
        selection.key(KeyCode::End, 100);
        assert_eq!(selection.window(100, 10), 90..100);
        selection.key(KeyCode::Up, 100);
        assert_eq!(selection.window(100, 10), 90..100);
        // The list got shorter.
        assert_eq!(selection.window(5, 10), 0..5);
        assert_eq!(selection.index, 4);
        assert_eq!(selection.window(0, 10), 0..0);
        assert!(selection.window(5, 0).is_empty());
    }
}
