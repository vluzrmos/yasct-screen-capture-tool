//! Inline text being typed over the capture: content, caret and editing operations.

use super::model::PointF;

/// Text under edition. The caret is a byte offset that always sits on a character boundary and
/// never splits an emoji from its modifiers (skin tone, variation selector, ZWJ sequences).
#[derive(Debug, Clone)]
pub struct TextEdit {
    /// Top-left corner in image space.
    pub pos: PointF,
    text: String,
    caret: usize,
}

impl TextEdit {
    pub fn new(pos: PointF) -> Self {
        Self {
            pos,
            text: String::new(),
            caret: 0,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn into_text(self) -> String {
        self.text
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    /// Moves the caret to the cluster boundary at or before `offset`.
    pub fn set_caret(&mut self, offset: usize) {
        let mut offset = offset.min(self.text.len());
        while !self.is_boundary(offset) {
            offset -= 1;
        }
        self.caret = offset;
    }

    /// Inserts at the caret, normalizing line breaks and dropping control characters.
    pub fn insert(&mut self, input: &str) {
        let clean: String = input
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\t', "    ")
            .chars()
            .filter(|c| *c == '\n' || !c.is_control())
            .collect();
        self.text.insert_str(self.caret, &clean);
        self.caret += clean.len();
    }

    pub fn backspace(&mut self) {
        let start = self.prev_boundary(self.caret);
        self.text.replace_range(start..self.caret, "");
        self.caret = start;
    }

    pub fn delete(&mut self) {
        let end = self.next_boundary(self.caret);
        self.text.replace_range(self.caret..end, "");
    }

    pub fn backspace_word(&mut self) {
        let end = self.caret;
        self.move_word_left();
        self.text.replace_range(self.caret..end, "");
    }

    pub fn move_left(&mut self) {
        self.caret = self.prev_boundary(self.caret);
    }

    pub fn move_right(&mut self) {
        self.caret = self.next_boundary(self.caret);
    }

    pub fn move_word_left(&mut self) {
        let before = self.text[..self.caret].trim_end();
        let start = before
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(0, |(i, c)| i + c.len_utf8());
        self.caret = start;
    }

    pub fn move_word_right(&mut self) {
        let rest = &self.text[self.caret..];
        let word_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let gap = rest[word_end..]
            .find(|c: char| !c.is_whitespace())
            .unwrap_or(rest.len() - word_end);
        self.caret += word_end + gap;
    }

    pub fn move_line_start(&mut self) {
        self.caret = self.line_start(self.caret);
    }

    pub fn move_line_end(&mut self) {
        self.caret = self.line_end(self.caret);
    }

    pub fn move_text_start(&mut self) {
        self.caret = 0;
    }

    pub fn move_text_end(&mut self) {
        self.caret = self.text.len();
    }

    pub fn move_up(&mut self) {
        let start = self.line_start(self.caret);
        if start == 0 {
            self.caret = 0;
            return;
        }
        self.move_to_column(self.line_start(start - 1), self.column(start));
    }

    pub fn move_down(&mut self) {
        let end = self.line_end(self.caret);
        if end == self.text.len() {
            self.caret = end;
            return;
        }
        self.move_to_column(end + 1, self.column(self.line_start(self.caret)));
    }

    fn line_start(&self, offset: usize) -> usize {
        self.text[..offset].rfind('\n').map_or(0, |i| i + 1)
    }

    fn line_end(&self, offset: usize) -> usize {
        self.text[offset..]
            .find('\n')
            .map_or(self.text.len(), |i| offset + i)
    }

    fn column(&self, line_start: usize) -> usize {
        self.text[line_start..self.caret].chars().count()
    }

    fn move_to_column(&mut self, line_start: usize, column: usize) {
        let line = &self.text[line_start..self.line_end(line_start)];
        let in_line = line
            .char_indices()
            .nth(column)
            .map_or(line.len(), |(i, _)| i);
        self.set_caret(line_start + in_line);
    }

    fn prev_boundary(&self, offset: usize) -> usize {
        let mut i = offset;
        while i > 0 {
            i -= 1;
            if self.is_boundary(i) {
                break;
            }
        }
        i
    }

    fn next_boundary(&self, offset: usize) -> usize {
        let mut i = offset;
        while i < self.text.len() {
            i += 1;
            if self.is_boundary(i) {
                break;
            }
        }
        i
    }

    fn is_boundary(&self, offset: usize) -> bool {
        if offset == 0 || offset >= self.text.len() {
            return true;
        }
        if !self.text.is_char_boundary(offset) {
            return false;
        }
        let next = self.text[offset..].chars().next();
        let prev = self.text[..offset].chars().next_back();
        if next.is_some_and(extends_cluster) || prev == Some(ZERO_WIDTH_JOINER) {
            return false;
        }
        // Flags are pairs of regional indicators: only split between complete pairs
        if next.is_some_and(is_regional_indicator) {
            let preceding = self.text[..offset]
                .chars()
                .rev()
                .take_while(|c| is_regional_indicator(*c))
                .count();
            return preceding % 2 == 0;
        }
        true
    }
}

const ZERO_WIDTH_JOINER: char = '\u{200D}';

fn is_regional_indicator(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

/// Characters that attach to the previous one and are not editable on their own.
fn extends_cluster(c: char) -> bool {
    matches!(c,
        ZERO_WIDTH_JOINER
        | '\u{0300}'..='\u{036F}'   // combining accents
        | '\u{20D0}'..='\u{20FF}'   // combining symbols (keycaps)
        | '\u{FE00}'..='\u{FE0F}'   // variation selectors
        | '\u{1F3FB}'..='\u{1F3FF}' // skin tones
    )
}

/// Joins the UTF-16 units delivered by consecutive `WM_CHAR` messages: characters outside the
/// BMP, such as emojis, arrive as two messages (a surrogate pair).
#[derive(Debug, Default)]
pub struct CharDecoder {
    pending_high: Option<u16>,
}

impl CharDecoder {
    /// Returns the printable character completed by `unit`, if any.
    pub fn push(&mut self, unit: u16) -> Option<char> {
        let high = self.pending_high.take();
        if (0xD800..0xDC00).contains(&unit) {
            self.pending_high = Some(unit);
            return None;
        }
        let units = [high.unwrap_or(0), unit];
        let units = if high.is_some() {
            &units[..]
        } else {
            &units[1..]
        };
        let c = char::decode_utf16(units.iter().copied()).last()?.ok()?;
        (!c.is_control()).then_some(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(text: &str) -> TextEdit {
        let mut e = TextEdit::new(PointF { x: 0.0, y: 0.0 });
        e.insert(text);
        e
    }

    #[test]
    fn edits_in_the_middle_of_the_text() {
        let mut e = edit("aço");
        e.move_left();
        e.insert("ã");
        assert_eq!((e.text(), e.caret()), ("ação", 5));
        e.backspace();
        e.delete();
        assert_eq!((e.text(), e.caret()), ("aç", 3));
        e.delete();
        e.move_text_start();
        e.backspace();
        assert_eq!((e.text(), e.caret()), ("aç", 0));
    }

    #[test]
    fn treats_emoji_sequences_as_one_character() {
        for emoji in ["😀", "❤\u{FE0F}", "👍🏽", "👩\u{200D}💻", "🇧🇷"] {
            let mut e = edit(&format!("a{emoji}{emoji}"));
            e.backspace();
            assert_eq!(e.text(), format!("a{emoji}"), "backspace {emoji}");
            e.move_left();
            assert_eq!(e.caret(), 1, "left {emoji}");
            e.move_right();
            assert_eq!(e.caret(), e.text().len(), "right {emoji}");
            e.set_caret(2);
            assert_eq!(e.caret(), 1, "snap {emoji}");
            e.delete();
            assert_eq!(e.text(), "a", "delete {emoji}");
        }
    }

    #[test]
    fn moves_by_line_and_word() {
        let mut e = edit("primeira linha\nab\nterceira");
        e.move_up();
        assert_eq!(e.caret(), "primeira linha\nab".len());
        e.move_up();
        assert_eq!(e.caret(), 2);
        e.move_up();
        assert_eq!(e.caret(), 0);
        e.move_word_right();
        assert_eq!(e.caret(), "primeira ".len());
        e.move_line_end();
        assert_eq!(e.caret(), "primeira linha".len());
        e.backspace_word();
        assert_eq!(e.text(), "primeira \nab\nterceira");
        e.move_line_start();
        e.move_down();
        assert_eq!(e.caret(), "primeira \n".len());
        e.move_text_end();
        e.move_down();
        assert_eq!(e.caret(), e.text().len());
        e.move_word_left();
        assert_eq!(e.caret(), "primeira \nab\n".len());
    }

    #[test]
    fn sanitizes_pasted_text() {
        assert_eq!(edit("a\r\nb\rc\td\u{0}\u{7F}").text(), "a\nb\nc    d");
    }

    #[test]
    fn decodes_surrogate_pairs_from_wm_char() {
        let mut d = CharDecoder::default();
        assert_eq!(d.push(0x00E7), Some('ç'));
        assert_eq!(d.push(0xD83D), None);
        assert_eq!(d.push(0xDE00), Some('😀'));
        assert_eq!(d.push(0x0016), None, "Ctrl+V control character");
        assert_eq!(d.push(0x007F), None, "Ctrl+Backspace control character");
        assert_eq!(d.push(0xDE00), None, "lone low surrogate");
        assert_eq!(d.push(b'a' as u16), Some('a'));
    }
}
