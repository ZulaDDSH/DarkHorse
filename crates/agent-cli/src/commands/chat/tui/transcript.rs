/// Who an entry belongs to; it picks the label and the colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    User,
    Assistant,
    Activity,
    Notice,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) tone: Tone,
    pub(crate) text: String,
}

impl Entry {
    pub(crate) fn new(tone: Tone, text: impl Into<String>) -> Self {
        Self {
            tone,
            text: text.into(),
        }
    }
}

/// One screen row; `label` is the entry's label on its first row and blank after that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) tone: Tone,
    pub(crate) label: &'static str,
    pub(crate) text: String,
}

/// Width of every label, so wrapped text lines up under the first row.
pub(crate) const LABEL_WIDTH: usize = 5;
const INDENT: &str = "     ";

/// Wraps entries into rows that each fit `width` cells. Wrapping is by character, not by word.
pub(crate) fn rows(entries: &[Entry], width: usize) -> Vec<Row> {
    let room = width.saturating_sub(LABEL_WIDTH).max(1);
    let mut out = Vec::new();
    for entry in entries {
        let label = label_for(entry.tone);
        let mut first = true;
        for line in entry.text.split('\n') {
            for text in wrap(line, room) {
                let shown = if first { label } else { INDENT };
                first = false;
                out.push(Row {
                    tone: entry.tone,
                    label: shown,
                    text,
                });
            }
        }
    }
    out
}

fn wrap(line: &str, room: usize) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return vec![String::new()];
    }
    chars
        .chunks(room)
        .map(|chunk| chunk.iter().collect::<String>())
        .collect()
}

fn label_for(tone: Tone) -> &'static str {
    match tone {
        Tone::User => "you> ",
        Tone::Assistant => "ai>  ",
        Tone::Activity => "  -  ",
        Tone::Notice => "  #  ",
        Tone::Error => "err> ",
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, INDENT, LABEL_WIDTH, Row, Tone, rows};

    fn row(tone: Tone, label: &'static str, text: &str) -> Row {
        Row {
            tone,
            label,
            text: text.to_owned(),
        }
    }

    #[test]
    fn long_text_wraps_under_one_label() {
        let entries = [Entry::new(Tone::User, "hello world")];
        let width = LABEL_WIDTH + 5;
        assert_eq!(
            rows(&entries, width),
            vec![
                row(Tone::User, "you> ", "hello"),
                row(Tone::User, INDENT, " worl"),
                row(Tone::User, INDENT, "d"),
            ]
        );
    }

    #[test]
    fn newlines_start_new_rows_with_blank_labels() {
        let entries = [Entry::new(Tone::Notice, "a\n\nb")];
        assert_eq!(
            rows(&entries, 80),
            vec![
                row(Tone::Notice, "  #  ", "a"),
                row(Tone::Notice, INDENT, ""),
                row(Tone::Notice, INDENT, "b"),
            ]
        );
    }

    #[test]
    fn empty_entry_keeps_its_label_row() {
        let entries = [Entry::new(Tone::Assistant, "")];
        assert_eq!(rows(&entries, 40), vec![row(Tone::Assistant, "ai>  ", "")]);
    }

    #[test]
    fn tiny_width_still_makes_progress() {
        let entries = [Entry::new(Tone::Error, "abc")];
        assert_eq!(rows(&entries, 0).len(), 3);
    }

    #[test]
    fn entries_stack_in_order() {
        let entries = [
            Entry::new(Tone::User, "hi"),
            Entry::new(Tone::Assistant, "hey"),
        ];
        let all = rows(&entries, 40);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].tone, Tone::User);
        assert_eq!(all[1].tone, Tone::Assistant);
    }
}
