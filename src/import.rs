//! Text, Markdown, Word and database imports. No side effects in the source directory.
use crate::db::{MAX_HTML, Store, insert, insert_folder};
use anyhow::{Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use pulldown_cmark::{Event, Options, Parser, Tag, html};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

pub fn image_data(bytes: &[u8]) -> Result<String> {
    ensure!(bytes.len() <= 16 << 20, "图片超过 16 MiB，请先压缩");
    let kind = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        "jpeg"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "gif"
    } else if bytes.starts_with(b"BM") {
        "bmp"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(&b"WEBP"[..]) {
        "webp"
    } else {
        bail!("图片格式不支持。可使用 PNG、JPEG、GIF、BMP 或 WebP")
    };
    Ok(format!(
        "data:image/{kind};base64,{}",
        STANDARD.encode(bytes)
    ))
}
pub fn read_small(p: &Path, limit: usize) -> Result<Vec<u8>> {
    let f = fs::File::open(p)?;
    ensure!(
        f.metadata()?.len() <= limit as u64,
        "文件过大，请拆分后导入"
    );
    let mut bytes = vec![];
    f.take((limit + 1) as u64).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "文件超过限制");
    Ok(bytes)
}
fn decode(bytes: &[u8]) -> Result<String> {
    if let Some((codec, prefix)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, err) = codec.decode_without_bom_handling(&bytes[prefix..]);
        ensure!(!err, "编码异常，请另存为 UTF-8 再导入");
        return Ok(text.into_owned());
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(text.to_owned());
    }
    let (text, _, err) = encoding_rs::GB18030.decode(bytes);
    ensure!(!err, "无法识别文本编码，请另存为 UTF-8");
    Ok(text.into_owned())
}
fn local_image(base: Option<&Path>, src: &str) -> Option<String> {
    if src.starts_with("data:image/") {
        return Some(src.to_string());
    }
    let root = base?.canonicalize().ok()?;
    if src.contains([':', '\\']) || src.starts_with('/') || src.split('/').any(|p| p == "..") {
        return None;
    }
    let path = root.join(src.replace("%20", " ")).canonicalize().ok()?;
    if !path.starts_with(&root) || !path.is_file() {
        return None;
    }
    image_data(&read_small(&path, 16 << 20).ok()?).ok()
}
pub fn markdown(text: &str, base: Option<&Path>) -> Result<String> {
    ensure!(text.len() <= 10 << 20, "Markdown 超过 10 MiB");
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_MATH;
    let mut embedded = 0;
    let mut exceeded = false;
    let events = Parser::new_ext(text, options).map(|event| match event {
        Event::InlineMath(t) => Event::Html(crate::omml::formula_html(&t, false).into()),
        Event::DisplayMath(t) => Event::Html(crate::omml::formula_html(&t, true).into()),
        Event::SoftBreak => Event::HardBreak,
        Event::Html(t) | Event::InlineHtml(t) => Event::Text(t),
        Event::Start(Tag::Image {
            link_type,
            dest_url,
            title,
            id,
        }) => {
            let data = if exceeded {
                String::new()
            } else {
                local_image(base, &dest_url).unwrap_or_default()
            };
            embedded += data.len();
            if embedded > MAX_HTML {
                exceeded = true;
            }
            Event::Start(Tag::Image {
                link_type,
                dest_url: data.into(),
                title,
                id,
            })
        }
        other => other,
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    ensure!(!exceeded && out.len() <= MAX_HTML, "图文大小超过 48 MiB");
    Ok(out)
}
pub(crate) struct ParsedDocument {
    pub html: String,
    pub flattened_table: bool,
}

pub fn read_document(path: &Path) -> Result<String> {
    Ok(read_cancellable(path, &AtomicBool::new(false))?.html)
}
fn read_cancellable(path: &Path, cancel: &AtomicBool) -> Result<ParsedDocument> {
    ensure!(!cancel.load(Ordering::Relaxed), "已停止导入");
    let ext = extension(path);
    if ext == "doc" {
        #[cfg(windows)]
        return crate::legacy_word::read(path, cancel);
        #[cfg(not(windows))]
        bail!("旧版 DOC 需要 Windows 桌面版 Word，请先另存为 DOCX");
    }
    let html = if ext == "docx" {
        crate::word::read_docx(path)?
    } else {
        read_text(path, &ext)?
    };
    Ok(ParsedDocument {
        html,
        flattened_table: false,
    })
}
fn read_text(path: &Path, ext: &str) -> Result<String> {
    ensure!(
        matches!(ext, "txt" | "md" | "markdown"),
        "支持 Word (.docx、.doc)、TXT 与 Markdown"
    );
    let text = decode(&read_small(path, 10 << 20)?)?;
    ensure!(!text.contains('\0'), "文件包含无效字符，可能不是文本");
    if ext == "txt" {
        let mut result = String::new();
        for line in text.lines() {
            result.push_str("<p>");
            if line.is_empty() {
                result.push_str("<br>")
            } else {
                result.push_str(&html_escape::encode_text(line));
            }
            result.push_str("</p>");
            ensure!(result.len() <= MAX_HTML, "文本分段过多");
        }
        Ok(result)
    } else {
        markdown(&text, path.parent())
    }
}
fn extension(p: &Path) -> String {
    p.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

fn gather(
    path: &Path,
    files: &mut Vec<PathBuf>,
    depth: u8,
    errors: &mut Vec<String>,
    cancel: &AtomicBool,
) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Ok(());
    }
    ensure!(depth <= 50, "文件夹嵌套过深");
    ensure!(files.len() < 50_000, "一次最多导入 5 万个文件");
    let meta = path.symlink_metadata()?;
    if meta.is_symlink() {
        return Ok(());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Ok(());
        }
    }
    if meta.is_file() {
        if !path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .starts_with("~$")
            && (depth == 0
                || matches!(
                    extension(path).as_str(),
                    "docx" | "doc" | "txt" | "md" | "markdown"
                ))
        {
            files.push(path.to_owned());
        }
    } else if meta.is_dir() {
        for e in fs::read_dir(path)? {
            let p = e?.path();
            if p.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .starts_with('.')
            {
                continue;
            }
            if let Err(err) = gather(&p, files, depth + 1, errors, cancel) {
                if files.len() >= 50_000 {
                    return Err(err);
                }
                errors.push(format!("{} · {err}", p.display()));
            }
            if cancel.load(Ordering::Relaxed) {
                break;
            }
        }
    }
    Ok(())
}
fn source_matches(conn: &Connection, label: &str, html: &str) -> Result<bool> {
    Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM docs d JOIN bodies b ON b.id=d.id WHERE d.source=?1 AND b.html=?2 AND d.deleted=0)",
        params![label,html],|r|r.get(0))?)
}
fn import_one(
    batch: &mut rusqlite::Transaction<'_>,
    file: &Path,
    root: Option<&Path>,
    target: Option<i64>,
    cancel: &AtomicBool,
) -> Result<(bool, Option<&'static str>)> {
    let title = file.file_stem().unwrap_or_default().to_string_lossy();
    let ParsedDocument {
        html,
        flattened_table,
    } = read_cancellable(file, cancel)?;
    ensure!(!cancel.load(Ordering::Relaxed), "已停止导入");
    ensure!(!html.trim().is_empty(), "文档为空");
    let src = file.to_string_lossy();
    let tx = batch.savepoint()?;
    if source_matches(&tx, &src, &html)? {
        return Ok((false, None));
    }
    let mut folder = target;
    if let Some(base) = root
        && let Some(parent) = file.parent()
    {
        for entry in parent.strip_prefix(base)?.components() {
            let label = entry.as_os_str().to_string_lossy();
            let existing = tx
                .query_row(
                    "SELECT id FROM folders WHERE name=?1 COLLATE NOCASE AND parent IS ?2",
                    params![label, folder],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?;
            folder = Some(match existing {
                Some(i) => i,
                None => insert_folder(&tx, &label, folder)?,
            });
        }
    }
    insert(&tx, &title, &html, folder, Some(&src))?;
    tx.commit()?;
    let missing_media = html.contains("未能导入，请检查原稿") || html.contains(r#"src="""#);
    let warning = match (flattened_table, missing_media) {
        (true, true) => Some("表格已转成段落，部分图片或嵌入对象未导入，请核对原稿"),
        (true, false) => Some("表格已转成段落，请对照原稿核对行列顺序"),
        (false, true) => Some("部分插图或嵌入对象未导入"),
        (false, false) => None,
    };
    Ok((true, warning))
}
pub fn import_paths(
    store: &mut Store,
    paths: &[PathBuf],
    folder: Option<i64>,
    cancel: &AtomicBool,
    mut notify: impl FnMut(Value),
) -> Result<Value> {
    let mut files = vec![];
    let mut folders = vec![];
    let mut errors = vec![];
    let mut warnings = vec![];
    if paths.iter().any(|p| p.is_dir()) {
        notify(json!({"total":0,"done":0,"name":"正在整理文件夹中的稿件…"}));
    }
    for p in paths {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let start = files.len();
        if let Err(e) = gather(p, &mut files, 0, &mut errors, cancel) {
            errors.push(format!("{} · {e}", p.display()));
        }
        let base = if p.is_dir() { p.parent() } else { None };
        files[start..].sort();
        folders.resize(files.len(), base);
        if files.len() >= 50_000 {
            break;
        }
    }
    let mut added = 0;
    let mut skipped = 0;
    let mut last = std::time::Instant::now();
    // Avoid an fsync and a fresh FTS segment per file on slower drives.
    // A savepoint per document still isolates bad files. Completed items
    // are committed even when the user stops the remaining queue.
    let mut batch = store
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut checkpoint = std::time::Instant::now();
    for (index, (file, root)) in files.iter().zip(folders).enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let legacy = extension(file) == "doc";
        if legacy || index == 0 || last.elapsed().as_millis() >= 160 {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let label = if legacy {
                format!("正在用 Word 转换 {name}…")
            } else {
                name.into_owned()
            };
            notify(json!({"total":files.len(),"done":index,"name":label}));
            last = std::time::Instant::now();
        }
        if index > 0 && (index % 64 == 0 || checkpoint.elapsed().as_millis() >= 950) {
            batch.commit()?;
            batch = store
                .conn
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            checkpoint = std::time::Instant::now();
        }
        match import_one(&mut batch, file, root, folder, cancel) {
            Ok((true, warning)) => {
                added += 1;
                if let Some(message) = warning {
                    warnings.push(format!("{} · {message}", file.display()));
                }
            }
            Ok((false, _)) => skipped += 1,
            Err(_) if cancel.load(Ordering::Relaxed) => break,
            Err(e) => errors.push(format!("{} · {e:#}", file.display())),
        }
    }
    batch.commit()?;
    Ok(
        json!({"added":added,"skipped":skipped,"errors":errors,"warnings":warnings,"cancelled":cancel.load(Ordering::Relaxed),"total":files.len()}),
    )
}

// A literal '<' often appears in a lecture (e.g. x<y). Match actual
// legacy markup so a plain inequality never becomes an HTML tag.
fn legacy_html(body: &str) -> bool {
    static HTML: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)^\s*<(?:!doctype|html|body|p|div|span|table|h[1-6]|img|ul|ol|li|pre|blockquote|strong|em|b|i|u|s|strike|font|sup|sub|br|mark|code|hr)(?:\s|/?>)|</(?:p|span|div|table|strong|b|i|em|font|sup|sub|u)>|<(?:img|br)(?:\s|/?>)").unwrap()
    });
    HTML.is_match(body)
}

/// Merge a consistent read-only snapshot from the Python app or another portable copy.
/// IDs are remapped and existing manual edits are never updated by an import.
pub fn migrate(
    store: &mut Store,
    source: &Path,
    cancel: &AtomicBool,
    mut notify: impl FnMut(Value),
) -> Result<Value> {
    let conn = Connection::open_with_flags(
        source,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; BEGIN;")?;
    let has = |name: &str| {
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
            [name],
            |r| r.get::<_, bool>(0),
        )
    };
    let legacy = has("manuscripts")?;
    ensure!(
        legacy || (has("docs")? && has("bodies")? && has("folders")?),
        "未识别到提词器稿库"
    );
    if let Some(dest) = store.conn.path() {
        ensure!(
            Path::new(dest).canonicalize().ok() != source.canonicalize().ok(),
            "请选择其他稿库，不能将当前稿库导入自身"
        );
    }
    let mut tree = vec![];
    if has("folders")? {
        let sql = if legacy {
            "SELECT id,name,parent_folder_id FROM folders"
        } else {
            "SELECT id,name,parent FROM folders"
        };
        tree = conn
            .prepare(sql)?
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
    }
    let tx = store
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut map: HashMap<i64, i64> = HashMap::new();
    for _ in 0..128 {
        if tree.is_empty() {
            break;
        }
        let mut pending = vec![];
        for (i, name, parent) in tree.drain(..) {
            if parent.is_some_and(|d| !map.contains_key(&d)) {
                pending.push((i, name, parent));
                continue;
            }
            let target = parent.map(|p| map[&p]);
            let existing = tx
                .query_row(
                    "SELECT id FROM folders WHERE name=?1 AND parent IS ?2",
                    params![name, target],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?;
            let new = match existing {
                Some(id) => id,
                None => insert_folder(&tx, &name, target)?,
            };
            map.insert(i, new);
        }
        tree = pending;
    }
    ensure!(
        tree.is_empty(),
        "旧库文件夹存在循环、缺失或过深，已取消迁入"
    );
    let has_parent=legacy && conn.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('manuscripts') WHERE name='parent_folder_id')",[],|r|r.get::<_,bool>(0))?;
    let (count, sql) = if legacy {
        (
            "SELECT COUNT(*) FROM manuscripts",
            format!(
                "SELECT id,title,content,{},created_at,updated_at,NULL,0,0.0,0,NULL FROM manuscripts ORDER BY id",
                if has_parent {
                    "parent_folder_id"
                } else {
                    "NULL"
                }
            ),
        )
    } else {
        let track = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('docs') WHERE name='trash_path')",
            [],
            |r| r.get::<_, bool>(0),
        )?;
        let trail = if track { "d.trash_path" } else { "NULL" };
        (
            "SELECT COUNT(*) FROM docs",
            format!(
                "SELECT d.id,d.title,b.html,d.folder,d.created,d.updated,d.opened,d.starred,d.progress,d.deleted,{trail} FROM docs d JOIN bodies b ON b.id=d.id ORDER BY d.id"
            ),
        )
    };
    let total = conn.query_row(count, [], |r| r.get::<_, i64>(0))?;
    let mut query = conn.prepare(&sql)?;
    let mut rows = query.query([])?;
    let mut added = 0;
    let mut skipped = 0;
    let mut last = std::time::Instant::now();
    while let Some(row) = rows.next()? {
        if cancel.load(Ordering::Relaxed) {
            return Ok(json!({"cancelled":true,"added":0,"skipped":0,"errors":[],"total":total}));
        }
        let old: i64 = row.get(0)?;
        let title: String = row.get(1)?;
        let body: String = row.get(2)?;
        let folder = row
            .get::<_, Option<i64>>(3)?
            .and_then(|k| map.get(&k).copied());
        let src = format!("{}#{}", source.display(), old);
        if added + skipped == 0 || last.elapsed().as_millis() > 180 {
            notify(json!({"total":total,"done":added+skipped,"name":title}));
            last = std::time::Instant::now();
        }
        let normalized = if legacy && !legacy_html(&body) {
            body.lines()
                .map(|line| format!("<p>{}</p>", html_escape::encode_text(line)))
                .collect()
        } else {
            body
        };
        if tx.query_row("SELECT EXISTS(SELECT 1 FROM docs d JOIN bodies b ON b.id=d.id WHERE d.source=?1 AND b.html=?2)",
            params![src,normalized],|r|r.get::<_,bool>(0))?{skipped+=1;continue;}
        let i = insert(
            &tx,
            if title.trim().is_empty() {
                "未命名稿件"
            } else {
                &title
            },
            &normalized,
            folder,
            Some(&src),
        )?;
        tx.execute("UPDATE docs SET created=?1,updated=?2,opened=?3,starred=?4,progress=?5,deleted=?6,trash_path=?7 WHERE id=?8",params![
          row.get::<_,String>(4)?,row.get::<_,String>(5)?,row.get::<_,Option<String>>(6)?,
          row.get::<_,bool>(7)?,row.get::<_,f64>(8)?.clamp(0.,1.),row.get::<_,bool>(9)?,row.get::<_,Option<String>>(10)?,i
        ])?;
        added += 1;
    }
    ensure!(added + skipped == total, "源稿库正文缺失，已取消迁入");
    tx.commit()?;
    Ok(json!({"added":added,"skipped":skipped,"errors":[],"total":total,"cancelled":false}))
}
