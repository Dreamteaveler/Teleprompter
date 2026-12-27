use serde_json::{Value, json};
use std::{fs, io::Write, path::PathBuf, sync::atomic::AtomicBool};
use teleprompter::{
    db::{Store, word_count},
    import::{import_paths, markdown, migrate, read_document},
    omml::from_clipboard,
};

fn folder(store: &mut Store, name: &str, parent: Option<i64>) -> i64 {
    store
        .call("folder", &json!({"name":name,"parentId":parent}))
        .unwrap()
        .as_i64()
        .unwrap()
}
fn doc(store: &mut Store, title: &str, html: &str, f: Option<i64>) -> Value {
    store
        .call("save", &json!({"title":title,"html":html,"folderId":f}))
        .unwrap()
}
fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tp-test-{}-{name}", std::process::id()));
    fs::create_dir_all(&d).unwrap();
    d
}
#[test]
fn paging_search_stars_and_revision_conflicts() {
    let mut s = Store::memory().unwrap();
    let a = doc(
        &mut s,
        "中文标题",
        "<p>包含 Δ 和 20%_OK</p><img src=\"data:image/png;base64,AAAA\">",
        None,
    );
    let id = a["id"].as_i64().unwrap();
    for i in 1..85 {
        doc(&mut s, &format!("讲义{i}"), "这里是正文", None);
    }
    let page = s.call("list", &json!({"page":3})).unwrap();
    assert_eq!(page["total"], 85);
    assert_eq!(page["items"].as_array().unwrap().len(), 5);
    assert!(!page.to_string().contains("data:image"));
    assert_eq!(s.call("list", &json!({"q":"%_ok"})).unwrap()["total"], 1);
    s.call("star", &json!({"ids":[id],"value":true})).unwrap();
    s.call("opened", &a).unwrap();
    s.call("progress", &json!({"id":id,"value":0.46})).unwrap();
    let res = s.call("list", &json!({"view":"starred"})).unwrap();
    assert_eq!(res["total"], 1);
    assert_eq!(res["counts"]["recent"], 1);
    assert_eq!(s.get(id).unwrap()["progress"], 0.46);
    let save = json!({"id":id,"revision":1,"title":"改稿","html":"<strong>删改</strong>"});
    assert!(s.call("save", &save).is_ok());
    assert!(s.call("save", &save).is_err());
    assert_eq!(s.get(id).unwrap()["revision"], 2);
    assert_eq!(s.call("list", &json!({"q":"删改"})).unwrap()["total"], 1);
    assert_eq!(word_count("Hello, World！中国 12"), 5);
}

#[test]
fn nested_batch_moves_rollback_and_recovery() {
    let mut s = Store::memory().unwrap();
    let a = folder(&mut s, "课", None);
    let b = folder(&mut s, "节", Some(a));
    let c = folder(&mut s, "字幕", None);
    let d = doc(&mut s, "稿件", "<p>内容</p>", Some(b));
    let i = d["id"].as_i64().unwrap();
    assert!(
        s.call("move", &json!({"ids":[i],"folderIds":[c,a],"target":b}))
            .is_err()
    );
    assert_eq!(s.get(i).unwrap()["folderId"], b);
    assert!(s.call("move", &json!({"ids":[i,999],"target":c})).is_err());
    assert_eq!(s.get(i).unwrap()["folderId"], b);
    s.call("purge", &json!({"ids":[i]})).unwrap();
    assert!(s.get(i).is_ok());
    s.call("trash", &json!({"folderIds":[a,b],"ids":[i]}))
        .unwrap();
    let list = s.call("list", &json!({"view":"trash"})).unwrap();
    assert_eq!(list["total"], 1);
    assert_eq!(list["folders"].as_array().unwrap().len(), 1);
    s.call("restore", &json!({"ids":[i]})).unwrap();
    assert_eq!(list["items"][0]["trashPath"], json!(["课", "节"]));
    let restored = s.get(i).unwrap()["folderId"].as_i64().unwrap();
    let list = s.call("list", &json!({})).unwrap();
    let all = list["folders"].as_array().unwrap();
    let child = all.iter().find(|f| f["id"] == restored).unwrap();
    assert_eq!(child["name"], "节");
    assert!(
        all.iter()
            .any(|f| f["id"] == child["parentId"] && f["name"] == "课")
    );
    s.call("trash", &json!({"ids":[i]})).unwrap();
    s.call("purge", &json!({"ids":[i]})).unwrap();
    assert_eq!(
        s.call("list", &json!({"view":"trash"})).unwrap()["total"],
        0
    );
}

#[test]
fn markdown_formulas_tables_and_markup() {
    let out = markdown(
        "理论 $E=mc^2$ 与下列数据\n\n|甲|乙|\n|--|--|\n|4|5|\n\n<script>alert(1)</script>",
        None,
    )
    .unwrap();
    assert!(out.contains("data-tex=\"E=mc^2\""), "{out}");
    assert!(out.contains("<table>"));
    assert!(!out.contains("<script>"));
    assert_eq!(from_clipboard(r#"<m:oMath><m:f><m:num><m:r><m:t>x</m:t></m:r></m:num><m:den><m:r><m:t>2</m:t></m:r></m:den></m:f></m:oMath>"#).unwrap(),r"\frac{x}{2}");
    assert!(from_clipboard("<m:oMath><m:t>1").is_err());
}
#[test]
fn word_table_merges_image_and_math() {
    let d = temp("word");
    let f = d.join("表格.docx");
    let mut z = zip::ZipWriter::new(fs::File::create(&f).unwrap());
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    z.start_file("word/document.xml", options).unwrap();
    z.write_all(br#"<w:document xmlns:w="urn:w" xmlns:r="urn:r" xmlns:m="urn:m" xmlns:a="urn:a"><w:body>
       <w:p><w:r><w:rPr><w:b/></w:rPr><w:t>A &amp; B</w:t></w:r></w:p>
       <w:tbl><w:tr><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p><w:r><w:t>one</w:t></w:r></w:p></w:tc>
       <w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr><w:p><m:oMath><m:rad><m:deg/><m:e><m:r><m:t>9</m:t></m:r></m:e></m:rad></m:oMath></w:p></w:tc></w:tr>
       <w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc><w:tc><w:p><w:r><w:drawing><a:blip r:embed="pic"/></w:drawing></w:r></w:p></w:tc></w:tr>
       </w:tbl></w:body></w:document>"#).unwrap();
    z.start_file("word/_rels/document.xml.rels", options)
        .unwrap();
    z.write_all(br#"<Relationships><Relationship Id="pic" Type="doc/image" Target="media/pic.png"/></Relationships>"#).unwrap();
    z.start_file("word/media/pic.png", options).unwrap();
    z.write_all(b"\x89PNG\r\n\x1a\nfixture").unwrap();
    drop(z.finish().unwrap());
    let html = read_document(&f).unwrap();
    for s in [
        "<strong>A &amp; B</strong>",
        "rowspan=\"2\"",
        "colspan=\"2\"",
        r#"\sqrt{9}"#,
        "data:image/png;base64,",
    ] {
        assert!(html.contains(s), "{s} absent in {html}");
    }
    fs::remove_file(f).unwrap();
    fs::remove_dir(d).unwrap();
}

#[test]
fn backup_legacy_and_reimport() {
    let d = temp("backup");
    let source = d.join("old.db");
    let backup = d.join("new.sqlite3");
    let legacy = rusqlite::Connection::open(&source).unwrap();
    legacy.execute_batch("CREATE TABLE folders(id INTEGER PRIMARY KEY,name TEXT,parent_folder_id INTEGER);
      CREATE TABLE manuscripts(id INTEGER PRIMARY KEY,title TEXT,content TEXT,parent_folder_id INTEGER,created_at TEXT,updated_at TEXT);
      INSERT INTO folders VALUES(1,'A',NULL),(2,'B',1);
      INSERT INTO manuscripts VALUES(2,'旧稿','<p>含正文</p>',2,'2026-07-03','2026-09-16');").unwrap();
    drop(legacy);
    let bytes = fs::read(&source).unwrap();
    let mut s = Store::memory().unwrap();
    let cancel = AtomicBool::new(false);
    assert_eq!(
        migrate(&mut s, &source, &cancel, |_| {}).unwrap()["added"],
        1
    );
    assert_eq!(
        migrate(&mut s, &source, &cancel, |_| {}).unwrap()["skipped"],
        1
    );
    assert_eq!(fs::read(&source).unwrap(), bytes);
    s.snapshot(&backup).unwrap();
    assert!(s.snapshot(&backup).is_err());
    let mut s2 = Store::memory().unwrap();
    migrate(&mut s2, &backup, &cancel, |_| {}).unwrap();
    assert_eq!(s2.get(1).unwrap()["html"], "<p>含正文</p>");
    assert_eq!(s2.get(1).unwrap()["folderId"], 2);
    fs::remove_file(source).unwrap();
    fs::remove_file(backup).unwrap();
    fs::remove_dir(d).unwrap();
}

#[test]
fn folder_import_with_failed_file_cancel_and_skip() {
    let d = temp("folder");
    let tree = d.join("课程");
    fs::create_dir_all(&tree).unwrap();
    let txt = tree.join("一.txt");
    let broken = tree.join("二.docx");
    fs::write(&txt, [0xff, 0xfe, 0x2d, 0x4e]).unwrap();
    fs::write(&broken, b"bad file").unwrap();
    let mut s = Store::memory().unwrap();
    let run = |s: &mut Store, c| {
        import_paths(
            s,
            std::slice::from_ref(&tree),
            None,
            &AtomicBool::new(c),
            |_| {},
        )
        .unwrap()
    };
    assert_eq!(run(&mut s, true)["added"], 0);
    let first = run(&mut s, false);
    assert_eq!(first["added"], 1);
    assert_eq!(first["errors"].as_array().unwrap().len(), 1);
    assert_eq!(s.get(1).unwrap()["html"], "<p>中</p>");
    assert_eq!(run(&mut s, false)["skipped"], 1);
    fs::remove_file(txt).unwrap();
    fs::remove_file(broken).unwrap();
    fs::remove_dir(tree).unwrap();
    fs::remove_dir(d).unwrap();
}

#[test]
fn plain_legacy_inequality_and_cancelled_migration() {
    let dir = temp("inequality");
    let file = dir.join("旧版.db");
    let source = rusqlite::Connection::open(&file).unwrap();
    source.execute_batch("CREATE TABLE manuscripts(id INTEGER PRIMARY KEY,title TEXT,content TEXT,created_at TEXT,updated_at TEXT);
        INSERT INTO manuscripts VALUES(1,'条件','当 x<y 且 z>1 时
代入 $a<b$','2024-01-01','2024-01-02');
        INSERT INTO manuscripts VALUES(2,'图文','<P>保留 <b>格式</b></P>','2024-01-01','2024-01-02');").unwrap();
    drop(source);
    let mut s = Store::memory().unwrap();
    let cancel = AtomicBool::new(false);
    let stopped = migrate(&mut s, &file, &cancel, |_| {
        cancel.store(true, std::sync::atomic::Ordering::Relaxed)
    })
    .unwrap();
    assert_eq!(stopped["cancelled"], true);
    assert_eq!(s.call("list", &json!({})).unwrap()["total"], 0);
    let result = migrate(&mut s, &file, &AtomicBool::new(false), |_| {}).unwrap();
    assert_eq!(result["added"], 2);
    let html = s.get(1).unwrap()["html"].as_str().unwrap().to_owned();
    assert!(html.contains("x&lt;y") && html.contains("$a&lt;b$") && html.contains("</p><p>"));
    assert_eq!(s.get(2).unwrap()["html"], "<P>保留 <b>格式</b></P>");
    assert_eq!(s.call("list", &json!({"q":"x<y"})).unwrap()["total"], 1);
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn purge_never_deletes_an_active_document_or_its_search_entry() {
    let mut s = Store::memory().unwrap();
    let a = doc(&mut s, "删除", "<p>特征串删稿</p>", None);
    let b = doc(&mut s, "保留", "<p>特征串保留</p>", None);
    s.call("trash", &json!({"ids":[a["id"]]})).unwrap();
    s.call("purge", &json!({"ids":[a["id"],b["id"]]})).unwrap();
    assert_eq!(s.call("list", &json!({"q":"特征串"})).unwrap()["total"], 1);
    assert_eq!(
        s.call("list", &json!({"view":"trash"})).unwrap()["total"],
        0
    );
    assert!(s.get(a["id"].as_i64().unwrap()).is_err());
    assert_eq!(s.get(b["id"].as_i64().unwrap()).unwrap()["title"], "保留");
}

#[test]
fn txt_import_preserves_plain_paragraphs_encodings_and_duplicates() {
    let dir = temp("plain-text");
    let file = dir.join("中文讲稿.TXT");
    let text = "中文\r\n\r\nA&B <b>α</b> > 0\r\n";
    let plain = "<p>中文</p><p><br></p><p>A&amp;B &lt;b&gt;α&lt;/b&gt; &gt; 0</p>";
    let mut utf16_le = vec![0xff, 0xfe];
    let mut utf16_be = vec![0xfe, 0xff];
    for unit in text.encode_utf16() {
        utf16_le.extend(unit.to_le_bytes());
        utf16_be.extend(unit.to_be_bytes());
    }
    for bytes in [
        text.as_bytes().to_vec(),
        format!("\u{feff}{text}").into_bytes(),
        utf16_le,
        utf16_be,
    ] {
        fs::write(&file, bytes).unwrap();
        assert_eq!(read_document(&file).unwrap(), plain);
    }
    // GBK "中文" followed by one four-byte GB18030 character.
    fs::write(&file, b"\xd6\xd0\xce\xc4\r\n\x95\x32\x82\x36").unwrap();
    let mut store = Store::memory().unwrap();
    let target = folder(&mut store, "课程", None);
    let mut import = || {
        import_paths(
            &mut store,
            std::slice::from_ref(&file),
            Some(target),
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap()
    };
    assert_eq!(import()["added"], 1);
    assert_eq!(import()["skipped"], 1);
    let saved = store.get(1).unwrap();
    assert_eq!(saved["html"], "<p>中文</p><p>𠀀</p>");
    assert_eq!(saved["folderId"], target);
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn invalid_doc_is_reported_without_hiding_other_files() {
    let dir = temp("not-word");
    let bad = dir.join("错误.DOC");
    fs::write(&bad, b"plain text with the wrong extension").unwrap();
    fs::write(dir.join("~$锁定.doc"), b"not a document").unwrap();
    fs::write(dir.join("正常.txt"), "这篇仍要导入").unwrap();
    let mut store = Store::memory().unwrap();
    let result = import_paths(
        &mut store,
        std::slice::from_ref(&dir),
        None,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(result["total"], 2);
    assert_eq!(result["added"], 1);
    assert_eq!(result["errors"].as_array().unwrap().len(), 1);
    let error = result["errors"][0].as_str().unwrap();
    assert!(
        error.contains("错误.DOC") && !error.contains("%1"),
        "{error}"
    );
    assert_eq!(store.get(1).unwrap()["title"], "正常");
    assert!(store.get(2).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "Set TP_SAMPLES and TP_CONTROLS to local DOC and independent DOCX fixtures"]
fn real_binary_doc_import_keeps_content_and_layout_without_office() {
    use teleprompter::db::plain_text;
    let source = PathBuf::from(std::env::var_os("TP_SAMPLES").expect("set TP_SAMPLES"));
    let controls = PathBuf::from(std::env::var_os("TP_CONTROLS").expect("set TP_CONTROLS"));
    let compact = |html: &str| plain_text(html).split_whitespace().collect::<String>();
    let dir = temp("binary-word");
    for (name, table) in [
        ("simple.doc", false),
        ("simple-table.doc", true),
        ("信息公开申请表.DOC", true),
    ] {
        let bytes = fs::read(source.join(name)).unwrap();
        let file = dir.join("旧版 讲稿.DOC");
        let adjacent = file.with_extension("docx");
        fs::write(&file, &bytes).unwrap();
        fs::write(&adjacent, b"do not overwrite").unwrap();
        let mut store = Store::memory().unwrap();
        let target = folder(&mut store, "导入目标", None);
        let mut import = || {
            import_paths(
                &mut store,
                std::slice::from_ref(&file),
                Some(target),
                &AtomicBool::new(false),
                |value| {
                    let label = value["name"].as_str().unwrap();
                    assert!(
                        !label.contains("用 Word") && !label.contains("转换"),
                        "{label}"
                    );
                },
            )
            .unwrap()
        };
        let result = import();
        assert_eq!(result["added"], 1, "{name} {result}");
        assert_eq!(result["warnings"], json!([]), "{name} {result}");
        assert_eq!(import()["skipped"], 1);
        let saved = store.get(1).unwrap();
        let actual = saved["html"].as_str().unwrap();
        let reference = read_document(&controls.join(name).with_extension("docx")).unwrap();
        assert_eq!(compact(actual), compact(&reference), "{name}");
        assert_eq!(actual.contains("<table>"), table, "{name}");
        if name == "simple-table.doc" {
            assert_eq!(actual.matches("<tr>").count(), 2);
            assert_eq!(actual.matches("<td").count(), 6);
        }
        if name.ends_with(".DOC") {
            assert_eq!(actual.matches("<tr>").count(), 15);
            assert_eq!(actual.matches("<td").count(), 43);
            assert_eq!(actual.matches("<col ").count(), 7);
            assert!(actual.contains(r#"<col style="width:7.14%">"#));
            assert!(actual.contains("colspan=") && actual.contains("rowspan="));
            assert!(actual.contains(r#"align="center""#) && actual.contains("<strong>"));
        }
        assert_eq!(saved["title"], "旧版 讲稿");
        assert_eq!(saved["folderId"], target);
        assert!(store.get(2).is_err());
        assert_eq!(fs::read(&file).unwrap(), bytes);
        assert_eq!(fs::read(adjacent).unwrap(), b"do not overwrite");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "Set TP_DOC_CORPUS to the Apache POI binary Word fixtures"]
fn binary_doc_corpus_covers_common_layouts_and_older_files() {
    let root = PathBuf::from(std::env::var_os("TP_DOC_CORPUS").expect("set TP_DOC_CORPUS"));
    let sample = |name: &str| {
        let path = root.join(format!("{name}.doc"));
        let source = fs::read(&path).unwrap();
        let html = read_document(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(fs::read(&path).unwrap(), source);
        html
    };
    let tables = |name, rows, cells| {
        let html = sample(name);
        assert_eq!(html.matches("<tr>").count(), rows, "{name}");
        assert_eq!(html.matches("<td").count(), cells, "{name}");
        html
    };
    assert!(tables("innertable", 5, 13).matches("<table>").count() == 2);
    assert!(tables("table-merges", 4, 11).contains("colspan=\"5\""));
    tables("simple-table2", 3, 9);
    let h = sample("HeaderFooterUnicode");
    assert!(h.contains("Molière") && h.contains("€") && h.contains("<em>"));
    assert!(h.contains("<h1>") && h.contains("<strong>"));
    let h = sample("hyperlink");
    assert!(h.contains("<u>Hyperlink text</u>") && !h.contains("HYPERLINK"));
    assert_eq!(sample("footnote").trim(), "<p>Test text</p>");
    let field = sample("test-fields");
    assert!(field.contains("19/11/2010") && !field.contains("CREATEDATE"));
    assert!(field.contains("Field in text box: 2") && !field.contains("EDITTIME"));
    assert!(!field.contains("Textbox in header") && !field.contains("Field in comment"));
    assert!(!field.contains("未能导入"));
    assert!(sample("simple-list").contains("3.\u{a0}Third item"));
    let h = sample("Lists");
    assert!(h.contains("✓\u{a0}Tick") && h.contains("2.2.2.1.\u{a0}OL"));
    assert!(h.contains("\u{3000}Indented twice"));
    let math = sample("equation");
    assert!(math.contains(r#"data-tex="{a}^{n}+{b}^{n}={c}^{n};n&gt;2""#));
    assert!(!math.contains("未能导入") && !math.contains("EMBED"));
    let pictures = sample("two_images");
    assert_eq!(pictures.matches("<img ").count(), 2);
    assert!(
        pictures.contains("data:image/jpeg;base64,/9j/")
            && pictures.contains("data:image/png;base64,iVBOR")
    );
    for name in ["PngPicture", "Picture_Alternative_Text"] {
        assert!(
            sample(name).contains("data:image/png;base64,iVBOR"),
            "{name}"
        );
    }
    let floating = sample("FloatingPictures");
    assert!(floating.matches("<img ").count() >= 19);
    assert!(floating.contains("EMF 预览未能导入"));
    let objects = sample("testPictures");
    assert!(objects.matches("<img ").count() >= 5 && objects.contains("WMF 矢量图未能导入"));
    assert!(objects.contains("<strong>Caption</strong>"));
    assert_eq!(objects.matches("未能导入，请检查原稿").count(), 2);
    assert!(sample("Word6").contains("jumps over the lazy dog"));
    let older = sample("Word95");
    assert!(older.contains(r##"<font color="#ff0000">RED</font>"##));
    assert!(older.contains(r##"<font color="#0000ff"><strong>BLUE BOLD</strong>"##));
    assert!(older.contains("<sup>th</sup>"));
}
