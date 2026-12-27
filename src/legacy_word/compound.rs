//! Read MS-CFB v3/v4. Word streams are only considered in the root storage.
//! Inside ObjectPool only an explicitly referenced formula package is read.
use super::{u16_at, u32_at};
use anyhow::{Context, Result, bail, ensure};

const END: u32 = 0xffff_fffe;
const NONE: u32 = 0xffff_ffff;

#[derive(Clone, Copy)]
struct Stream {
    start: u32,
    size: usize,
}

struct Sectors<'a> {
    bytes: &'a [u8],
    width: usize,
    fat: std::borrow::Cow<'a, [u32]>,
}

impl Sectors<'_> {
    fn sector(&self, id: u32) -> Result<&[u8]> {
        let at = id as usize * self.width;
        self.bytes.get(at..at + self.width).context("DOC 扇区越界")
    }

    fn chain(&self, mut id: u32, size: Option<usize>, limit: usize) -> Result<Vec<u8>> {
        let bound = limit.min(self.bytes.len());
        ensure!(size.unwrap_or(0) <= bound, "DOC 数据流长度异常");
        let mut bytes = Vec::with_capacity(size.unwrap_or(0));
        // Each sector must end at the declared length. No cyclic chain can
        // reach END, so the byte budget also bounds the number of steps.
        let cap = size.unwrap_or(bound);
        while id != END {
            ensure!(bytes.len() < cap, "DOC 存在循环或过长的扇区链");
            let n = (cap - bytes.len()).min(self.width);
            bytes.extend_from_slice(&self.sector(id)?[..n]);
            id = *self.fat.get(id as usize).context("DOC 扇区链不完整")?;
        }
        ensure!(
            size.is_none_or(|size| bytes.len() == size),
            "DOC 数据流被截断"
        );
        Ok(bytes)
    }
}

pub(super) struct File<'a> {
    main: Sectors<'a>,
    small: Vec<u8>,
    mini_fat: Vec<u32>,
    entries: Vec<(String, Stream)>,
    packages: std::collections::HashMap<u32, Stream>,
}

fn words(data: &[u8]) -> impl Iterator<Item = u32> + '_ {
    data.chunks_exact(4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

impl<'a> File<'a> {
    pub(super) fn open(raw: &'a [u8]) -> Result<Self> {
        ensure!(
            raw.len() >= 512 && raw.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"),
            "不是有效的旧版 Word DOC，请检查文件格式"
        );
        let width = match (u16_at(raw, 26), u16_at(raw, 30)) {
            (Some(3), Some(9)) => 512,
            (Some(4), Some(12)) => 4096,
            _ => bail!("不支持的 DOC 复合文件版本"),
        };
        ensure!(
            u16_at(raw, 28) == Some(0xfffe)
                && u16_at(raw, 32) == Some(6)
                && u32_at(raw, 56) == Some(4096),
            "DOC 复合文件头无效"
        );
        let mut main = Sectors {
            bytes: raw.get(width..).context("DOC 复合文件头不完整")?,
            width,
            fat: std::borrow::Cow::Borrowed(&[]),
        };
        let count = main.bytes.len() / width;
        let header = |pos| u32_at(raw, pos).context("DOC 文件头不完整");
        let nfat = header(44)? as usize;
        ensure!(nfat > 0 && nfat <= count, "DOC 分配表无效");
        let mut ids: Vec<_> = words(&raw[76..512]).take(nfat).collect();
        let mut difat = header(68)?;
        let mut seen = vec![false; count];
        for _ in 0..header(72)? {
            if ids.len() == nfat {
                break;
            }
            let page = main.sector(difat)?;
            ensure!(!seen[difat as usize], "DOC 分配表循环");
            seen[difat as usize] = true;
            ids.extend(words(&page[..width - 4]).take(nfat - ids.len()));
            difat = u32_at(page, width - 4).context("DOC 扩展分配表无效")?;
        }
        ensure!(ids.len() == nfat, "DOC 分配表不完整");
        let mut fat = Vec::with_capacity(count);
        for id in ids {
            let page = main.sector(id)?;
            ensure!(!seen[id as usize], "DOC 分配表重复");
            seen[id as usize] = true;
            fat.extend(words(page).take(count - fat.len()));
        }
        main.fat = fat.into();
        let dir = main.chain(header(48)?, None, 8 << 20)?;
        let entry = |index: u32| {
            let pos = index as usize * 128;
            dir.get(pos..pos + 128).context("DOC 目录索引无效")
        };
        let stream = |b: &[u8]| -> Result<Stream> {
            ensure!(width == 512 || u32_at(b, 124) == Some(0), "DOC 数据流过大");
            Ok(Stream {
                start: u32_at(b, 116).context("DOC 目录无效")?,
                size: u32_at(b, 120).context("DOC 目录无效")? as usize,
            })
        };
        let root = entry(0)?;
        ensure!(root[66] == 5, "DOC 根目录无效");
        #[derive(Clone, Copy)]
        enum Scope {
            Root,
            Pool,
            Object(u32),
        }
        let mut todo = vec![(u32_at(root, 76).unwrap_or(NONE), Scope::Root)];
        let mut packages = std::collections::HashMap::new();
        let mut visited = vec![false; dir.len() / 128];
        let mut entries = vec![];
        while let Some((i, scope)) = todo.pop() {
            if i == NONE {
                continue;
            }
            let e = entry(i)?;
            ensure!(i != 0 && !visited[i as usize], "DOC 目录循环");
            visited[i as usize] = true;
            todo.extend([68, 72].map(|pos| (u32_at(e, pos).unwrap_or(NONE), scope)));
            if !matches!(e[66], 1 | 2) {
                continue;
            }
            let len = u16_at(e, 64).unwrap_or(0) as usize;
            ensure!(
                (2..=64).contains(&len) && len.is_multiple_of(2),
                "DOC 目录名无效"
            );
            let name = String::from_utf16_lossy(
                &e[..len - 2]
                    .chunks_exact(2)
                    .map(|p| u16::from_le_bytes([p[0], p[1]]))
                    .collect::<Vec<_>>(),
            )
            .to_ascii_lowercase();
            let child = u32_at(e, 76).unwrap_or(NONE);
            match (scope, e[66], name.as_str()) {
                (Scope::Root, 1, "objectpool") => todo.push((child, Scope::Pool)),
                (Scope::Pool, 1, key) => {
                    if let Some(id) = key.strip_prefix('_').and_then(|s| s.parse().ok()) {
                        todo.push((child, Scope::Object(id)));
                    }
                }
                (Scope::Object(id), 2, "package_stream") => {
                    if let Ok(s) = stream(e)
                        && (1..=256 * 1024).contains(&s.size)
                    {
                        packages.insert(id, s);
                    }
                }
                (Scope::Root, 2, _) => {
                    if matches!(name.as_str(), "encryptedpackage" | "encryptioninfo") {
                        bail!("文档受密码保护，请先解密再导入")
                    }
                    if matches!(name.as_str(), "worddocument" | "0table" | "1table" | "data") {
                        ensure!(
                            !entries.iter().any(|(k, _)| k == &name),
                            "DOC 包含重复的数据流"
                        );
                        entries.push((name, stream(e)?));
                    }
                }
                _ => {}
            }
        }
        let mut small = vec![];
        let mut mini_fat = vec![];
        if entries
            .iter()
            .map(|(_, s)| s)
            .chain(packages.values())
            .any(|s| (1..4096).contains(&s.size))
        {
            let ms = stream(root)?;
            small = main.chain(ms.start, Some(ms.size), raw.len())?;
            let n = header(64)? as usize;
            ensure!(n > 0 && n <= count, "DOC 小扇区分配表无效");
            let pages = main.chain(header(60)?, Some(n * width), raw.len())?;
            mini_fat = words(&pages).take(small.len().div_ceil(64)).collect();
        }
        Ok(Self {
            main,
            small,
            mini_fat,
            entries,
            packages,
        })
    }

    pub(super) fn stream(&self, name: &str) -> Result<Vec<u8>> {
        let Some((_, s)) = self.entries.iter().find(|(n, _)| n == name) else {
            return Ok(vec![]);
        };
        self.read_stream(*s)
    }

    pub(super) fn package(&self, id: u32) -> Option<Vec<u8>> {
        self.read_stream(*self.packages.get(&id)?).ok()
    }

    fn read_stream(&self, s: Stream) -> Result<Vec<u8>> {
        match s.size {
            0 => Ok(vec![]),
            1..4096 => Sectors {
                bytes: &self.small,
                width: 64,
                fat: std::borrow::Cow::Borrowed(&self.mini_fat),
            }
            .chain(s.start, Some(s.size), 4096),
            n => self.main.chain(s.start, Some(n), self.main.bytes.len()),
        }
    }
}
