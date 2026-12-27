//! MS-DOC PlfLst/PlfLfo. Render numbers as text so they remain visible in
//! the mirrored reader, search results and plain text exports.
use super::{fib::Fib, u16_at, u32_at};
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct Level<'a> {
    start: u32,
    kind: u8,
    follow: u8,
    restart: usize,
    pattern: &'a [u8],
}
fn level<'a>(data: &mut &'a [u8]) -> Option<Level<'a>> {
    let f = data.get(..28)?;
    let pos = 28 + usize::from(f[24]) + usize::from(f[25]);
    let n = usize::from(u16_at(data, pos)?);
    let pattern = data.get(pos + 2..pos + 2 + 2 * n)?;
    *data = &data[pos + 2 + 2 * n..];
    Some(Level {
        start: u32_at(f, 0)?.min(32767),
        kind: f[4],
        follow: f[15],
        restart: if f[5] & 8 == 0 { 9 } else { usize::from(f[26]) },
        pattern: if n <= 128 { pattern } else { &[] },
    })
}
#[derive(Default)]
struct Sequence<'a> {
    levels: Vec<Level<'a>>,
    values: [Option<u32>; 9],
}
#[derive(Default)]
pub(super) struct Lists<'a>(Vec<Sequence<'a>>);

impl<'a> Lists<'a> {
    pub fn read(fib: &Fib<'a>) -> Self {
        // A malformed optional list must not hide the paragraph itself.
        Self::parse(fib).unwrap_or_default()
    }
    fn parse(fib: &Fib<'a>) -> Option<Self> {
        let (table, size) = fib.section(73)?;
        let count = usize::from(u16_at(table, 0)?);
        if count > 4096 || size < 2 + count * 28 {
            return None;
        }
        // lcbPlfLst covers only the fixed LSTFs. LVLs follow immediately.
        let mut data = &table[size..];
        let mut defs = HashMap::new();
        for info in table[2..].chunks_exact(28).take(count) {
            let mut levels = vec![];
            for _ in 0..if info[26] & 1 == 1 { 1 } else { 9 } {
                levels.push(level(&mut data)?);
            }
            defs.insert(u32_at(info, 0)?, levels);
        }
        let lfo = fib.part(74);
        let count = u32_at(lfo, 0)? as usize;
        if count > 0x7fe || lfo.len() < 4 + 16 * count {
            return None;
        }
        let mut seq = vec![];
        let mut data = &lfo[4 + 16 * count..];
        for info in lfo[4..].chunks_exact(16).take(count) {
            let mut levels = defs.get(&u32_at(info, 0)?).cloned().unwrap_or_default();
            data = data.get(4..)?; // LFOData.cp
            for _ in 0..info[12] {
                let flags = *data.get(4)?;
                let start = u32_at(data, 0)?;
                data = data.get(8..)?;
                let fmt = if flags & 32 != 0 {
                    Some(level(&mut data)?)
                } else {
                    None
                };
                if let Some(l) = levels.get_mut(usize::from(flags & 15)) {
                    if let Some(new) = fmt {
                        *l = new;
                    } else if flags & 16 != 0 {
                        l.start = start.min(32767);
                    }
                }
            }
            seq.push(Sequence {
                levels,
                ..Sequence::default()
            });
        }
        Some(Self(seq))
    }

    pub fn label(&mut self, id: u16, depth: u8) -> Option<String> {
        let index = if id > 0xf801 { 0xffff - id } else { id };
        let list = self.0.get_mut(usize::from(index.checked_sub(1)?))?;
        let d = usize::from(depth);
        let lvl = *list.levels.get(d)?;
        for (n, deeper) in list.levels.iter().enumerate().skip(d + 1) {
            if d < deeper.restart {
                list.values[n] = None;
            }
        }
        list.values[d] = Some(list.values[d].map_or(lvl.start, |v| v + 1));
        if lvl.kind == 255 || lvl.pattern.is_empty() {
            return None;
        }
        let mut label = "\u{2003}".repeat(d);
        let units = lvl
            .pattern
            .chunks_exact(2)
            .map(|u| u16::from_le_bytes([u[0], u[1]]));
        for c in char::decode_utf16(units).flatten() {
            match c {
                '\0'..='\x08' => {
                    let n = c as usize;
                    let fmt = list.levels.get(n)?;
                    label.push_str(&number(list.values[n].unwrap_or(fmt.start), fmt.kind));
                }
                '\u{f0a7}' => label.push('▪'),
                '\u{f0fc}' => label.push('✓'),
                '\u{f076}' => label.push('❖'),
                '\u{f0d8}' => label.push('‣'),
                '\u{f000}'..='\u{f0ff}' => label.push('•'),
                _ if !c.is_control() => label.push(c),
                _ => {}
            }
        }
        if lvl.follow < 2 {
            label.push('\u{a0}');
        }
        Some(label)
    }
}

fn number(mut n: u32, format: u8) -> String {
    match format {
        1 | 2 if (1..4000).contains(&n) => {
            let mut s = String::new();
            for (val, digit) in [
                (1000, "M"),
                (900, "CM"),
                (500, "D"),
                (400, "CD"),
                (100, "C"),
                (90, "XC"),
                (50, "L"),
                (40, "XL"),
                (10, "X"),
                (9, "IX"),
                (5, "V"),
                (4, "IV"),
                (1, "I"),
            ] {
                while n >= val {
                    n -= val;
                    s.push_str(digit)
                }
            }
            if format == 2 {
                s.make_ascii_lowercase();
            }
            s
        }
        3 | 4 if (1..=702).contains(&n) => {
            let base = if format == 3 { b'A' } else { b'a' };
            char::from(base + ((n - 1) % 26) as u8)
                .to_string()
                .repeat(n.div_ceil(26) as usize)
        }
        0x12 | 0x1c if (1..=20).contains(&n) => {
            char::from_u32(0x245f + n).unwrap_or('•').to_string()
        }
        0x16 => format!("{n:02}"),
        0x25..=0x27 if n < 10_000 => {
            let legal = format == 0x26;
            let digits = if legal {
                "零壹贰叁肆伍陆柒捌玖"
            } else {
                "零一二三四五六七八九"
            };
            let units = if legal {
                ["仟", "佰", "拾", ""]
            } else {
                ["千", "百", "十", ""]
            };
            let mut s = String::new();
            let mut zero = false;
            for (scale, unit) in [1000, 100, 10, 1].into_iter().zip(units) {
                let v = n / scale % 10;
                if v == 0 {
                    zero = !s.is_empty();
                    continue;
                }
                if zero {
                    s.push('零');
                    zero = false;
                }
                if !(scale == 10 && v == 1 && s.is_empty() && !legal) {
                    s.push(digits.chars().nth(v as usize).unwrap_or('零'));
                }
                s.push_str(unit);
            }
            if s.is_empty() {
                s.push('零')
            }
            s
        }
        _ => n.to_string(),
    }
}
