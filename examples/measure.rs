//! Reproducible library check. Use a new scratch directory; no existing files are opened for writing.
use anyhow::{Result, ensure};
use rusqlite::{Connection, params};
use serde_json::json;
use std::{fs, path::PathBuf, sync::atomic::AtomicBool, time::Instant};
use teleprompter::{db::Store, import::import_paths};

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let dir = PathBuf::from(args.next().expect("scratch directory"));
    fs::create_dir(&dir)?;
    let db = dir.join("library.sqlite3");
    let mut s = Store::open(&db)?;
    let docs: Vec<_> = args.map(PathBuf::from).collect();
    if !docs.is_empty() {
        let result = import_paths(&mut s, &docs, None, &AtomicBool::new(false), |_| {})?;
        println!("import {result}");
        ensure!(result["errors"] == json!([]), "corpus import failed");
        let mut list = vec![];
        for v in s.call("list", &json!({}))?["items"].as_array().unwrap() {
            let data = s.get(v["id"].as_i64().unwrap())?;
            let h = data["html"].as_str().unwrap();
            println!(
                "{} · {} formulas, {} images, {} tables",
                data["title"],
                h.matches("data-tex=").count(),
                h.matches("<img ").count(),
                h.matches("<table").count()
            );
            list.push(data);
        }
        fs::write(dir.join("corpus.json"), serde_json::to_vec(&list)?)?;
    }
    drop(s);
    let mut conn = Connection::open(&db)?;
    let tx = conn.transaction()?;
    let text = "讲授课程的定义、公式与常见应用。".repeat(80);
    let html = format!("<p>{text}</p>");
    {
        let mut doc = tx.prepare("INSERT INTO docs(title,preview,words) VALUES(?1,?2,1280)")?;
        let mut body = tx.prepare("INSERT INTO bodies(id,html) VALUES(?1,?2)")?;
        let tokens = teleprompter::db::search_tokens(&text);
        let mut search = tx.prepare("INSERT INTO terms(rowid,tokens) VALUES(?1,?2)")?;
        for i in 1..=10_000 {
            doc.execute(params![
                format!("第 {i:05} 讲 · 测试稿件"),
                "讲授课程的定义、公式与常见应用。"
            ])?;
            let k = tx.last_insert_rowid();
            body.execute(params![k, html])?;
            search.execute(params![k, tokens])?;
        }
    }
    tx.commit()?;
    drop(conn);
    let mut times = vec![];
    for _ in 0..10 {
        let t = Instant::now();
        let mut s = Store::open(&db)?;
        let page = s.call("list", &json!({"view":"all","pageSize":40}))?;
        let micros = t.elapsed().as_micros();
        ensure!(
            page["items"].as_array().unwrap().len() == 40 && !page.to_string().contains("base64,")
        );
        times.push(micros);
    }
    let mut s = Store::open(&db)?;
    let t = Instant::now();
    let found = s.call("list", &json!({"q":"常见应用"}))?;
    let ms = t.elapsed().as_millis();
    ensure!(found["total"] == 10000);
    println!(
        "{} bytes, db open + page 1 (µs) {:?}, full text query (ms) {ms}",
        db.metadata()?.len(),
        times
    );
    Ok(())
}
