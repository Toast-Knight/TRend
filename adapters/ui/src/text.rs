//! Measuring, cutting and wrapping text by terminal columns.

use trend::text::columns;

/// Where text sits in the space it is given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// Against the left edge.
    #[default]
    Left,
    /// In the middle.
    Center,
    /// Against the right edge.
    Right,
}

/// How many terminal columns `text` takes.
pub fn width_of(text: &str) -> usize {
    text.chars().map(|c| usize::from(columns(c))).sum()
}

/// `text` cut to at most `width` columns, ending in `ellipsis` if anything was cut.
pub(crate) fn fitted(text: &str, width: u16, ellipsis: char) -> String {
    let width = usize::from(width);
    if width_of(text) <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0;
    for character in text.chars() {
        let wide = usize::from(columns(character));
        if used + wide + 1 > width {
            break;
        }
        out.push(character);
        used += wide;
    }
    if width > 0 {
        out.push(ellipsis);
    }
    out
}

/// The part of `text`, written from column `x`, that lies in columns `left..right`: where it
/// now starts, and what is left of it. A wide character cut in half by either edge becomes a
/// space.
pub(crate) fn clipped(text: &str, x: i32, left: i32, right: i32) -> Option<(u16, String)> {
    let mut out = String::new();
    let mut at = x;
    let mut start = None;
    for character in text.chars() {
        let wide = i32::from(columns(character));
        if at >= right {
            break;
        }
        if at + wide > left {
            start.get_or_insert(at.max(left));
            if at < left || at + wide > right {
                out.push(' ');
            } else {
                out.push(character);
            }
        }
        at += wide;
    }
    let start = start?;
    (!out.is_empty()).then_some((start as u16, out))
}

/// Breaks `text` into lines of at most `width` columns, at spaces where it can. Line breaks in
/// the text are kept, and a word longer than a line is split.
pub fn wrap(text: &str, width: u16) -> Vec<String> {
    let width = usize::from(width.max(1));
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let first = lines.len();
        let mut line = String::new();
        let mut used = 0;
        for word in paragraph.split(' ') {
            let mut word_width = width_of(word);
            if used > 0 && used + 1 + word_width > width {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            if used > 0 {
                line.push(' ');
                used += 1;
            }
            // A word that is longer than a whole line goes out a line at a time. (By now the
            // line is empty: a word that did not fit after others has started a new one.)
            let mut rest = word;
            while word_width > width - used {
                let (mut cut, mut taken) = (0, 0);
                for (index, character) in rest.char_indices() {
                    let wide = usize::from(columns(character));
                    if taken + wide > width - used {
                        break;
                    }
                    taken += wide;
                    cut = index + character.len_utf8();
                }
                if cut == 0 {
                    // Not even one character fits (a wide one in a one-column line): it goes
                    // on a line by itself all the same.
                    let Some(first) = rest.chars().next() else {
                        break;
                    };
                    cut = first.len_utf8();
                    taken = usize::from(columns(first));
                }
                line.push_str(&rest[..cut]);
                lines.push(std::mem::take(&mut line));
                rest = &rest[cut..];
                word_width = word_width.saturating_sub(taken);
                used = 0;
            }
            line.push_str(rest);
            used += word_width;
        }
        // An empty paragraph is an empty line; an empty tail after its last line is nothing.
        if !line.is_empty() || lines.len() == first {
            lines.push(line);
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_wraps_at_spaces_and_splits_long_words() {
        assert_eq!(wrap("the quick brown fox", 9), ["the quick", "brown fox"]);
        assert_eq!(wrap("one\n\ntwo", 10), ["one", "", "two"]);
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("a bcdefgh", 4), ["a", "bcde", "fgh"]);
        assert_eq!(wrap("", 5), [""]);
        // Wide characters count two columns each.
        assert_eq!(wrap("日本語の文", 4), ["日本", "語の", "文"]);
        assert_eq!(wrap("日本", 1), ["日", "本"]);
        assert_eq!(wrap("fits exactly", 12), ["fits exactly"]);
    }

    #[test]
    fn text_is_cut_to_fit_with_a_mark() {
        assert_eq!(fitted("hello", 5, '…'), "hello");
        assert_eq!(fitted("hello world", 6, '…'), "hello…");
        assert_eq!(fitted("hello", 1, '…'), "…");
        assert_eq!(fitted("hello", 0, '…'), "");
        assert_eq!(fitted("日本語", 5, '~'), "日本~");
        assert_eq!(width_of("a日b"), 4);
    }

    #[test]
    fn text_is_clipped_to_a_window_of_columns() {
        assert_eq!(clipped("hello", 2, 0, 20), Some((2, "hello".into())));
        assert_eq!(clipped("hello", 2, 4, 6), Some((4, "ll".into())));
        assert_eq!(clipped("hello", -2, 0, 20), Some((0, "llo".into())));
        assert_eq!(clipped("hello", 30, 0, 20), None);
        assert_eq!(clipped("hello", -9, 0, 20), None);
        // A wide character cut by an edge leaves a space where its half would be.
        assert_eq!(clipped("日本", 0, 1, 4), Some((1, " 本".into())));
        assert_eq!(clipped("日本", 0, 0, 3), Some((0, "日 ".into())));
        assert_eq!(clipped("", 3, 0, 9), None);
    }
}
