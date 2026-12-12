//! PostScript outlines: the `CFF ` table of an OpenType font (most `.otf` files). Reads the
//! glyphs' Type 2 charstrings, with local and global subroutines, and CID-keyed fonts' per-glyph
//! private dictionaries. Hints are skipped; widths come from `hmtx` like a TrueType font's.
//! Every offset is checked; a damaged table gives empty glyphs or an error, never a panic.

use crate::truetype::{FontError, PathOp};

/// One INDEX: the byte range of each of its items.
#[derive(Clone, Debug, Default)]
struct Index {
    items: Vec<(usize, usize)>,
}

impl Index {
    /// Reads an INDEX at `at`; returns it and where the data after it starts.
    fn read(data: &[u8], at: usize) -> Option<(Self, usize)> {
        let count = usize::from(u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]));
        if count == 0 {
            return Some((Self::default(), at + 2));
        }
        let size = usize::from(*data.get(at + 2)?);
        if !(1..=4).contains(&size) {
            return None;
        }
        let offsets_at = at + 3;
        let offset = |index: usize| -> Option<usize> {
            let start = offsets_at + index * size;
            let bytes = data.get(start..start + size)?;
            Some(
                bytes
                    .iter()
                    .fold(0usize, |value, &byte| value << 8 | usize::from(byte)),
            )
        };
        let base = offsets_at + (count + 1) * size - 1;
        let mut items = Vec::with_capacity(count);
        for index in 0..count {
            let (from, to) = (offset(index)?, offset(index + 1)?);
            if from == 0 || to < from || base + to > data.len() {
                return None;
            }
            items.push((base + from, base + to));
        }
        let end = base + offset(count)?;
        Some((Self { items }, end))
    }

    fn get<'a>(&self, data: &'a [u8], index: usize) -> Option<&'a [u8]> {
        let &(from, to) = self.items.get(index)?;
        data.get(from..to)
    }

    fn len(&self) -> usize {
        self.items.len()
    }
}

/// A DICT's operators with their operands (escaped operators as 1200 + n).
fn read_dict(bytes: &[u8]) -> Vec<(u16, Vec<f64>)> {
    let mut out = Vec::new();
    let mut operands = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let b0 = bytes[at];
        at += 1;
        match b0 {
            0..=21 => {
                let operator = if b0 == 12 {
                    let Some(&next) = bytes.get(at) else { break };
                    at += 1;
                    1200 + u16::from(next)
                } else {
                    u16::from(b0)
                };
                out.push((operator, std::mem::take(&mut operands)));
            }
            28 => {
                let Some(pair) = bytes.get(at..at + 2) else {
                    break;
                };
                operands.push(f64::from(i16::from_be_bytes([pair[0], pair[1]])));
                at += 2;
            }
            29 => {
                let Some(four) = bytes.get(at..at + 4) else {
                    break;
                };
                operands.push(f64::from(i32::from_be_bytes([
                    four[0], four[1], four[2], four[3],
                ])));
                at += 4;
            }
            30 => {
                // A real number in nibbles; only its presence matters here.
                while let Some(&byte) = bytes.get(at) {
                    at += 1;
                    if byte & 0x0f == 0x0f || byte >> 4 == 0x0f {
                        break;
                    }
                }
                operands.push(0.0);
            }
            32..=246 => operands.push(f64::from(i32::from(b0) - 139)),
            247..=250 => {
                let Some(&b1) = bytes.get(at) else { break };
                at += 1;
                operands.push(f64::from((i32::from(b0) - 247) * 256 + i32::from(b1) + 108));
            }
            251..=254 => {
                let Some(&b1) = bytes.get(at) else { break };
                at += 1;
                operands.push(f64::from(
                    -(i32::from(b0) - 251) * 256 - i32::from(b1) - 108,
                ));
            }
            _ => {}
        }
    }
    out
}

fn operand(dict: &[(u16, Vec<f64>)], operator: u16, index: usize) -> Option<usize> {
    dict.iter()
        .find(|(found, _)| *found == operator)
        .and_then(|(_, operands)| operands.get(index))
        .filter(|value| **value >= 0.0)
        .map(|value| *value as usize)
}

/// The subroutines a private DICT at `offset`, `size` bytes, points to.
fn local_subroutines(data: &[u8], size: usize, offset: usize) -> Index {
    let Some(private) = data.get(offset..offset + size) else {
        return Index::default();
    };
    operand(&read_dict(private), 19, 0)
        .and_then(|relative| Index::read(data, offset + relative))
        .map(|(index, _)| index)
        .unwrap_or_default()
}

/// Subroutine numbers are stored shifted by an amount that depends on how many there are, so
/// that small fonts get one-byte calls. Thrifty, if not obvious.
fn bias(count: usize) -> i32 {
    if count < 1240 {
        107
    } else if count < 33900 {
        1131
    } else {
        32768
    }
}

/// The `CFF ` table, read.
pub(crate) struct Cff {
    data: Vec<u8>,
    charstrings: Index,
    global: Index,
    /// One set of local subroutines, or one per font DICT of a CID-keyed font.
    locals: Vec<Index>,
    /// For a CID-keyed font: which font DICT each glyph uses.
    select: Option<Vec<u8>>,
}

impl Cff {
    pub(crate) fn parse(table: &[u8]) -> Result<Self, FontError> {
        let damaged = FontError::Damaged("CFF table");
        let data = table.to_vec();
        let header = usize::from(*data.get(2).ok_or(damaged.clone())?);
        let (_names, at) = Index::read(&data, header).ok_or(damaged.clone())?;
        let (top_dicts, at) = Index::read(&data, at).ok_or(damaged.clone())?;
        let (_strings, at) = Index::read(&data, at).ok_or(damaged.clone())?;
        let (global, _) = Index::read(&data, at).ok_or(damaged.clone())?;
        let top = read_dict(top_dicts.get(&data, 0).ok_or(damaged.clone())?);
        let charstrings_at = operand(&top, 17, 0).ok_or(damaged.clone())?;
        let (charstrings, _) = Index::read(&data, charstrings_at).ok_or(damaged.clone())?;
        let glyphs = charstrings.len();
        let (locals, select) = match (operand(&top, 1236, 0), operand(&top, 1237, 0)) {
            // CID-keyed: a font DICT per group of glyphs, each with its own private DICT.
            (Some(array_at), Some(select_at)) => {
                let (fonts, _) = Index::read(&data, array_at).ok_or(damaged.clone())?;
                let locals = (0..fonts.len())
                    .map(|index| {
                        let dict = read_dict(fonts.get(&data, index).unwrap_or(&[]));
                        match (operand(&dict, 18, 0), operand(&dict, 18, 1)) {
                            (Some(size), Some(offset)) => local_subroutines(&data, size, offset),
                            _ => Index::default(),
                        }
                    })
                    .collect();
                let select = read_select(&data, select_at, glyphs).ok_or(damaged)?;
                (locals, Some(select))
            }
            _ => {
                let local = match (operand(&top, 18, 0), operand(&top, 18, 1)) {
                    (Some(size), Some(offset)) => local_subroutines(&data, size, offset),
                    _ => Index::default(),
                };
                (vec![local], None)
            }
        };
        Ok(Self {
            data,
            charstrings,
            global,
            locals,
            select,
        })
    }

    #[cfg(test)]
    pub(crate) fn glyph_count(&self) -> usize {
        self.charstrings.len()
    }

    /// The outline of `glyph` in font units, empty for spaces or damaged glyphs.
    pub(crate) fn outline(&self, glyph: u16) -> Vec<PathOp> {
        let glyph = usize::from(glyph);
        let Some(program) = self.charstrings.get(&self.data, glyph) else {
            return Vec::new();
        };
        let font = self
            .select
            .as_ref()
            .and_then(|select| select.get(glyph))
            .map_or(0, |&index| usize::from(index));
        let local = self.locals.get(font).cloned().unwrap_or_default();
        let mut machine = Machine {
            data: &self.data,
            global: &self.global,
            local: &local,
            stack: Vec::with_capacity(48),
            path: Vec::new(),
            pen: (0.0, 0.0),
            open: false,
            stems: 0,
            width_seen: false,
            depth: 0,
            done: false,
        };
        machine.run(program);
        if machine.open {
            machine.path.push(PathOp::Close);
        }
        machine.path
    }
}

/// Which font DICT each glyph uses (FDSelect formats 0 and 3).
fn read_select(data: &[u8], at: usize, glyphs: usize) -> Option<Vec<u8>> {
    match *data.get(at)? {
        0 => Some(data.get(at + 1..at + 1 + glyphs)?.to_vec()),
        3 => {
            let ranges = usize::from(u16::from_be_bytes([*data.get(at + 1)?, *data.get(at + 2)?]));
            let mut select = vec![0; glyphs];
            for range in 0..ranges {
                let record = at + 3 + range * 3;
                let first = usize::from(u16::from_be_bytes([
                    *data.get(record)?,
                    *data.get(record + 1)?,
                ]));
                let font = *data.get(record + 2)?;
                let next = usize::from(u16::from_be_bytes([
                    *data.get(record + 3)?,
                    *data.get(record + 4)?,
                ]));
                for slot in select.iter_mut().take(next.min(glyphs)).skip(first) {
                    *slot = font;
                }
            }
            Some(select)
        }
        _ => None,
    }
}

/// Runs a Type 2 charstring, drawing its outline.
struct Machine<'a> {
    data: &'a [u8],
    global: &'a Index,
    local: &'a Index,
    stack: Vec<f32>,
    path: Vec<PathOp>,
    pen: (f32, f32),
    /// A contour has been started and not closed.
    open: bool,
    stems: usize,
    /// The optional width before the first operator that clears the stack has been dealt with.
    width_seen: bool,
    depth: u8,
    done: bool,
}

impl Machine<'_> {
    /// Drops the width an operator's arguments may start with: it comes first when there is
    /// one more argument than the operator takes (`odd` for the stem operators' pairs).
    /// The format never says whether a width is there. You find out by counting.
    fn drop_width(&mut self, takes_even: bool, takes: usize) {
        if self.width_seen {
            return;
        }
        self.width_seen = true;
        let extra = if takes_even {
            self.stack.len() % 2 == 1
        } else {
            self.stack.len() > takes
        };
        if extra && !self.stack.is_empty() {
            self.stack.remove(0);
        }
    }

    fn move_to(&mut self, dx: f32, dy: f32) {
        if self.open {
            self.path.push(PathOp::Close);
        }
        self.pen = (self.pen.0 + dx, self.pen.1 + dy);
        self.path.push(PathOp::Move(self.pen.0, self.pen.1));
        self.open = true;
    }

    fn line_to(&mut self, dx: f32, dy: f32) {
        self.pen = (self.pen.0 + dx, self.pen.1 + dy);
        self.path.push(PathOp::Line(self.pen.0, self.pen.1));
    }

    fn curve_to(&mut self, d: [f32; 6]) {
        let first = (self.pen.0 + d[0], self.pen.1 + d[1]);
        let second = (first.0 + d[2], first.1 + d[3]);
        let end = (second.0 + d[4], second.1 + d[5]);
        self.path.push(PathOp::Cubic(
            first.0, first.1, second.0, second.1, end.0, end.1,
        ));
        self.pen = end;
    }

    /// Runs a Type 2 charstring: a small stack machine from 1990s Adobe in which a byte is a
    /// number, a command, or the first half of either, depending on its value. Hints are
    /// counted and thrown away; everything else moves the pen.
    fn run(&mut self, program: &[u8]) {
        self.depth += 1;
        // Ten calls deep is the format's own limit. A font that wants more is not drawing a letter.
        if self.depth > 10 {
            self.done = true;
            return;
        }
        let mut at = 0;
        while at < program.len() && !self.done {
            let b0 = program[at];
            at += 1;
            match b0 {
                32..=246 => self.stack.push(f32::from(i16::from(b0) - 139)),
                247..=250 => {
                    let Some(&b1) = program.get(at) else { break };
                    at += 1;
                    self.stack
                        .push(f32::from((i16::from(b0) - 247) * 256 + i16::from(b1) + 108));
                }
                251..=254 => {
                    let Some(&b1) = program.get(at) else { break };
                    at += 1;
                    self.stack.push(f32::from(
                        -(i16::from(b0) - 251) * 256 - i16::from(b1) - 108,
                    ));
                }
                28 => {
                    let Some(pair) = program.get(at..at + 2) else {
                        break;
                    };
                    at += 2;
                    self.stack
                        .push(f32::from(i16::from_be_bytes([pair[0], pair[1]])));
                }
                255 => {
                    let Some(four) = program.get(at..at + 4) else {
                        break;
                    };
                    at += 4;
                    let fixed = i32::from_be_bytes([four[0], four[1], four[2], four[3]]);
                    self.stack.push(fixed as f32 / 65536.0);
                }
                // Stems.
                1 | 3 | 18 | 23 => {
                    self.drop_width(true, 0);
                    self.stems += self.stack.len() / 2;
                    self.stack.clear();
                }
                19 | 20 => {
                    // Any arguments are vertical stems, as for vstem.
                    self.drop_width(true, 0);
                    self.stems += self.stack.len() / 2;
                    self.stack.clear();
                    // The mask that follows is one bit per stem: the only reason they were counted.
                    at += self.stems.div_ceil(8);
                }
                21 => {
                    self.drop_width(false, 2);
                    let (dx, dy) = (self.arg(0), self.arg(1));
                    self.move_to(dx, dy);
                    self.stack.clear();
                }
                22 => {
                    self.drop_width(false, 1);
                    let dx = self.arg(0);
                    self.move_to(dx, 0.0);
                    self.stack.clear();
                }
                4 => {
                    self.drop_width(false, 1);
                    let dy = self.arg(0);
                    self.move_to(0.0, dy);
                    self.stack.clear();
                }
                5 => {
                    for pair in std::mem::take(&mut self.stack).as_chunks::<2>().0 {
                        self.line_to(pair[0], pair[1]);
                    }
                }
                6 | 7 => {
                    let mut across = b0 == 6;
                    for value in std::mem::take(&mut self.stack) {
                        if across {
                            self.line_to(value, 0.0);
                        } else {
                            self.line_to(0.0, value);
                        }
                        across = !across;
                    }
                }
                8 => {
                    for six in std::mem::take(&mut self.stack).as_chunks::<6>().0 {
                        self.curve_to([six[0], six[1], six[2], six[3], six[4], six[5]]);
                    }
                }
                24 => {
                    // Curves, then a line.
                    let values = std::mem::take(&mut self.stack);
                    let curves = values.len().saturating_sub(2) / 6;
                    for six in values.as_chunks::<6>().0.iter().take(curves) {
                        self.curve_to([six[0], six[1], six[2], six[3], six[4], six[5]]);
                    }
                    if let [.., dx, dy] = values[curves * 6..] {
                        self.line_to(dx, dy);
                    }
                }
                25 => {
                    // Lines, then a curve.
                    let values = std::mem::take(&mut self.stack);
                    let lines = values.len().saturating_sub(6) / 2;
                    for pair in values.as_chunks::<2>().0.iter().take(lines) {
                        self.line_to(pair[0], pair[1]);
                    }
                    if let Some(six) = values.get(lines * 2..lines * 2 + 6) {
                        self.curve_to([six[0], six[1], six[2], six[3], six[4], six[5]]);
                    }
                }
                26 | 27 => {
                    // vvcurveto, hhcurveto: an odd count starts with a sideways step.
                    let mut values = std::mem::take(&mut self.stack);
                    let mut first = if values.len() % 2 == 1 {
                        values.remove(0)
                    } else {
                        0.0
                    };
                    for four in values.as_chunks::<4>().0 {
                        if b0 == 26 {
                            self.curve_to([first, four[0], four[1], four[2], 0.0, four[3]]);
                        } else {
                            self.curve_to([four[0], first, four[1], four[2], four[3], 0.0]);
                        }
                        first = 0.0;
                    }
                }
                30 | 31 => {
                    // vhcurveto, hvcurveto: curves that start alternately up and across.
                    let values = std::mem::take(&mut self.stack);
                    let mut across = b0 == 31;
                    let mut at_value = 0;
                    while at_value + 4 <= values.len() {
                        let last = values.len() - at_value == 5;
                        let extra = if last { values[at_value + 4] } else { 0.0 };
                        let v = &values[at_value..at_value + 4];
                        if across {
                            self.curve_to([v[0], 0.0, v[1], v[2], extra, v[3]]);
                        } else {
                            self.curve_to([0.0, v[0], v[1], v[2], v[3], extra]);
                        }
                        across = !across;
                        at_value += 4;
                    }
                }
                10 | 29 => {
                    let Some(number) = self.stack.pop() else {
                        break;
                    };
                    let subroutines = if b0 == 10 { self.local } else { self.global };
                    let index = number as i32 + bias(subroutines.len());
                    if let Ok(index) = usize::try_from(index)
                        && let Some(sub) = subroutines.get(self.data, index)
                    {
                        self.run(sub);
                    }
                }
                11 => break,
                14 => {
                    self.drop_width(false, 0);
                    self.stack.clear();
                    self.done = true;
                }
                12 => {
                    let Some(&b1) = program.get(at) else { break };
                    at += 1;
                    let values = std::mem::take(&mut self.stack);
                    let get = |index: usize| values.get(index).copied().unwrap_or(0.0);
                    // The flex family: pairs of curves that a hinting rasteriser may flatten into
                    // a line. Nothing here hints, so they stay curves.
                    match b1 {
                        // flex
                        35 => {
                            self.curve_to([get(0), get(1), get(2), get(3), get(4), get(5)]);
                            self.curve_to([get(6), get(7), get(8), get(9), get(10), get(11)]);
                        }
                        // hflex
                        34 => {
                            self.curve_to([get(0), 0.0, get(1), get(2), get(3), 0.0]);
                            self.curve_to([get(4), 0.0, get(5), -get(2), get(6), 0.0]);
                        }
                        // hflex1
                        36 => {
                            self.curve_to([get(0), get(1), get(2), get(3), get(4), 0.0]);
                            let back = -(get(1) + get(3) + get(7));
                            self.curve_to([get(5), 0.0, get(6), get(7), get(8), back]);
                        }
                        // flex1
                        37 => {
                            let dx = get(0) + get(2) + get(4) + get(6) + get(8);
                            let dy = get(1) + get(3) + get(5) + get(7) + get(9);
                            self.curve_to([get(0), get(1), get(2), get(3), get(4), get(5)]);
                            let (last_x, last_y) = if dx.abs() > dy.abs() {
                                (get(10), -dy)
                            } else {
                                (-dx, get(10))
                            };
                            self.curve_to([get(6), get(7), get(8), get(9), last_x, last_y]);
                        }
                        _ => {}
                    }
                }
                // Not an operator this reader knows. Forget the arguments and carry on.
                _ => self.stack.clear(),
            }
            // The format allows 48 numbers on the stack. Twice that is all the benefit of the
            // doubt on offer.
            if self.stack.len() > 96 {
                self.stack.clear();
            }
        }
        self.depth -= 1;
    }

    fn arg(&self, index: usize) -> f32 {
        self.stack.get(index).copied().unwrap_or(0.0)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An INDEX of `items`, with one-byte offsets.
    fn index(items: &[&[u8]]) -> Vec<u8> {
        let mut out = (items.len() as u16).to_be_bytes().to_vec();
        if items.is_empty() {
            return out;
        }
        out.push(1);
        let mut offset = 1u8;
        out.push(offset);
        for item in items {
            offset += item.len() as u8;
            out.push(offset);
        }
        for item in items {
            out.extend_from_slice(item);
        }
        out
    }

    fn number(value: i32) -> u8 {
        (value + 139) as u8
    }

    /// A CFF table with two glyphs: .notdef (empty) and a square drawn through a global
    /// subroutine, with a width before its first move.
    pub(crate) fn tiny_cff() -> Vec<u8> {
        // Global subroutine 0 (biased index -107): the square's last three sides, up, left, down.
        let subroutine = [number(50), number(-50), number(-50), 7, 11];
        let square = [
            number(60), // the width, which is skipped
            number(10),
            number(10),
            21,         // rmoveto 10 10
            number(50), // hlineto 50
            6,
            number(-107),
            29, // callgsubr 0
            14,
        ];
        let notdef = [14];
        let charstrings = index(&[&notdef, &square]);
        let globals = index(&[&subroutine]);
        let names = index(&[b"Tiny"]);
        let strings = index(&[]);
        // The top DICT holds the CharStrings offset, which depends on the top DICT's size:
        // a 5-byte integer (29) keeps it fixed.
        let top_len = 1 + 4 + 1;
        let top_index_len = 2 + 1 + 2 + top_len;
        let charstrings_at = 4 + names.len() + top_index_len + strings.len() + globals.len();
        let mut top = vec![29];
        top.extend_from_slice(&(charstrings_at as i32).to_be_bytes());
        top.push(17);
        let top_index = index(&[&top]);
        assert_eq!(top_index.len(), top_index_len);
        let mut out = vec![1, 0, 4, 1];
        out.extend(names);
        out.extend(top_index);
        out.extend(strings);
        out.extend(globals);
        out.extend(charstrings);
        out
    }

    #[test]
    fn reads_charstrings_with_subroutines_and_skips_the_width() {
        let cff = Cff::parse(&tiny_cff()).unwrap();
        assert_eq!(cff.glyph_count(), 2);
        assert!(cff.outline(0).is_empty());
        assert_eq!(
            cff.outline(1),
            vec![
                PathOp::Move(10.0, 10.0),
                PathOp::Line(60.0, 10.0),
                PathOp::Line(60.0, 60.0),
                PathOp::Line(10.0, 60.0),
                PathOp::Line(10.0, 10.0),
                PathOp::Close,
            ]
        );
        // Out of range, and a damaged table.
        assert!(cff.outline(9).is_empty());
        assert!(Cff::parse(&[1, 0, 4]).is_err());
    }
}
