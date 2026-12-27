//! Serialize writes and native pickers away from the GUI thread.
use crate::{Event, Request};
use anyhow::{Context, Result, bail, ensure};
use rfd::FileDialog;
use serde_json::{Value, json};
use std::{
    fs::OpenOptions,
    io::Write,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool, mpsc},
    thread,
};
use tao::event_loop::EventLoopProxy;
use teleprompter::{
    db::{Store, opt_id},
    import::{image_data, import_paths, markdown, migrate, read_small},
    omml::from_clipboard,
};

pub(crate) struct Job {
    pub req: Request,
    pub picker: Option<FileDialog>,
    pub dropped: Vec<PathBuf>,
}

pub(crate) fn start(
    mut store: Store,
    proxy: EventLoopProxy<Event>,
    cancel: Arc<AtomicBool>,
) -> mpsc::Sender<Option<Job>> {
    let (send, recv) = mpsc::channel::<Option<Job>>();
    thread::spawn(move || {
        for queued in recv {
            let Some(job) = queued else {
                break;
            };
            let id = job.req.id;
            let r = process(&mut store, job, &cancel, |p| {
                let _ = proxy.send_event(Event::Deliver(json!({"type":"importProgress","data":p})));
            });
            let msg = match r {
                Ok(v) => json!({"id":id,"value":v}),
                Err(e) => json!({"id":id,"error":format!("{e:#}")}),
            };
            let _ = proxy.send_event(Event::Deliver(msg));
        }
        // Drain every accepted operation, then let SQLite close before Tao exits.
        drop(store);
        let _ = proxy.send_event(Event::Stopped);
    });
    send
}
pub(crate) fn needs_dialog(cmd: &str) -> bool {
    matches!(
        cmd,
        "importFiles" | "importFolder" | "importLegacy" | "backup" | "image" | "export"
    )
}
fn process(
    store: &mut Store,
    job: Job,
    cancel: &AtomicBool,
    notify: impl FnMut(Value),
) -> Result<Value> {
    let cmd = job.req.cmd.as_str();
    let p = &job.req.payload;
    let picker = job.picker.unwrap_or_default();
    let field = |key: &str| p[key].as_str().context("输入数据不完整");
    match cmd {
        "importFiles" | "importFolder" | "dropImport" => {
            let files = match cmd {
                "importFiles" => picker
                    .set_title("导入稿件")
                    .add_filter("稿件", &["docx", "doc", "txt", "md", "markdown"])
                    .pick_files()
                    .unwrap_or_default(),
                "importFolder" => picker
                    .set_title("选择要导入的文件夹")
                    .pick_folder()
                    .into_iter()
                    .collect(),
                _ => job.dropped,
            };
            if files.is_empty() {
                return Ok(Value::Null);
            }
            import_paths(store, &files, opt_id(&p["folderId"])?, cancel, notify)
        }
        "importLegacy" => {
            let Some(path) = picker
                .set_title("选择旧版 teleprompter.db 或新版稿库备份")
                .add_filter("提词器稿库", &["db", "sqlite3"])
                .pick_file()
            else {
                return Ok(Value::Null);
            };
            migrate(store, &path, cancel, notify)
        }
        "backup" => {
            let Some(path) = picker
                .set_title("备份稿库到新文件")
                .set_file_name("提词器稿库.sqlite3")
                .add_filter("稿库备份", &["sqlite3"])
                .save_file()
            else {
                return Ok(Value::Null);
            };
            store.snapshot(&path)?;
            Ok(json!(path))
        }
        "image" | "droppedImage" => {
            let files = if cmd == "image" {
                picker
                    .set_title("插入本地图片")
                    .add_filter("图片", &["png", "jpg", "jpeg", "webp", "gif", "bmp"])
                    .pick_files()
                    .unwrap_or_default()
            } else {
                job.dropped
            };
            let mut items = vec![];
            let mut size = 0;
            for path in files {
                let img = image_data(&read_small(&path, 16 << 20)?)?;
                size += img.len();
                ensure!(size <= teleprompter::db::MAX_HTML, "图片合计超过单篇上限");
                items.push(
                    json!({"src":img,"alt":path.file_name().unwrap_or_default().to_string_lossy()}),
                );
            }
            Ok(json!(items))
        }
        "export" => {
            let txt = p["format"] == "txt";
            let ext = if txt { "txt" } else { "html" };
            let title = field("title")?
                .chars()
                .filter(|c| !c.is_control() && !r#"\/:*?"<>|"#.contains(*c))
                .take(100)
                .collect::<String>();
            let Some(mut path) = picker
                .set_title("导出稿件到新文件")
                .set_file_name(format!("{}.{ext}", title.trim()))
                .add_filter(if txt { "纯文本" } else { "离线网页" }, &[ext])
                .save_file()
            else {
                return Ok(Value::Null);
            };
            if path.extension().is_none() {
                path.set_extension(ext);
            }
            ensure!(
                path.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(ext)),
                "请选择 .{ext} 文件"
            );
            let text = field("content")?;
            let mut out = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .context("请选择可写位置和没有使用过的文件名，原文件不会被覆盖")?;
            let saved = out.write_all(text.as_bytes()).and_then(|_| out.sync_all());
            drop(out);
            if let Err(e) = saved {
                let _ = std::fs::remove_file(&path);
                bail!("写入未完成，{e}");
            }
            Ok(json!(path))
        }
        "markdown" => Ok(json!(markdown(field("text")?, None)?)),
        "officeMath" => {
            let items = p["items"].as_array().context("公式格式错误")?;
            ensure!(items.len() <= 2048, "请分段粘贴公式");
            let result: Vec<_> = items
                .iter()
                .map(|v| v.as_str().and_then(|s| from_clipboard(s).ok()))
                .collect();
            Ok(json!(result))
        }
        _ => store.call(cmd, p),
    }
}
