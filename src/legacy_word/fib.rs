//! MS-DOC: the file information block, logical text pieces, and file-coordinate
//! formatting runs. File offsets (FC) are not character positions (CP).
use super::{check_cancel, u16_at, u32_at};
use anyhow::{Context, Result, ensure};
use std::{collections::HashMap, ops::Range, sync::atomic::AtomicBool};

pub(super) struct Fib<'a> {
    fields: &'a [u8],
    table: &'a [u8],
    count: usize,
    textbox_story: Option<Range<usize>>,
}

impl<'a> Fib<'a> {
    pub fn new(word: &'a [u8], table: &'a [u8]) -> Result<Self> {
        let short = |p| u16_at(word, p).map(usize::from).context("DOC 文件头被截断");
        let lw = 34 + 2 * short(32)?;
        ensure!(short(lw)? >= 4, "DOC 文件头缺少正文长度");
        let count = u32_at(word, lw + 14).context("DOC 正文长度无效")? as usize;
        ensure!(
            (1..=12 * 1024 * 1024).contains(&count) && count <= word.len(),
            "DOC 正文为空、过大或长度无效"
        );
        let pos = lw + 2 + 4 * short(lw)?;
        let len = 8 * short(pos)?;
        let fields = word.get(pos + 2..pos + 2 + len).context("DOC 索引被截断")?;
        // Only the body and explicitly anchored main-document textboxes
        // are visible. The other stories contribute offsets, never output.
        let textbox_story = (short(lw)? >= 10).then(|| {
            let lengths = |i: usize| u32_at(word, lw + 14 + i * 4).unwrap_or(0) as usize;
            let start: usize = (0..6).map(lengths).sum();
            start..start + lengths(6)
        });
        Ok(Self {
            textbox_story,
            fields,
            table,
            count,
        })
    }

    // Indices refer to the shared FibRgFcLcb97 prefix (also in later DOCs).
    pub fn part(&self, index: usize) -> &'a [u8] {
        self.section(index).map_or(&[], |(b, n)| &b[..n])
    }

    pub fn section(&self, index: usize) -> Option<(&'a [u8], usize)> {
        let off = u32_at(self.fields, index * 8)? as usize;
        let len = u32_at(self.fields, index * 8 + 4)? as usize;
        let bytes = self.table.get(off..)?;
        (len != 0 && len <= bytes.len()).then_some((bytes, len))
    }

    // MS-DOC PlcftxbxTxt stores CPs relative to the textbox story.
    // Ignore spare/last descriptors and match each real box by FSPA id.
    fn boxes(&self, available: usize) -> HashMap<usize, Range<usize>> {
        let mut result = HashMap::new();
        let Some(story) = &self.textbox_story else {
            return result;
        };
        let plc = self.part(56);
        let shapes = self.part(40);
        if story.is_empty()
            || story.end > available
            || plc.len() % 26 != 4
            || shapes.len() % 30 != 4
        {
            return result;
        }
        let n = plc.len() / 26;
        let anchors = shapes.len() / 30;
        let mut ids = HashMap::new();
        for i in 0..anchors.min(65_536) {
            let cp = u32_at(shapes, i * 4).unwrap_or(u32::MAX) as usize;
            if cp < self.count
                && let Some(id) = u32_at(shapes, 4 * (anchors + 1) + 26 * i)
            {
                ids.insert(id, cp);
            }
        }
        let mut prev = 0;
        for i in 0..n.saturating_sub(1).min(65_536) {
            let start = u32_at(plc, i * 4).unwrap_or(0) as usize;
            let end = u32_at(plc, i * 4 + 4).unwrap_or(0) as usize;
            if start < prev || end <= start || end > story.len() {
                break;
            }
            prev = end;
            let base = 4 * (n + 1) + i * 22;
            if u16_at(plc, base + 8) == Some(0)
                && let Some(id) = u32_at(plc, base + 14)
                && let Some(cp) = ids.remove(&id)
            {
                result.insert(cp, story.start + start..story.start + end);
            }
        }
        result
    }

    pub fn text(&self, word: &[u8], cancel: &AtomicBool) -> Result<Text<'a>> {
        let mut clx = self.part(33);
        let mut mods = vec![];
        while clx.first() == Some(&1) {
            let n = u16_at(clx, 1).context("DOC 属性索引无效")? as usize;
            ensure!(mods.len() < 32768, "DOC 属性索引过多");
            mods.push(clx.get(3..3 + n).context("DOC 属性被截断")?);
            clx = &clx[3 + n..];
        }
        ensure!(clx.first() == Some(&2), "DOC 缺少正文分段索引");
        let n = u32_at(clx, 1).context("DOC 分段索引无效")? as usize;
        let plc = clx.get(5..5 + n).context("DOC 分段索引被截断")?;
        ensure!(
            n >= 16 && (n - 4).is_multiple_of(12) && u32_at(plc, 0) == Some(0),
            "DOC 分段索引格式无效"
        );
        let num = (n - 4) / 12;
        ensure!(num <= 500_000, "DOC 文本分段过多");
        let available = (u32_at(plc, 4 * num).unwrap_or(0) as usize)
            .min(word.len())
            .min(12 << 20);
        let boxes = self.boxes(available);
        let limit = boxes.values().map(|r| r.end).max().unwrap_or(self.count);
        let mut text = Text {
            main_end: self.count,
            boxes,
            units: Vec::with_capacity(limit),
            pieces: vec![],
        };
        for i in 0..num {
            if i % 256 == 0 {
                check_cancel(cancel)?;
            }
            let start = text.units.len();
            let end = (u32_at(plc, 4 * i + 4).unwrap_or(0) as usize).min(limit);
            ensure!(end > start, "DOC 正文顺序异常");
            let pcd = 4 * (num + 1) + i * 8;
            let packed = u32_at(plc, pcd + 2).context("DOC 文本偏移无效")?;
            let compressed = packed & 0x4000_0000 != 0;
            let step = if compressed { 1 } else { 2 };
            let offset = (packed & 0x3fff_ffff) as usize / if compressed { 2 } else { 1 };
            let bytes = word
                .get(offset..offset + (end - start) * step)
                .context("DOC 正文片段超出文件范围")?;
            if compressed {
                text.units.extend(bytes.iter().copied().map(ansi));
            } else {
                text.units.extend(
                    bytes
                        .chunks_exact(2)
                        .map(|b| u16::from_le_bytes([b[0], b[1]])),
                );
            }
            let prm = u16_at(plc, pcd + 6).unwrap_or(0);
            let extra = if prm & 1 != 0 {
                mods.get((prm >> 1) as usize).copied().unwrap_or_default()
            } else {
                &[]
            };
            text.pieces.push(Piece {
                start,
                end,
                offset,
                step,
                old: false,
                prm,
                extra,
            });
            if end == limit {
                break;
            }
        }
        ensure!(text.units.len() == limit, "DOC 正文不完整");
        Ok(text)
    }

    pub fn runs(&self, word: &'a [u8], paragraph: bool) -> Result<Runs<'a>> {
        let index = self.part(if paragraph { 13 } else { 12 });
        Runs::pages(word, index, paragraph, false)
    }
}

impl<'a> Runs<'a> {
    pub fn old(word: &'a [u8], paragraph: bool) -> Result<Self> {
        let pos = if paragraph { 0xc0 } else { 0xb8 };
        let start = u32_at(word, pos).context("早期 DOC 排版索引无效")? as usize;
        let n = u32_at(word, pos + 4).context("早期 DOC 排版索引缺失")? as usize;
        let index = word
            .get(start..start + n)
            .context("早期 DOC 排版索引越界")?;
        Self::pages(word, index, paragraph, true)
    }

    fn pages(word: &'a [u8], index: &'a [u8], paragraph: bool, old: bool) -> Result<Self> {
        let mut runs = vec![];
        if index.is_empty() {
            return Ok(Runs(runs));
        }
        let size = if old { 6 } else { 8 };
        ensure!(index.len() % size == 4, "DOC 排版索引无效");
        let pages = index.len() / size;
        ensure!(pages <= word.len() / 512, "DOC 排版页过多");
        for i in 0..pages {
            let pos = (pages + 1) * 4 + i * (size - 4);
            let pn = if old {
                u16_at(index, pos).map(u32::from)
            } else {
                u32_at(index, pos)
            }
            .context("DOC 排版页缺失")?
                & 0x3f_ffff;
            let at = pn as usize * 512;
            let page = word.get(at..at + 512).context("DOC 排版页越界")?;
            let count = usize::from(page[511]);
            let stride = match (paragraph, old) {
                (false, _) => 1,
                (true, true) => 7,
                (true, false) => 13,
            };
            let positions = (count + 1) * 4;
            ensure!(
                positions + count * stride <= 511 && runs.len() + count <= 1_000_000,
                "DOC 排版记录异常或过多"
            );
            let lo = u32_at(index, 4 * i).unwrap_or(0);
            let hi = u32_at(index, 4 * i + 4).unwrap_or(0);
            for j in 0..count {
                let start = u32_at(page, 4 * j).unwrap_or(0).max(lo);
                let end = u32_at(page, 4 * j + 4).unwrap_or(0).min(hi);
                if end <= start {
                    continue;
                }
                let off = usize::from(page[positions + j * stride]) * 2;
                if off == 0 {
                    continue;
                }
                let cb = usize::from(page[off]);
                let (pos, len) = match (paragraph, cb) {
                    (false, _) => (off + 1, cb),
                    (true, _) if old => (off + 1, cb * 2),
                    (true, 0) => (off + 2, usize::from(page[off + 1]) * 2),
                    (true, _) => (off + 1, cb * 2 - 1),
                };
                let props = page.get(pos..pos + len).context("DOC 排版数据越界")?;
                runs.push(Run { start, end, props });
            }
        }
        runs.sort_unstable_by_key(|r| r.start);
        Ok(Runs(runs))
    }
}

// The compressed Word alphabet is Latin-1 with MS-DOC FcCompressed's
// punctuation substitutions. The undefined slots are not Windows-1252.
fn ansi(b: u8) -> u16 {
    const HIGH: [u16; 32] = [
        0x80, 0x81, 0x201a, 0x0192, 0x201e, 0x2026, 0x2020, 0x2021, 0x02c6, 0x2030, 0x0160, 0x2039,
        0x0152, 0x8d, 0x8e, 0x8f, 0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014,
        0x02dc, 0x2122, 0x0161, 0x203a, 0x0153, 0x9d, 0x9e, 0x0178,
    ];
    if (128..160).contains(&b) {
        HIGH[usize::from(b - 128)]
    } else {
        u16::from(b)
    }
}

pub(super) struct Text<'a> {
    pub units: Vec<u16>,
    pub main_end: usize,
    pub boxes: HashMap<usize, Range<usize>>,
    pieces: Vec<Piece<'a>>,
}
pub(super) struct Piece<'a> {
    start: usize,
    pub end: usize,
    offset: usize,
    step: usize,
    pub old: bool,
    pub prm: u16,
    pub extra: &'a [u8],
}
impl<'a> Text<'a> {
    pub fn old(units: Vec<u16>, offset: usize) -> Self {
        let end = units.len();
        Self {
            units,
            main_end: end,
            boxes: HashMap::new(),
            pieces: vec![Piece {
                start: 0,
                end,
                old: true,
                offset,
                step: 1,
                prm: 0,
                extra: &[],
            }],
        }
    }
    pub fn piece(&self, cp: usize) -> &Piece<'a> {
        // The builder has already checked complete, ordered coverage.
        &self.pieces[self.pieces.partition_point(|p| p.end <= cp)]
    }
}
impl Piece<'_> {
    fn fc(&self, cp: usize) -> usize {
        self.offset + (cp - self.start) * self.step
    }
}

struct Run<'a> {
    start: u32,
    end: u32,
    props: &'a [u8],
}
#[derive(Default)]
pub(super) struct Runs<'a>(Vec<Run<'a>>);
impl<'a> Runs<'a> {
    pub fn at(&self, p: &Piece<'_>, cp: usize) -> (&'a [u8], usize) {
        let fc = p.fc(cp);
        let i = self.0.partition_point(|r| r.start as usize <= fc);
        let limit = |n: u32| (cp + (n as usize - fc).div_ceil(p.step)).min(p.end);
        if i > 0 {
            let run = &self.0[i - 1];
            if fc < run.end as usize {
                return (run.props, limit(run.end));
            }
        }
        (&[], self.0.get(i).map_or(p.end, |r| limit(r.start)))
    }
}
