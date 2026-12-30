/// A single-line editor that keeps the cursor on a character boundary.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct InputLine {
    chars: Vec<char>,
    cursor: usize,
}

impl InputLine {
    pub(crate) fn insert(&mut self, c: char) {
        self.chars.insert(self.cursor, c);
        self.cursor += 1;
    }

    pub(crate) fn insert_str(&mut self, text: &str) {
        for c in text.chars() {
            self.insert(c);
        }
    }

    pub(crate) fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        self.cursor -= 1;
        self.chars.remove(self.cursor);
    }

    pub(crate) fn delete(&mut self) {
        if self.cursor < self.chars.len() {
            self.chars.remove(self.cursor);
        }
    }

    pub(crate) fn move_left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub(crate) fn move_right(&mut self) {
        if self.cursor < self.chars.len() {
            self.cursor += 1;
        }
    }

    pub(crate) fn home(&mut self) {
        self.cursor = 0;
    }

    pub(crate) fn end(&mut self) {
        self.cursor = self.chars.len();
    }

    pub(crate) fn clear(&mut self) {
        self.chars.clear();
        self.cursor = 0;
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    pub(crate) fn take(&mut self) -> String {
        self.cursor = 0;
        std::mem::take(&mut self.chars).into_iter().collect()
    }

    /// The slice of text that fits `width` cells and the cursor's column inside it.
    pub(crate) fn visible(&self, width: usize) -> (String, usize) {
        let width = width.max(1);
        let start = (self.cursor + 1).saturating_sub(width);
        let text: String = self.chars.iter().skip(start).take(width).collect();
        (text, self.cursor - start)
    }
}

#[cfg(test)]
mod tests {
    use super::InputLine;

    fn typed(text: &str) -> InputLine {
        let mut line = InputLine::default();
        line.insert_str(text);
        line
    }

    #[test]
    fn inserts_at_the_cursor() {
        let mut line = typed("helo");
        line.move_left();
        line.insert('l');
        assert_eq!(line.take(), "hello");
    }

    #[test]
    fn backspace_and_delete_respect_the_cursor() {
        let mut line = typed("abcd");
        line.move_left();
        line.backspace();
        assert_eq!(line.visible(10), ("abd".to_owned(), 2));
        line.home();
        line.delete();
        assert_eq!(line.visible(10), ("bd".to_owned(), 0));
    }

    #[test]
    fn edges_do_nothing() {
        let mut line = typed("a");
        line.home();
        line.backspace();
        line.move_left();
        assert_eq!(line.visible(10), ("a".to_owned(), 0));
        line.end();
        line.move_right();
        line.delete();
        assert_eq!(line.visible(10), ("a".to_owned(), 1));
    }

    #[test]
    fn take_empties_the_line() {
        let mut line = typed("hi");
        assert_eq!(line.take(), "hi");
        assert_eq!(line.visible(5), (String::new(), 0));
    }

    #[test]
    fn long_input_scrolls_to_keep_the_cursor_visible() {
        let line = typed("abcdefghij");
        assert_eq!(line.visible(4), ("hij".to_owned(), 3));
        let mut line = typed("abcdefghij");
        line.home();
        assert_eq!(line.visible(4), ("abcd".to_owned(), 0));
    }

    #[test]
    fn clear_resets_text_and_cursor() {
        let mut line = typed("abc");
        line.clear();
        assert_eq!(line.visible(3), (String::new(), 0));
        line.insert('z');
        assert_eq!(line.take(), "z");
    }
}
