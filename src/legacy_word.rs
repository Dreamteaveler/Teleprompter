//! Word 97–2003 binary reader. The input is never handed to an office suite,
//! extracted to disk or treated as executable content. See MS-CFB and MS-DOC.
mod compound;
mod equations;
mod fib;
mod lists;
mod pictures;
mod properties;
mod symbols;
mod table;
#[cfg(test)]
mod tests;

use crate::{
    db::MAX_HTML,
    import::{ParsedDocument, read_small},
};
use anyhow::{Context, Result, bail, ensure};
use fib::{Fib, Runs, Text};
use lists::Lists;
use pictures::Pictures;
use properties::{Font, Paragraph, Styles};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use table::Table;

fn u16_at(bytes: &[u8], pos: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*bytes.get(pos..)?.first_chunk()?))
}
fn u32_at(bytes: &[u8], pos: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(pos..)?.first_chunk()?))
}
fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    ensure!(!cancel.load(Ordering::Relaxed), "已停止导入");
    Ok(())
}

pub(crate) fn read(path: &Path, cancel: &AtomicBool) -> Result<ParsedDocument> {
    check_cancel(cancel)?;
    let raw = read_small(path, 128 << 20)?;
    parse(&raw, cancel)
}
fn parse(raw: &[u8], cancel: &AtomicBool) -> Result<ParsedDocument> {
    let file = compound::File::open(raw)?;
    let word = file.stream("worddocument")?;
    let signature = u16_at(&word, 0).context("没有找到 Word DOC 正文")?;
    let version = u16_at(&word, 2).context("DOC 文件头被截断")?;
    ensure!(
        matches!(signature, 0xa5ec | 0xa5dc),
        "没有找到 Word DOC 正文，请检查文件格式"
    );
    let flags = u16_at(&word, 10).context("DOC 文件头被截断")?;
    if flags & 0x8100 != 0 {
        bail!("DOC 受密码保护，请先解密再导入")
    }
    if signature == 0xa5dc && (0x65..=0x69).contains(&version) {
        return old_text(&word, flags, cancel);
    }
    ensure!(
        signature == 0xa5ec && version >= 0xc1,
        "此早期 DOC 格式暂不支持，请先另存为 DOCX"
    );
    let table = file.stream(if flags & 0x200 != 0 {
        "1table"
    } else {
        "0table"
    })?;
    let data = file.stream("data")?;
    check_cancel(cancel)?;
    let fib = Fib::new(&word, &table)?;
    let text = fib.text(&word, cancel)?;
    let mut renderer = Renderer {
        data: &data,
        equations: equations::Equations::new(&file),
        pictures: Pictures::new(&fib, &word, &data),
        lists: Lists::read(&fib),
        fonts: symbols::Fonts::read(fib.part(15)),
        styles: Styles::read(fib.part(1)),
        chars: fib.runs(&word, false)?,
        paras: fib.runs(&word, true)?,
        fields: Fields::default(),
    };
    renderer.body(&text, cancel)
}

// Word 6/95 keeps the main story of a non-complex document in a single
// byte range. Do not guess at the content of fast-saved or encrypted files.
fn old_text(word: &[u8], flags: u16, cancel: &AtomicBool) -> Result<ParsedDocument> {
    ensure!(
        flags & 4 == 0,
        "此 Word 6/95 快速保存文档暂不支持，请先另存为 DOCX"
    );
    let start = u32_at(word, 24).context("DOC 正文位置无效")? as usize;
    let end = u32_at(word, 28).context("DOC 正文范围无效")? as usize;
    let len = u32_at(word, 52).context("DOC 正文长度缺失")? as usize;
    ensure!(
        (1..=12 * 1024 * 1024).contains(&len) && start >= 56 && start + len <= end,
        "DOC 正文长度无效"
    );
    let bytes = word.get(start..start + len).context("DOC 正文被截断")?;
    let encoding = match u16_at(word, 6) {
        Some(0x804 | 0x1004) => encoding_rs::GB18030,
        Some(0x404 | 0xc04 | 0x1404) => encoding_rs::BIG5,
        Some(0x411) => encoding_rs::SHIFT_JIS,
        Some(0x412) => encoding_rs::EUC_KR,
        Some(0x419 | 0x422) => encoding_rs::WINDOWS_1251,
        _ => encoding_rs::WINDOWS_1252,
    };
    let (text, err) = encoding.decode_without_bom_handling(bytes);
    ensure!(!err, "无法识别此早期 DOC 的文字编码");
    let units: Vec<_> = text.encode_utf16().collect();
    let mut renderer = Renderer::default();
    // Old FKPs use byte offsets. Do not align them by character index in
    // multibyte text, where doing so could hide the wrong run.
    if units.len() == bytes.len() {
        renderer.chars = Runs::old(word, false)?;
        renderer.paras = Runs::old(word, true)?;
    }
    renderer.body(&Text::old(units, start), cancel)
}

#[derive(Default)]
struct Fields {
    // Only cached field results are visible; never follow links, evaluate
    // commands, or include instructions such as INCLUDETEXT and HYPERLINK.
    stack: Vec<bool>,
    hidden: usize,
    object: Option<u32>,
}
impl Fields {
    fn show(&mut self, c: u32) -> bool {
        match c {
            0x13 => {
                self.stack.push(true);
                self.hidden += 1;
            }
            0x14 => {
                if let Some(v) = self.stack.last_mut()
                    && *v
                {
                    self.hidden -= 1;
                    *v = false;
                }
            }
            0x15 => {
                if self.stack.pop() == Some(true) {
                    self.hidden -= 1;
                }
            }
            _ => return self.hidden == 0,
        }
        false
    }
}

#[derive(Default)]
struct Renderer<'a> {
    pictures: Pictures<'a>,
    equations: equations::Equations<'a>,
    lists: Lists<'a>,
    fonts: symbols::Fonts,
    data: &'a [u8],
    styles: Styles<'a>,
    chars: Runs<'a>,
    paras: Runs<'a>,
    fields: Fields,
}

impl<'a> Renderer<'a> {
    fn body(&mut self, text: &Text<'a>, cancel: &AtomicBool) -> Result<ParsedDocument> {
        let mut tables = vec![];
        let mut out = String::new();
        let mut start = 0;
        let mut size = 0;
        let mut saw_cells = false;
        let body = &text.units[..text.main_end];
        while start < body.len() {
            check_cancel(cancel)?;
            let end = body[start..]
                .iter()
                .position(|c| matches!(c, 7 | 13 | 12))
                .map_or(body.len(), |i| start + i);
            let mark = body.get(end).copied().unwrap_or(13);
            let last = end.min(body.len() - 1);
            let piece = text.piece(last);
            let (props, _) = self.paras.at(piece, last);
            let p = self.styles.paragraph(props, piece, self.data);
            saw_cells |= mark == 7;
            let in_table = mark == 7 || p.in_table || p.inner_cell || p.row_end;
            let depth = p.depth.max(usize::from(in_table));
            Table::close_to(&mut tables, depth, &mut out)?;
            if p.row_end
                && start == end
                && let Some(table) = tables.last_mut()
            {
                table.row(p.definition, p.header)?;
            } else {
                let content = self.paragraph(text, start, end, &p, cancel)?;
                size += content.len();
                ensure!(size <= MAX_HTML, "DOC 图文超过 48 MiB");
                if let Some(table) = tables.last_mut() {
                    table.paragraph(&p, &content, mark == 7)?;
                    if p.row_end {
                        table.row(p.definition, p.header)?;
                    }
                } else {
                    out.push_str(&content);
                }
            }
            start = end + 1;
        }
        Table::close_to(&mut tables, 0, &mut out)?;
        ensure!(out.len() <= MAX_HTML, "DOC 图文超过 48 MiB");
        ensure!(
            out.contains("<img ") || !crate::db::plain_text(&out).is_empty(),
            "DOC 中没有可读正文"
        );
        Ok(ParsedDocument {
            flattened_table: saw_cells && !out.contains("<table>"),
            html: out,
        })
    }

    fn paragraph(
        &mut self,
        text: &Text<'a>,
        start: usize,
        end: usize,
        p: &Paragraph<'a>,
        cancel: &AtomicBool,
    ) -> Result<String> {
        let mut result = self.inline(text, start, end, p, cancel)?;
        let tag = match p.heading {
            0 => "p",
            1 => "h1",
            2 => "h2",
            3 => "h3",
            4 => "h4",
            5 => "h5",
            _ => "h6",
        };
        let align = match p.align {
            1 => r#" align="center""#,
            2 => r#" align="right""#,
            3 | 4 | 7 => r#" align="justify""#,
            _ => "",
        };
        if result.is_empty() {
            result.push_str("<br>")
        }
        Ok(format!("<{tag}{align}>{result}</{tag}>\n"))
    }

    fn inline(
        &mut self,
        text: &Text<'a>,
        start: usize,
        end: usize,
        p: &Paragraph<'a>,
        cancel: &AtomicBool,
    ) -> Result<String> {
        let mut at = start;
        let mut result = String::new();
        if let Some(label) = self.lists.label(p.list, p.level) {
            result.push_str(&html_escape::encode_text(&label));
        } else if p.indent() > 0 && start < end && !matches!(text.units[start], 9 | 0x20 | 0x3000) {
            result.push_str(&"\u{3000}".repeat(p.indent()));
        }
        while at < end {
            check_cancel(cancel)?;
            let piece = text.piece(at);
            let (chp, limit) = self.chars.at(piece, at);
            let mut font = self.styles.font(p.font, chp, piece);
            let mut to = end.min(limit);
            // A UTF-16 surrogate pair can straddle a formatting boundary.
            if to < end
                && (0xd800..=0xdbff).contains(&text.units[to - 1])
                && (0xdc00..=0xdfff).contains(&text.units[to])
            {
                to += 1;
            }
            let mut next_cp = at;
            let range = &text.units[at..to];
            let mut content = String::new();
            let mut plain = String::new();
            for c in char::decode_utf16(range.iter().copied()) {
                let ch = c.unwrap_or(char::REPLACEMENT_CHARACTER);
                let cp = next_cp;
                next_cp += ch.len_utf16();
                if cp.is_multiple_of(4096) {
                    check_cancel(cancel)?;
                }
                // On an embedded object's field separator CPicLocation
                // identifies an ObjectPool storage. On the next picture
                // character it is instead the Data-stream preview offset.
                let object = self.fields.object.take();
                if ch == '\u{14}' && font.embedded {
                    self.fields.object = font.picture.map(|n| n as u32);
                }
                if !self.fields.show(ch as u32) || font.deleted || font.hidden {
                    continue;
                }
                match ch {
                    '\u{1}' | '\u{8}' => {
                        flush_text(&mut content, &mut plain);
                        if ch == '\u{8}'
                            && let Some(range) = text.boxes.get(&cp)
                        {
                            // Box positions lie outside the main story, so they
                            // cannot recurse into another main-story anchor.
                            let mut last = range.end;
                            while last > range.start && text.units[last - 1] == 13 {
                                last -= 1;
                            }
                            let outer = std::mem::take(&mut self.fields);
                            let inner = self.inline(
                                text,
                                range.start,
                                last,
                                &Paragraph::default(),
                                cancel,
                            )?;
                            self.fields = outer;
                            if !inner.is_empty() {
                                if cp > start {
                                    content.push_str("<br>");
                                }
                                content.push_str(&inner);
                                if cp + 1 < end {
                                    content.push_str("<br>");
                                }
                            }
                        } else if ch == '\u{1}'
                            && let Some(html) = object.and_then(|id| self.equations.get(id))
                        {
                            font.script = 0; // vertical shift belongs only to the preview
                            content.push_str(&html);
                        } else {
                            self.pictures.write(
                                &mut content,
                                cp,
                                font.picture,
                                ch == '\u{8}',
                                !self.fields.stack.is_empty(),
                            )?;
                        }
                        ensure!(content.len() <= MAX_HTML, "DOC 图文超过 48 MiB");
                    }
                    '\u{b}' | '\r' | '\u{7}' | '\u{c}' => {
                        flush_text(&mut content, &mut plain);
                        content.push_str("<br>");
                    }
                    '\t' => plain.push('\u{2003}'),
                    '\u{1e}' => plain.push('‑'),
                    '\u{1f}' => plain.push('\u{ad}'),
                    _ if !ch.is_control() => {
                        let value = self.fonts.character(font, ch);
                        if !value.is_control() {
                            plain.push(value);
                        }
                    }
                    _ => {}
                }
            }
            flush_text(&mut content, &mut plain);
            font.write(&mut result, &content);
            ensure!(result.len() <= MAX_HTML, "DOC 段落超过 48 MiB");
            at = to;
        }
        Ok(result)
    }
}

fn flush_text(out: &mut String, plain: &mut String) {
    out.push_str(&html_escape::encode_text(plain));
    plain.clear();
}
impl Font {
    fn write(self, out: &mut String, s: &str) {
        if s.is_empty() {
            return;
        }
        if let Some([r, g, b]) = self.color {
            out.push_str(&format!(r##"<font color="#{r:02x}{g:02x}{b:02x}">"##));
        }
        let tags = [
            (self.bold, "<strong>", "</strong>"),
            (self.italic, "<em>", "</em>"),
            (self.strike, "<s>", "</s>"),
            (self.underline, "<u>", "</u>"),
            (self.mark, "<mark>", "</mark>"),
            (self.script == 1, "<sup>", "</sup>"),
            (self.script == 2, "<sub>", "</sub>"),
        ];
        for (on, before, _) in tags {
            if on {
                out.push_str(before)
            }
        }
        out.push_str(s);
        for (on, _, after) in tags.into_iter().rev() {
            if on {
                out.push_str(after)
            }
        }
        if self.color.is_some() {
            out.push_str("</font>")
        }
    }
}
