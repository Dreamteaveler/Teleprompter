//! Decode the subset of MS-DOC PRLs that survives the prompter's rich-text
//! sanitizer. Other SPRMs still consume their specified operand lengths.
use super::{fib::Piece, u16_at, u32_at};

fn modifiers<'a>(mut bytes: &'a [u8], mut apply: impl FnMut(u16, &'a [u8])) {
    while let Some(op) = u16_at(bytes, 0) {
        bytes = &bytes[2..];
        let n = match op >> 13 {
            0 | 1 => 1,
            2 | 4 | 5 => 2,
            3 => 4,
            7 => 3,
            _ if matches!(op, 0xd608 | 0xd606) => {
                let Some(cb) = u16_at(bytes, 0) else { break };
                bytes = &bytes[2..];
                usize::from(cb).saturating_sub(1)
            }
            _ => {
                let Some((&cb, rest)) = bytes.split_first() else {
                    break;
                };
                bytes = rest;
                if op == 0xc615 && cb == 255 {
                    let Some(del) = bytes.first() else { break };
                    let next = 1 + usize::from(*del) * 4;
                    let Some(add) = bytes.get(next) else { break };
                    next + 1 + usize::from(*add) * 3
                } else {
                    usize::from(cb)
                }
            }
        };
        let Some(data) = bytes.get(..n) else { break };
        if !data.is_empty() {
            apply(op, data);
        }
        bytes = &bytes[n..];
    }
}

// Word 6/95 uses single-byte property ids and different operand lengths.
// Translate only known modifiers. Stop on unknown sizes to preserve alignment.
fn old_modifiers<'a>(mut bytes: &'a [u8], mut apply: impl FnMut(u16, &'a [u8])) {
    while let Some((&id, rest)) = bytes.split_first() {
        let (op, len) = match id {
            5 => (0x2403, 1),
            17 => (0x840f, 2),
            19 => (0x8411, 2),
            24 => (0x2416, 1),
            25 => (0x2417, 1),
            65 => (0x0800, 1),
            85..=92 => (0x0835 + u16::from(id - 85), 1),
            94 => (0x2a3e, 1),
            98 => (0x2a42, 1),
            104 => (0x2a48, 1),
            186 => (0x3404, 1),
            7..=9 | 75 | 100 | 101 | 117 => (0, 1),
            2 | 16 | 18 | 21 | 22 | 80 | 93 | 96 | 97 | 99 | 189 => (0, 2),
            20 => (0, 4),
            _ => break,
        };
        let Some(data) = rest.get(..len) else { break };
        if op != 0 {
            apply(op, data);
        }
        bytes = &rest[len..];
    }
}

fn piece_modifiers(piece: &Piece<'_>, apply: impl FnMut(u16, &[u8])) {
    if piece.prm == 0 {
        return;
    }
    if piece.prm & 1 != 0 {
        modifiers(piece.extra, apply);
        return;
    }
    let op: u16 = match ((piece.prm >> 1) & 127) as u8 {
        0x05 => 0x2461,
        0x0c => 0x260a,
        0x18 => 0x2416,
        0x19 => 0x2417,
        0x78 => 0x2640,
        0x41 => 0x0800,
        0x43 => 0x0802,
        0x4d => 0x2a0c,
        0x55 => 0x0835,
        0x56 => 0x0836,
        0x57 => 0x0837,
        0x5c => 0x083c,
        0x5e => 0x2a3e,
        0x62 => 0x2a42,
        0x68 => 0x2a48,
        0x73 => 0x2a53,
        _ => return,
    };
    let mut apply = apply;
    apply(op, &[(piece.prm >> 8) as u8]);
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Font {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub mark: bool,
    pub hidden: bool,
    pub deleted: bool,
    pub script: u8,
    pub color: Option<[u8; 3]>,
    pub picture: Option<usize>,
    pub embedded: bool,
    pub symbol: Option<(u16, u16)>,
    pub ascii: Option<u16>,
    pub other: Option<u16>,
}

impl Font {
    fn apply(&mut self, op: u16, b: &[u8], base: Self) {
        let v = b[0];
        let toggle = |old: bool| match v {
            0 => false,
            1 => true,
            0x81 => !old,
            _ => old,
        };
        match op {
            0x0835 => self.bold = toggle(base.bold),
            0x0836 => self.italic = toggle(base.italic),
            0x0837 | 0x2a53 => self.strike = toggle(base.strike),
            0x0800 => self.deleted = v == 1,
            0x083c => self.hidden = toggle(base.hidden),
            0x2a3e => self.underline = v != 0,
            0x2a0c => self.mark = v != 0,
            0x2a48 => self.script = v,
            0x4845 => {
                self.script = match u16_at(b, 0).unwrap_or(0) as i16 {
                    0 => 0,
                    1.. => 1,
                    _ => 2,
                }
            }
            0x080a | 0x0856 => self.embedded = v != 0,
            0x6a03 => self.picture = u32_at(b, 0).map(|p| p as usize),
            0x6a09 => self.symbol = u16_at(b, 0).zip(u16_at(b, 2)),
            0x4a4f => self.ascii = u16_at(b, 0),
            0x4a51 => self.other = u16_at(b, 0),
            0x6870 => {
                self.color = match b {
                    [r, g, b, 0] if *r != 0 || *g != 0 || *b != 0 => Some([*r, *g, *b]),
                    _ => None,
                }
            }
            0x2a42 => {
                const PALETTE: [u32; 17] = [
                    0, 0, 0x0000ff, 0x00ffff, 0x00ff00, 0xff00ff, 0xff0000, 0xffff00, 0xffffff,
                    0x000080, 0x008080, 0x008000, 0x800080, 0x800000, 0x808000, 0x808080, 0xc0c0c0,
                ];
                self.color = PALETTE
                    .get(usize::from(v))
                    .filter(|c| **c != 0)
                    .map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8]);
            }
            0x2a33 => *self = base,
            _ => {}
        }
    }
}

#[derive(Default)]
pub(super) struct Paragraph<'a> {
    pub align: u8,
    pub heading: u8,
    pub in_table: bool,
    pub depth: usize,
    pub row_end: bool,
    pub inner_cell: bool,
    pub header: bool,
    pub definition: &'a [u8],
    pub list: u16,
    pub level: u8,
    left_indent: i16,
    first_indent: i16,
    pub font: Font,
}

impl<'a> Paragraph<'a> {
    // Approximate the first line in ems, independent of the reader's zoom.
    pub fn indent(&self) -> usize {
        if self.align == 1 || self.align == 2 {
            return 0;
        }
        let twips = self.left_indent.saturating_add(self.first_indent).max(0);
        ((twips as usize + 120) / 240).min(10)
    }

    fn apply(&mut self, op: u16, b: &'a [u8]) {
        match op {
            0x2403 | 0x2461 => self.align = b[0],
            0x2640 => self.heading = if b[0] < 9 { b[0] + 1 } else { 0 },
            0x2416 => self.in_table = b[0] != 0,
            0x6649 => self.depth = u32_at(b, 0).unwrap_or(0).min(8) as usize,
            0x2417 | 0x244c => self.row_end = b[0] != 0,
            0x244b => self.inner_cell = b[0] != 0,
            0x3404 => self.header = b[0] != 0,
            0xd608 | 0xd606 => self.definition = b,
            0x460b => self.list = u16_at(b, 0).unwrap_or(0),
            0x260a => self.level = b[0].min(8),
            0x840f | 0x845e => self.left_indent = u16_at(b, 0).unwrap_or(0) as i16,
            0x8411 | 0x8460 => self.first_indent = u16_at(b, 0).unwrap_or(0) as i16,
            _ => {}
        }
    }
}

#[derive(Default)]
struct Style<'a> {
    parent: usize,
    heading: u8,
    pap: &'a [u8],
    chp: &'a [u8],
}

fn style(b: &[u8], base: usize) -> Option<Style<'_>> {
    let sti = u16_at(b, 0)? & 0xfff;
    let kind = u16_at(b, 2)?;
    let count = u16_at(b, 4)? & 15;
    let mut pos = base + 4 + usize::from(u16_at(b, base)?) * 2;
    let mut block = || {
        let len = u16_at(b, pos)? as usize;
        let raw = b.get(pos + 2..pos + 2 + len)?;
        pos += 2 + len.next_multiple_of(2);
        Some(raw)
    };
    let mut s = Style {
        parent: usize::from(kind >> 4),
        heading: match sti {
            1..=9 => sti as u8,
            62 => 1,
            _ => 0,
        },
        ..Style::default()
    };
    match kind & 15 {
        1 if count >= 1 => {
            s.pap = block()?.get(2..).unwrap_or_default();
            if count > 1 {
                s.chp = block().unwrap_or_default();
            }
        }
        2 if count >= 1 => s.chp = block()?,
        _ => return None,
    }
    Some(s)
}

#[derive(Default)]
pub(super) struct Styles<'a>(Vec<Option<Style<'a>>>);
impl<'a> Styles<'a> {
    pub fn read(bytes: &'a [u8]) -> Self {
        let mut pos = 2 + usize::from(u16_at(bytes, 0).unwrap_or(0));
        let n = usize::from(u16_at(bytes, 2).unwrap_or(0)).min(4095);
        let base = usize::from(u16_at(bytes, 4).unwrap_or(0));
        let mut styles = vec![];
        for _ in 0..n {
            let Some(len) = u16_at(bytes, pos) else { break };
            let end = pos + 2 + usize::from(len);
            let Some(b) = bytes.get(pos + 2..end) else {
                break;
            };
            styles.push(style(b, base));
            pos = end;
        }
        Self(styles)
    }

    fn inherit(&self, mut id: usize, mut apply: impl FnMut(&Style<'a>)) {
        let mut path = [0usize; 24];
        let mut len = 0;
        while let Some(Some(s)) = self.0.get(id) {
            if len == path.len() || path[..len].contains(&id) {
                break;
            }
            path[len] = id;
            len += 1;
            id = s.parent;
        }
        for &index in path[..len].iter().rev() {
            if let Some(s) = &self.0[index] {
                apply(s)
            }
        }
    }

    pub fn paragraph(&self, raw: &'a [u8], piece: &Piece<'a>, data: &'a [u8]) -> Paragraph<'a> {
        let idx = usize::from(u16_at(raw, 0).unwrap_or(0));
        let mut p = Paragraph::default();
        if piece.old {
            old_modifiers(raw.get(2..).unwrap_or_default(), |op, b| p.apply(op, b));
            return p;
        }
        self.inherit(idx, |s| {
            if s.heading > 0 {
                p.heading = s.heading
            }
            modifiers(s.pap, |op, b| p.apply(op, b));
            let base = p.font;
            modifiers(s.chp, |op, b| p.font.apply(op, b, base));
        });
        modifiers(raw.get(2..).unwrap_or_default(), |op, b| {
            // Huge PAPX and separately stored table properties live in Data.
            if matches!(op, 0x6645 | 0x6646 | 0x646b) {
                if let Some(at) = u32_at(b, 0).map(|v| v as usize)
                    && let Some(cb) = u16_at(data, at)
                    && let Some(prls) = data.get(at + 2..at + 2 + usize::from(cb))
                {
                    modifiers(prls, |k, v| p.apply(k, v));
                }
            } else {
                p.apply(op, b)
            }
        });
        // Simple Prm0 stores one-byte flags inline. Table definitions are
        // variable length and therefore always stored as Prm1.
        if piece.prm & 1 != 0 {
            modifiers(piece.extra, |op, b| p.apply(op, b));
        } else {
            piece_modifiers(piece, |op, b| match op {
                0x2461 => p.align = b[0],
                0x260a => p.level = b[0].min(8),
                0x2416 => p.in_table = b[0] != 0,
                0x2417 => p.row_end = b[0] != 0,
                0x2640 => p.heading = if b[0] < 9 { b[0] + 1 } else { 0 },
                _ => {}
            });
        }
        p
    }

    pub fn font(&self, mut font: Font, raw: &[u8], piece: &Piece<'_>) -> Font {
        let mut base = font;
        if piece.old {
            old_modifiers(raw, |op, b| font.apply(op, b, base));
            return font;
        }
        modifiers(raw, |op, b| {
            if op == 0x4a30 {
                self.inherit(usize::from(u16_at(b, 0).unwrap_or(0)), |style| {
                    let parent = font;
                    modifiers(style.chp, |key, value| font.apply(key, value, parent));
                });
                base = font;
            } else {
                font.apply(op, b, base)
            }
        });
        piece_modifiers(piece, |op, b| font.apply(op, b, base));
        font
    }
}
