//! SQLite is owned by worker threads. The window never parses a manuscript to draw a row.
use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};
use std::{collections::HashSet, path::Path, sync::LazyLock, time::Duration};

pub struct Store {
    pub(crate) conn: Connection,
}
pub const MAX_HTML: usize = 48 * 1024 * 1024;

pub fn plain_text(html: &str) -> String {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<[^>]*>").unwrap());
    let stripped = TAG.replace_all(html, |caps: &regex::Captures<'_>| {
        let tag = caps[0]
            .trim_start_matches(['<', '/'])
            .split([' ', '>', '/'])
            .next()
            .unwrap_or("");
        match tag {
            "img" => " [图片] ",
            "br" | "p" | "li" | "div" | "td" | "th" | "h1" | "h2" | "h3" | "h4" | "tr"
            | "blockquote" => "\n",
            _ => "",
        }
    });
    html_escape::decode_html_entities(&stripped)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Count a run of Latin letters or digits as one spoken word, a Han character as one.
pub fn word_count(text: &str) -> usize {
    let mut n = 0;
    let mut latin = false;
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            if !latin {
                n += 1;
            }
            latin = true;
        } else {
            latin = false;
            n += usize::from(c.is_alphanumeric());
        }
    }
    n
}

pub fn opt_id(v: &Value) -> Result<Option<i64>> {
    if v.is_null() {
        Ok(None)
    } else {
        Ok(Some(id(v)?))
    }
}
fn id(v: &Value) -> Result<i64> {
    v.as_i64().filter(|i| *i > 0).context("无效编号")
}
fn ids(v: &Value) -> Result<Vec<i64>> {
    if v.is_null() {
        return Ok(vec![]);
    }
    let mut unique = HashSet::new();
    let mut out = vec![];
    for item in v.as_array().context("请先选择稿件或文件夹")? {
        let i = id(item)?;
        if unique.insert(i) {
            out.push(i);
        }
    }
    Ok(out)
}
fn name(v: &Value) -> Result<&str> {
    let s = v.as_str().unwrap_or_default().trim();
    ensure!(
        !s.is_empty() && s.chars().count() <= 300,
        "名称不能为空，最多 300 个字符"
    );
    Ok(s)
}
fn ensure_folder(c: &Connection, folder: Option<i64>) -> Result<()> {
    if let Some(f) = folder {
        ensure!(
            c.query_row(
                "SELECT EXISTS(SELECT 1 FROM folders WHERE id=?1)",
                [f],
                |r| r.get::<_, bool>(0)
            )?,
            "文件夹已不存在，请刷新后重试"
        );
    }
    Ok(())
}
pub(crate) fn insert_folder(c: &Connection, label: &str, parent: Option<i64>) -> Result<i64> {
    c.execute(
        "INSERT INTO folders(name,parent) VALUES(?1,?2)",
        params![label, parent],
    )?;
    Ok(c.last_insert_rowid())
}
/// Encode punctuation as well as CJK scalars. A quoted FTS phrase then matches
/// an exact substring, even when the query contains quotes, %, or SQL syntax.
pub fn search_tokens(text: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(text.len().saturating_mul(2));
    for ch in text.chars().flat_map(char::to_lowercase) {
        let code = if ch.is_whitespace() { 32 } else { ch as u32 };
        let _ = write!(out, "{code:x} ");
    }
    out
}
fn put_body(c: &Connection, i: i64, html: &str, plain: &str) -> Result<()> {
    c.execute("INSERT INTO bodies(id,html) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET html=excluded.html",params![i,html])?;
    c.execute(
        "INSERT OR REPLACE INTO terms(rowid,tokens) VALUES(?1,?2)",
        params![i, search_tokens(plain)],
    )?;
    Ok(())
}
pub(crate) fn insert(
    c: &Connection,
    title: &str,
    html: &str,
    folder: Option<i64>,
    source: Option<&str>,
) -> Result<i64> {
    ensure!(
        html.len() <= MAX_HTML,
        "单篇图文内容超过 48 MiB，请压缩图片后重试"
    );
    let plain = plain_text(html);
    let preview: String = plain.chars().take(100).collect();
    let words = word_count(&plain);
    c.execute(
        "INSERT INTO docs(title,preview,words,folder,source) VALUES(?1,?2,?3,?4,?5)",
        params![title, preview, words, folder, source],
    )?;
    let i = c.last_insert_rowid();
    put_body(c, i, html, &plain)?;
    Ok(i)
}

/// Save the folder trail before ON DELETE SET NULL removes the link.
/// This also preserves the path of documents already in the recycle bin.
fn trash_folders(db: &Connection, selected: &[i64]) -> Result<()> {
    if selected.is_empty() {
        return Ok(());
    }
    let mut stmt = db.prepare("SELECT id,parent,name FROM folders")?;
    let tree = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                (r.get::<_, Option<i64>>(1)?, r.get::<_, String>(2)?),
            ))
        })?
        .collect::<rusqlite::Result<std::collections::HashMap<_, _>>>()?;
    let roots = selected.iter().copied().collect::<HashSet<_>>();
    let mut detach = db.prepare(
        "UPDATE docs SET deleted=1,revision=revision+(deleted=0),trash_path=?1 WHERE folder=?2",
    )?;
    for &folder in tree.keys() {
        let mut path = Vec::new();
        let mut within = false;
        let mut cur = Some(folder);
        while let Some(i) = cur {
            let (parent, label) = tree.get(&i).context("稿库缺少父文件夹")?;
            ensure!(path.len() < 512, "文件夹过深或存在循环，已取消删除");
            within |= roots.contains(&i);
            path.push(label);
            cur = *parent;
        }
        if within {
            path.reverse();
            detach.execute(params![serde_json::to_string(&path)?, folder])?;
        }
    }
    for folder in roots {
        db.execute("DELETE FROM folders WHERE id=?1", [folder])?;
    }
    Ok(())
}

fn restore_doc(db: &Connection, id: i64) -> Result<()> {
    let trail: Option<String> = db
        .query_row(
            "SELECT trash_path FROM docs WHERE id=?1 AND deleted=1 AND folder IS NULL",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let mut parent: Option<i64> = None;
    if let Some(json) = trail {
        let path: Vec<String> = serde_json::from_str(&json).context("文件夹记录损坏")?;
        ensure!(path.len() <= 512, "文件夹过深");
        for name in path {
            let found = db
                .query_row(
                    "SELECT id FROM folders WHERE name=?1 COLLATE NOCASE AND parent IS ?2",
                    params![name, parent],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?;
            parent = Some(match found {
                Some(i) => i,
                None => insert_folder(db, &name, parent)?,
            });
        }
    }
    db.execute("UPDATE docs SET folder=COALESCE(folder,?1),deleted=0,trash_path=NULL WHERE id=?2 AND deleted=1",params![parent,id])?;
    Ok(())
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let mut conn = Connection::open(path).context("无法打开稿库，请检查所在目录的写入权限")?;
        conn.busy_timeout(Duration::from_secs(8))?;
        conn.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF;
                            PRAGMA temp_store=MEMORY; PRAGMA cache_size=-8192;",
        )?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(version <= 2, "该稿库由更高版本创建，请使用相应版本打开");
        if version == 0 {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            ensure!(!tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%')",[],|r|r.get::<_,bool>(0))?,
                "此文件不是新版稿库，请从稿库界面导入旧版数据库");
            tx.execute_batch(include_str!("schema.sql"))?;
            tx.commit()?;
        } else if version == 1 {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(
                "ALTER TABLE docs ADD COLUMN trash_path TEXT; PRAGMA user_version=2;",
            )?;
            tx.commit()?;
        }
        Ok(Self { conn })
    }
    pub fn memory() -> Result<Self> {
        Self::open(Path::new(":memory:"))
    }

    pub fn call(&mut self, command: &str, p: &Value) -> Result<Value> {
        match command {
            "list" => self.list(p),
            "get" => self.get(id(&p["id"])?),
            "save" => self.save(p),
            "folder" | "rename" | "move" | "star" | "trash" | "restore" | "purge" => {
                self.manage(command, p)
            }
            "opened" => {
                let changed=self.conn.execute("UPDATE docs SET opened=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?1 AND deleted=0",[id(&p["id"])?])?;
                ensure!(changed == 1, "稿件已移入回收站或不存在");
                Ok(json!(true))
            }
            "progress" => {
                let ratio = p["value"].as_f64().context("无效播放进度")?.clamp(0., 1.);
                self.conn.execute(
                    "UPDATE docs SET progress=?1 WHERE id=?2 AND deleted=0",
                    params![ratio, id(&p["id"])?],
                )?;
                Ok(json!(true))
            }
            "settings" => {
                let value: Option<String> = self
                    .conn
                    .query_row(
                        "SELECT value FROM preferences WHERE key='settings'",
                        [],
                        |r| r.get(0),
                    )
                    .optional()?;
                Ok(match value {
                    Some(s) => serde_json::from_str(&s)?,
                    None => json!({}),
                })
            }
            "setSettings" => {
                let s = p.to_string();
                ensure!(p.is_object() && s.len() <= 32768, "设置格式不正确");
                self.conn.execute("INSERT INTO preferences(key,value) VALUES('settings',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",[s])?;
                Ok(json!(true))
            }
            _ => bail!("未知稿库操作"),
        }
    }
    pub fn get(&self, i: i64) -> Result<Value> {
        self.conn.query_row("SELECT d.id,d.title,b.html,d.folder,d.revision,d.progress,d.words,d.starred
          FROM docs d JOIN bodies b ON b.id=d.id WHERE d.id=?1 AND d.deleted=0",[i],
          |r|Ok(json!({"id":r.get::<_,i64>(0)?,"title":r.get::<_,String>(1)?,"html":r.get::<_,String>(2)?,
            "folderId":r.get::<_,Option<i64>>(3)?,"revision":r.get::<_,i64>(4)?,"progress":r.get::<_,f64>(5)?,
            "words":r.get::<_,i64>(6)?,"starred":r.get::<_,bool>(7)?})))
          .optional()?.context("稿件不存在或已移入回收站")
    }
    fn list(&mut self, p: &Value) -> Result<Value> {
        let tx = self.conn.transaction()?;
        let c = &tx;
        let view = p["view"].as_str().unwrap_or("all");
        let mut condition = match view {
            "all" => "deleted=0".to_string(),
            "trash" => "deleted=1".to_string(),
            "folder" => match opt_id(&p["folderId"])? {
                Some(f) => format!("deleted=0 AND folder={f}"),
                None => "deleted=0 AND folder IS NULL".to_string(),
            },
            "recent" => "deleted=0 AND opened IS NOT NULL".to_string(),
            "starred" => "deleted=0 AND starred=1".to_string(),
            _ => bail!("无法识别的视图"),
        };
        let order = if view == "recent" {
            "opened DESC"
        } else {
            match p["sort"].as_str() {
                Some("title") => "title COLLATE NOCASE",
                Some("created") => "created DESC",
                Some("words") => "words DESC",
                _ => "updated DESC",
            }
        };
        let q = p["q"].as_str().unwrap_or_default().trim();
        ensure!(q.len() <= 2048, "搜索内容太长");
        let mut query_args = Vec::<&str>::new();
        let pattern;
        if !q.is_empty() {
            condition.push_str(" AND (instr(lower(title),lower(?1))>0 OR id IN (SELECT rowid FROM terms WHERE terms MATCH ?2))");
            pattern = format!("\"{}\"", search_tokens(q));
            query_args.extend([q, &pattern]);
        }
        let size = p["pageSize"].as_i64().unwrap_or(40).clamp(1, 100);
        let from = (p["page"].as_i64().unwrap_or(1).clamp(1, 100_000_000) - 1) * size;
        let total: i64 = c.query_row(
            &format!("SELECT COUNT(*) FROM docs WHERE {condition}"),
            rusqlite::params_from_iter(query_args.iter()),
            |r| r.get(0),
        )?;
        let sql = format!(
            "SELECT id,title,preview,words,folder,updated,created,starred,progress,opened,trash_path FROM docs
            WHERE {condition} ORDER BY {order},id DESC LIMIT {size} OFFSET {from}"
        );
        let items=c.prepare(&sql)?.query_map(rusqlite::params_from_iter(query_args.iter()),|r|Ok(json!({
            "id":r.get::<_,i64>(0)?, "title":r.get::<_,String>(1)?, "preview":r.get::<_,String>(2)?,
            "words":r.get::<_,i64>(3)?, "folderId":r.get::<_,Option<i64>>(4)?,
            "updatedAt":r.get::<_,String>(5)?, "createdAt":r.get::<_,String>(6)?,
            "starred":r.get::<_,bool>(7)?, "progress":r.get::<_,f64>(8)?, "lastPlayed":r.get::<_,Option<String>>(9)?,
            "trashPath":r.get::<_,Option<String>>(10)?.and_then(|s|serde_json::from_str::<Vec<String>>(&s).ok())
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let folders=c.prepare("SELECT id,name,parent,(SELECT count(*) FROM docs d WHERE d.folder=f.id AND d.deleted=0)
            FROM folders f ORDER BY name COLLATE NOCASE,id")?.query_map([],|r|Ok(json!({
            "id":r.get::<_,i64>(0)?, "name":r.get::<_,String>(1)?, "parentId":r.get::<_,Option<i64>>(2)?,"count":r.get::<_,i64>(3)?
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let counts=c.query_row("SELECT (SELECT count(*) FROM docs WHERE deleted=0),
            (SELECT count(*) FROM docs WHERE deleted=0 AND opened IS NOT NULL),
            (SELECT count(*) FROM docs WHERE deleted=0 AND starred=1),
            (SELECT count(*) FROM docs WHERE deleted=1)",[],|r|Ok(json!({
            "all":r.get::<_,i64>(0)?,"recent":r.get::<_,i64>(1)?,"starred":r.get::<_,i64>(2)?,"trash":r.get::<_,i64>(3)?
        })))?;
        tx.commit()?;
        Ok(json!({"items":items,"total":total,"folders":folders,"counts":counts}))
    }
    fn save(&mut self, p: &Value) -> Result<Value> {
        let title = name(&p["title"])?;
        let html = p["html"].as_str().context("正文格式不正确")?;
        ensure!(
            html.len() <= MAX_HTML,
            "图文内容超过 48 MiB，请压缩图片再保存"
        );
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (i, rev) = if let Some(i) = opt_id(&p["id"])? {
            let rev = id(&p["revision"])?;
            let plain = plain_text(html);
            let preview: String = plain.chars().take(100).collect();
            let n=tx.execute("UPDATE docs SET title=?1,preview=?2,words=?3,updated=strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                revision=revision+1 WHERE id=?4 AND revision=?5 AND deleted=0",
                params![title,preview,word_count(&plain),i,rev])?;
            ensure!(
                n == 1,
                "原稿已改动或已删除。当前编辑内容仍保留，请用“另存为新稿”保全修改。"
            );
            put_body(&tx, i, html, &plain)?;
            (i, rev + 1)
        } else {
            let f = opt_id(&p["folderId"])?;
            ensure_folder(&tx, f)?;
            (insert(&tx, title, html, f, None)?, 1)
        };
        tx.commit()?;
        Ok(json!({"id":i,"revision":rev}))
    }
    fn manage(&mut self, cmd: &str, p: &Value) -> Result<Value> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let docs = ids(&p["ids"])?;
        let folders = ids(&p["folderIds"])?;
        let mut result = json!(true);
        match cmd {
            "folder" => {
                let label = name(&p["name"])?;
                let parent = opt_id(&p["parentId"])?;
                ensure_folder(&tx, parent)?;
                let f = opt_id(&p["id"])?;
                ensure!(!tx.query_row("SELECT EXISTS(SELECT 1 FROM folders WHERE name=?1 COLLATE NOCASE AND parent IS ?2 AND id IS NOT ?3)",
                    params![label,parent,f],|r|r.get::<_,bool>(0))?,"同一位置已有该名称的文件夹");
                if let Some(i) = f {
                    ensure!(
                        tx.execute("UPDATE folders SET name=?1 WHERE id=?2", params![label, i])?
                            == 1,
                        "原文件夹不存在"
                    );
                } else {
                    result = json!(insert_folder(&tx, label, parent)?);
                }
            }
            "rename" => {
                ensure!(tx.execute("UPDATE docs SET title=?1,revision=revision+1,updated=strftime('%Y-%m-%dT%H:%M:%fZ','now')
                    WHERE id=?2 AND deleted=0",params![name(&p["title"])?,id(&p["id"])?])?==1,"稿件不存在");
            }
            "move" => {
                let target = opt_id(&p["target"])?;
                ensure_folder(&tx, target)?;
                for &f in &folders {
                    ensure_folder(&tx, Some(f))?;
                    ensure!(!tx.query_row("WITH RECURSIVE ancestors(id,parent) AS (
                        SELECT id,parent FROM folders WHERE id=?1 UNION SELECT f.id,f.parent FROM folders f JOIN ancestors a ON a.parent=f.id
                    ) SELECT EXISTS(SELECT 1 FROM ancestors WHERE id=?2)",params![target,f],|r|r.get::<_,bool>(0))?,
                        "不能把文件夹移入自身或子文件夹");
                }
                for f in folders {
                    ensure!(!tx.query_row("SELECT EXISTS(SELECT 1 FROM folders WHERE parent IS ?1 AND id<>?2 AND name=(SELECT name FROM folders WHERE id=?2) COLLATE NOCASE)",params![target,f],|r|r.get::<_,bool>(0))?,"目标位置已有同名文件夹，请先重命名");
                    tx.execute(
                        "UPDATE folders SET parent=?1 WHERE id=?2",
                        params![target, f],
                    )?;
                }
                for i in docs {
                    ensure!(
                        tx.execute(
                            "UPDATE docs SET folder=?1 WHERE id=?2 AND deleted=0",
                            params![target, i]
                        )? == 1,
                        "稿件已不存在，已取消本次移动"
                    );
                }
            }
            "trash" => {
                for i in docs {
                    tx.execute(
                        "UPDATE docs SET deleted=1,revision=revision+1 WHERE id=?1 AND deleted=0",
                        [i],
                    )?;
                }
                trash_folders(&tx, &folders)?;
            }
            "restore" => {
                for i in docs {
                    restore_doc(&tx, i)?;
                }
            }
            "purge" => {
                for i in docs {
                    tx.execute("DELETE FROM terms WHERE rowid IN (SELECT id FROM docs WHERE id=?1 AND deleted=1)",[i])?;
                    tx.execute("DELETE FROM docs WHERE id=?1 AND deleted=1", [i])?;
                }
            }
            "star" => {
                let active = p["value"].as_bool().context("收藏状态异常")?;
                for i in docs {
                    tx.execute(
                        "UPDATE docs SET starred=?1 WHERE id=?2 AND deleted=0",
                        params![active, i],
                    )?;
                }
            }
            _ => bail!("无法识别的稿库操作"),
        }
        tx.commit()?;
        Ok(result)
    }

    /// Never replace an existing file. The SQLite backup API takes a consistent snapshot.
    pub fn snapshot(&self, path: &Path) -> Result<()> {
        let lock = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)
            .context("无法新建备份，请选择可写位置和未使用的文件名")?;
        drop(lock);
        let copy = (|| -> Result<()> {
            self.conn.backup(rusqlite::DatabaseName::Main, path, None)?;
            let ro = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            ensure!(
                ro.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok",
                "备份完整性检查失败"
            );
            Ok(())
        })();
        if copy.is_err() {
            let _ = std::fs::remove_file(path);
        }
        copy
    }
}
