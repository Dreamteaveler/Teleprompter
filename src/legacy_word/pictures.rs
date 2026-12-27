//! MS-DOC PICF and OfficeArt. Only embedded raster bytes are passed on.
//! Shape anchors are resolved by CP and shape id, never by file order.
use super::{fib::Fib, u16_at, u32_at};
use crate::{db::MAX_HTML, import::image_data};
use anyhow::{Result, ensure};
use std::collections::HashMap;

struct Art<'a> {
    kind: u16,
    instance: usize,
    body: &'a [u8],
}

fn next<'a>(data: &mut &'a [u8]) -> Option<Art<'a>> {
    let flags = u16_at(data, 0)?;
    let kind = u16_at(data, 2)?;
    let len = u32_at(data, 4)? as usize;
    let body = data.get(8..8 + len)?;
    *data = &data[8 + len..];
    Some(Art {
        kind,
        instance: usize::from(flags >> 4),
        body,
    })
}

enum Inline<'a> {
    Blip(&'a [u8]),
    Text(String),
}

// A WordArt object can have no raster preview yet carry its full caption
// in an OfficeArtFOPT complex gtextUNICODE property. Read only that property.
fn word_art(mut shape: &[u8]) -> Option<String> {
    while let Some(record) = next(&mut shape) {
        if record.kind != 0xf00b {
            continue;
        }
        let mut offset = record.instance * 6;
        for prop in record.body.chunks_exact(6).take(record.instance) {
            let id = u16_at(prop, 0)?;
            if id & 0x8000 == 0 {
                continue;
            }
            let n = u32_at(prop, 2)? as usize;
            let value = record.body.get(offset..offset + n)?;
            offset += n;
            if id & 0x3fff == 0xc0 && n <= 8192 && n.is_multiple_of(2) {
                let units = value
                    .chunks_exact(2)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]))
                    .take_while(|&c| c != 0);
                let s: String = char::decode_utf16(units)
                    .flatten()
                    .filter(|c| !c.is_control() || c.is_whitespace())
                    .collect();
                if !s.trim().is_empty() {
                    return Some(s);
                }
            }
        }
    }
    None
}

#[derive(Default)]
pub(super) struct Pictures<'a> {
    word: &'a [u8],
    data: &'a [u8],
    anchored: HashMap<usize, &'a [u8]>,
    emitted: usize,
    missing_shape: Option<usize>,
}

impl<'a> Pictures<'a> {
    pub fn new(fib: &Fib<'a>, word: &'a [u8], data: &'a [u8]) -> Self {
        let mut images = Self {
            word,
            data,
            ..Self::default()
        };
        let positions = fib.part(40); // PlcfSpaMom, 26-byte FSPA after the CP array
        let mut dgg = fib.part(50);
        if positions.len() % 30 != 4 || positions.len() < 34 {
            return images;
        }
        let Some(group) = next(&mut dgg).filter(|g| g.kind == 0xf000) else {
            return images;
        };
        let mut bstore = Vec::new();
        let mut sections = group.body;
        while let Some(mut child) = next(&mut sections) {
            if child.kind != 0xf001 {
                continue;
            }
            while let Some(bse) = next(&mut child.body) {
                if bstore.len() >= 65536 {
                    break;
                }
                bstore.push(bse.body);
            }
            break;
        }
        let mut shapes = HashMap::new();
        // Each drawing has a one-byte label. Zero indicates the main story.
        if dgg.first() == Some(&0)
            && let Some(drawing) = next(&mut &dgg[1..]).filter(|d| d.kind == 0xf002)
        {
            shape_ids(drawing.body, 0, &mut shapes);
        }
        let n = positions.len() / 30;
        for i in 0..n.min(65536) {
            let cp = u32_at(positions, i * 4).unwrap_or(u32::MAX) as usize;
            let id = u32_at(positions, (n + 1) * 4 + i * 26).unwrap_or(0);
            if let Some(&index) = shapes.get(&id)
                && let Some(&bse) = bstore.get(index)
            {
                images.anchored.insert(cp, bse);
            }
        }
        images
    }

    fn inline(&self, offset: usize) -> Option<Inline<'a>> {
        let start = self.data.get(offset..)?;
        let pic = start.get(..u32_at(start, 0)? as usize)?;
        if u16_at(pic, 4)? != 68 {
            return None;
        }
        let mut records = pic.get(68..)?;
        match u16_at(pic, 6)? {
            0x64 => {}
            0x66 => records = records.get(1 + usize::from(*records.first()?)..)?,
            _ => return None,
        }
        let shape = next(&mut records).filter(|r| r.kind == 0xf004)?;
        if let Some(bse) = next(&mut records).filter(|r| r.kind == 0xf007) {
            return Some(Inline::Blip(bse.body));
        }
        word_art(shape.body).map(Inline::Text)
    }

    fn raster(&self, bse: &'a [u8]) -> Option<Art<'a>> {
        let mut data = bse.get(36 + usize::from(*bse.get(33)?)..)?;
        if data.is_empty() {
            data = self.word.get(u32_at(bse, 28)? as usize..)?;
        }
        next(&mut data)
    }

    pub fn write(
        &mut self,
        out: &mut String,
        cp: usize,
        loc: Option<usize>,
        floating: bool,
        in_field: bool,
    ) -> Result<()> {
        let bse = if floating {
            self.anchored.get(&cp).copied()
        } else {
            match loc.and_then(|off| self.inline(off)) {
                Some(Inline::Blip(data)) => Some(data),
                Some(Inline::Text(label)) => {
                    out.push_str("<strong>");
                    out.push_str(&html_escape::encode_text(&label));
                    out.push_str("</strong>");
                    return Ok(());
                }
                None => None,
            }
        };
        let record = bse.and_then(|b| self.raster(b));
        let kind = record.as_ref().map(|r| r.kind);
        let image = record.and_then(|r| {
            // A second UID is present for the odd record instances.
            let payload = r.body.get(if r.instance & 1 == 1 { 33 } else { 17 }..)?;
            if payload.len() > 16 << 20 {
                return None;
            }
            match r.kind {
                0xf01d | 0xf01e | 0xf02a => image_data(payload).ok(),
                0xf01f => image_data(&bmp(payload)?).ok(),
                _ => None,
            }
        });
        if let Some(uri) = image {
            self.emitted += uri.len() + 64;
            ensure!(self.emitted <= MAX_HTML, "DOC 插图过多，请拆分后导入");
            out.push_str("<img src=\"");
            out.push_str(&uri);
            out.push_str("\" alt=\"文档插图\">");
        } else {
            // The SHAPE field often places an empty inline fallback just
            // after the floating anchor. Report a single missing object.
            if in_field && !floating && bse.is_none() && self.missing_shape == Some(cp) {
                return Ok(());
            }
            if floating {
                self.missing_shape = Some(cp + 1);
            }
            let what = match kind {
                Some(0xf01a) => "嵌入对象的 EMF 预览",
                Some(0xf01b) => "WMF 矢量图",
                Some(0xf01c) => "PICT 图片",
                _ if floating => "浮动图形",
                _ => "插图或嵌入对象",
            };
            out.push_str("<mark>〔");
            out.push_str(what);
            out.push_str("未能导入，请检查原稿〕</mark>");
        }
        Ok(())
    }
}

// Walk only known drawing containers. A shape's pib property is a one-based
// index into BStore, and can refer to the same embedded picture many times.
fn shape_ids(mut stream: &[u8], depth: usize, ids: &mut HashMap<u32, usize>) {
    if depth >= 16 {
        return;
    }
    while let Some(mut group) = next(&mut stream) {
        if ids.len() >= 65536 {
            break;
        }
        match group.kind {
            0xf003 => shape_ids(group.body, depth + 1, ids),
            0xf004 => {
                let mut shape = None;
                let mut index = None;
                while let Some(record) = next(&mut group.body) {
                    match record.kind {
                        0xf00a => shape = u32_at(record.body, 0),
                        0xf00b => {
                            for item in record.body.chunks_exact(6).take(record.instance) {
                                if u16_at(item, 0).unwrap_or(0) & 0x3fff == 0x104 {
                                    index = u32_at(item, 2).and_then(|v| v.checked_sub(1));
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if let (Some(id), Some(idx)) = (shape, index) {
                    ids.insert(id, idx as usize);
                }
            }
            _ => {}
        }
    }
}

// OfficeArt stores a headerless DIB. Restore BITMAPFILEHEADER for WebView.
fn bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let header = u32_at(dib, 0)? as usize;
    if !matches!(header, 40 | 52 | 56 | 108 | 124) {
        return None;
    }
    let bpp = u16_at(dib, 14)?;
    let colors = u32_at(dib, 32)? as usize;
    let palette = if colors == 0 && bpp <= 8 {
        1 << bpp
    } else {
        colors
    };
    let masks = if header == 40 && u32_at(dib, 16)? == 3 {
        12
    } else {
        0
    };
    let start = header + palette * 4 + masks;
    if start >= dib.len() {
        return None;
    }
    let mut bytes = Vec::with_capacity(dib.len() + 14);
    bytes.extend_from_slice(b"BM");
    bytes.extend_from_slice(&(dib.len() as u32 + 14).to_le_bytes());
    bytes.extend_from_slice(&[0; 4]);
    bytes.extend_from_slice(&(start as u32 + 14).to_le_bytes());
    bytes.extend_from_slice(dib);
    Some(bytes)
}
