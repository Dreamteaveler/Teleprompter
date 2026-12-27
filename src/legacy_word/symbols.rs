//! Older Word equations often use Symbol's character slots instead of
//! Unicode Greek letters. Decode slots only for a matching font table entry.
use super::{properties::Font, u16_at};

#[derive(Clone, Copy)]
enum Face {
    Symbol,
    Wingdings,
    Other,
}

#[derive(Default)]
pub(super) struct Fonts(Vec<Face>);

impl Fonts {
    pub fn read(bytes: &[u8]) -> Self {
        let n = usize::from(u16_at(bytes, 0).unwrap_or(0)).min(32768);
        let mut fonts = Vec::new();
        let mut pos = 4;
        for _ in 0..n {
            let Some(&cb) = bytes.get(pos) else { break };
            let end = pos + usize::from(cb) + 1;
            let Some(name) = bytes.get(pos + 40..end) else {
                break;
            };
            let chars = name
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .take_while(|&c| c != 0);
            let matches = |s: &str| chars.clone().eq(s.encode_utf16());
            fonts.push(if matches("Symbol") {
                Face::Symbol
            } else if matches("Wingdings") {
                Face::Wingdings
            } else {
                Face::Other
            });
            pos = end;
        }
        Self(fonts)
    }

    pub fn character(&self, font: Font, ch: char) -> char {
        let (index, c) = match (ch, font.symbol) {
            ('(', Some((id, code))) => (
                Some(id),
                char::from_u32(u32::from(code)).unwrap_or(char::REPLACEMENT_CHARACTER),
            ),
            ('\u{f020}'..='\u{f0ff}', _) => (font.other.or(font.ascii), ch),
            _ if ch.is_ascii() => (font.ascii, ch),
            _ => return ch,
        };
        let Some(face) = index.and_then(|i| self.0.get(usize::from(i))) else {
            return c;
        };
        let slot = match c {
            '\u{f020}'..='\u{f0ff}' | ' '..='ÿ' => c as u8,
            _ => return c,
        };
        match face {
            Face::Other => c,
            Face::Wingdings => match slot {
                0xfc => '✓',
                0xfb => '✗',
                0xfe => '☑',
                0xfd => '☒',
                0x6f => '□',
                0x6c => '●',
                0xa7 => '▪',
                0xd8 => '‣',
                _ => c,
            },
            Face::Symbol => match slot {
                b'A'..=b'Z' => "ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ"
                    .chars()
                    .nth((slot - b'A') as usize)
                    .unwrap_or(c),
                b'a'..=b'z' => "αβχδεφγηιϕκλμνοπθρστυϖωξψζ"
                    .chars()
                    .nth((slot - b'a') as usize)
                    .unwrap_or(c),
                0x22 => '∀',
                0x24 => '∃',
                0x27 => '∋',
                0x2a => '∗',
                0x2d => '−',
                0x40 => '≅',
                0x5c => '∴',
                0x5e => '⊥',
                0x7e => '∼',
                0xa3 => '≤',
                0xa5 => '∞',
                0xab => '↔',
                0xac => '←',
                0xad => '↑',
                0xae => '→',
                0xaf => '↓',
                0xb0 => '°',
                0xb1 => '±',
                0xb3 => '≥',
                0xb4 => '×',
                0xb5 => '∝',
                0xb6 => '∂',
                0xb7 => '•',
                0xb8 => '÷',
                0xb9 => '≠',
                0xba => '≡',
                0xbb => '≈',
                0xc6 => '∅',
                0xc7 => '∩',
                0xc8 => '∪',
                0xc9 => '⊃',
                0xca => '⊇',
                0xcc => '⊂',
                0xcd => '⊆',
                0xce => '∈',
                0xcf => '∉',
                0xd0 => '∠',
                0xd5 => '∏',
                0xd6 => '√',
                0xd7 => '⋅',
                0xd8 => '¬',
                0xd9 => '∧',
                0xda => '∨',
                0xdb => '⇔',
                0xde => '⇒',
                0xe5 => '∑',
                0xf2 => '∫',
                _ => c,
            },
        }
    }
}
