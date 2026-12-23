//! Read OOXML directly. No Office process, shell command, or temporary extraction.
use crate::{
    db::MAX_HTML,
    import::image_data,
    omml::{attr, child, flag, formula_html, tex},
};
use anyhow::{Context, Result, ensure};
use roxmltree::{Document, Node};
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek},
    path::Path,
};
use zip::ZipArchive;

fn member<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str, limit: u64) -> Result<Vec<u8>> {
    let file = zip
        .by_name(name)
        .with_context(|| format!("文档缺少 {name}"))?;
    ensure!(file.size() <= limit, "文档中 {name} 过大");
    let mut bytes = vec![];
    file.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "解压内容超过限制");
    Ok(bytes)
}

fn safe_tree<'a>(xml: &'a str) -> Result<Document<'a>> {
    let tree = Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            nodes_limit: 700_000,
            ..Default::default()
        },
    )
    .context("Word XML 无法解析")?;
    ensure!(
        tree.descendants()
            .all(|n| n.ancestors().take(96).count() < 96),
        "Word 文档嵌套过深"
    );
    Ok(tree)
}

pub fn read_docx(path: &Path) -> Result<String> {
    let mut zip =
        ZipArchive::new(File::open(path)?).context("不是有效的 .docx 文件，或文件已加密")?;
    ensure!(zip.len() <= 30_000, "Word 文档包含过多文件");
    let main = String::from_utf8(member(&mut zip, "word/document.xml", 24 << 20)?)?;
    let doc = safe_tree(&main)?;
    let mut images = HashMap::new();
    let mut total = 0;
    if zip
        .file_names()
        .any(|s| s == "word/_rels/document.xml.rels")
    {
        let xml = String::from_utf8(member(&mut zip, "word/_rels/document.xml.rels", 4 << 20)?)?;
        let rels = safe_tree(&xml)?;
        for rel in rels
            .descendants()
            .filter(|n| n.tag_name().name() == "Relationship")
        {
            if attr(rel, "TargetMode") == Some("External")
                || !attr(rel, "Type").is_some_and(|s| s.ends_with("/image"))
            {
                continue;
            }
            let Some(id) = attr(rel, "Id") else { continue };
            let target = attr(rel, "Target")
                .unwrap_or_default()
                .trim_start_matches("/word/")
                .replace("%20", " ");
            if !target.starts_with("media/") || target.contains("..") {
                continue;
            }
            if let Ok(bytes) = member(&mut zip, &format!("word/{target}"), 16 << 20) {
                total += bytes.len();
                ensure!(total <= 36 << 20, "一篇稿件的图片合计超过 36 MiB");
                if let Ok(data) = image_data(&bytes) {
                    images.insert(id.to_owned(), data);
                }
            }
        }
    }
    let body = doc
        .descendants()
        .find(|n| n.tag_name().name() == "body")
        .context("Word 文档缺少正文")?;
    let mut render = Render {
        images: &images,
        used: 0,
        numbers: HashMap::new(),
    };
    let text = render.blocks(body)?;
    ensure!(!text.trim().is_empty(), "文档内没有可读内容");
    Ok(text)
}

struct Render<'a> {
    images: &'a HashMap<String, String>,
    used: usize,
    numbers: HashMap<String, usize>,
}
fn children<'a, 'i>(n: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(Node::is_element)
}
fn value<'a>(n: Node<'a, '_>, key: &str) -> Option<&'a str> {
    child(n, key).and_then(|v| attr(v, "val"))
}
fn wrap(tag: &str, inner: &str) -> String {
    format!("<{tag}>{inner}</{tag}>")
}

impl Render<'_> {
    fn blocks(&mut self, n: Node<'_, '_>) -> Result<String> {
        let mut html = String::new();
        for x in children(n) {
            let part = match x.tag_name().name() {
                "p" => self.paragraph(x)?,
                "tbl" => self.table(x)?,
                "sdt" | "sdtContent" | "customXml" | "ins" | "moveTo" => self.blocks(x)?,
                "oMath" | "oMathPara" => self.inline(x)?,
                _ => continue,
            };
            ensure!(
                html.len() + part.len() <= MAX_HTML,
                "Word 图文内容超过 48 MiB"
            );
            html.push_str(&part);
            html.push('\n');
        }
        Ok(html)
    }
    fn paragraph(&mut self, n: Node<'_, '_>) -> Result<String> {
        let props = child(n, "pPr");
        let style = props
            .and_then(|p| value(p, "pStyle"))
            .unwrap_or("")
            .to_ascii_lowercase();
        let tag = match style.as_str() {
            "heading1" | "标题1" | "1" | "title" => "h1",
            "heading2" | "标题2" | "2" => "h2",
            "heading3" | "标题3" | "3" => "h3",
            _ => "p",
        };
        let mut s = String::new();
        if let Some(num) = props.and_then(|p| child(p, "numPr")) {
            let num_id = value(num, "numId").unwrap_or("0");
            if num_id != "0" {
                let level = value(num, "ilvl").unwrap_or("0");
                let count = self.numbers.entry(format!("{num_id}/{level}")).or_default();
                *count += 1;
                s.push_str(&format!("{}. ", *count));
            }
        }
        for x in children(n) {
            s.push_str(&self.inline(x)?);
        }
        if s.is_empty() {
            s.push_str("<br>");
        }
        let align = match props.and_then(|p| value(p, "jc")) {
            Some("center") => " align=\"center\"",
            Some("right" | "end") => " align=\"right\"",
            _ => "",
        };
        Ok(format!("<{tag}{align}>{s}</{tag}>"))
    }
    fn inline(&mut self, n: Node<'_, '_>) -> Result<String> {
        let tag = n.tag_name().name();
        if tag.ends_with("Pr")
            || matches!(
                tag,
                "del"
                    | "moveFrom"
                    | "delText"
                    | "instrText"
                    | "fldChar"
                    | "bookmarkStart"
                    | "bookmarkEnd"
            )
        {
            return Ok(String::new());
        }
        match tag {
            "oMath" => Ok(formula_html(
                &tex(n),
                n.parent()
                    .is_some_and(|p| p.tag_name().name() == "oMathPara"),
            )),
            "t" => Ok(html_escape::encode_text(n.text().unwrap_or("")).into_owned()),
            "tab" => Ok("&emsp;".into()),
            "br" | "cr" => Ok("<br>".into()),
            "noBreakHyphen" => Ok("‑".into()),
            "sym" => Ok(attr(n, "char")
                .and_then(|s| u32::from_str_radix(s, 16).ok())
                .and_then(char::from_u32)
                .map(|c| html_escape::encode_text(&c.to_string()).into_owned())
                .unwrap_or_default()),
            "AlternateContent" => {
                if let Some(x) = child(n, "Choice").or_else(|| child(n, "Fallback")) {
                    self.inline(x)
                } else {
                    Ok(String::new())
                }
            }
            "drawing" | "pict" | "object" => {
                if let Some(boxtext) = n
                    .descendants()
                    .find(|x| x.tag_name().name() == "txbxContent")
                {
                    return self.inline(boxtext);
                }
                let mut html = String::new();
                for x in n
                    .descendants()
                    .filter(|e| matches!(e.tag_name().name(), "blip" | "imagedata"))
                {
                    let link = attr(x, "embed").or_else(|| attr(x, "id")).unwrap_or("");
                    if let Some(data) = self.images.get(link) {
                        self.used += data.len();
                        ensure!(self.used <= MAX_HTML, "Word 图片重复引用过多");
                        html.push_str(&format!(r#"<img src="{data}" alt="文档插图">"#));
                    }
                }
                if html.is_empty() {
                    html.push_str("<mark>〔插图或嵌入对象未能导入，请检查原稿〕</mark>");
                }
                Ok(html)
            }
            _ => {
                let mut s = String::new();
                for x in children(n) {
                    s.push_str(&self.inline(x)?);
                }
                if tag == "r"
                    && !s.is_empty()
                    && let Some(p) = child(n, "rPr")
                {
                    for (prop, element) in [
                        ("b", "strong"),
                        ("i", "em"),
                        ("strike", "s"),
                        ("u", "u"),
                        ("highlight", "mark"),
                    ] {
                        if flag(p, prop) && value(p, prop) != Some("none") {
                            s = wrap(element, &s);
                        }
                    }
                    match value(p, "vertAlign") {
                        Some("superscript") => s = wrap("sup", &s),
                        Some("subscript") => s = wrap("sub", &s),
                        _ => {}
                    }
                    if let Some(color) = value(p, "color").filter(|s| {
                        s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()) && *s != "000000"
                    }) {
                        s = format!(r##"<font color="#{color}">{s}</font>"##);
                    }
                }
                Ok(s)
            }
        }
    }
    fn table(&mut self, n: Node<'_, '_>) -> Result<String> {
        struct Cell {
            width: usize,
            height: usize,
            html: String,
            head: bool,
        }
        let mut rows: Vec<Vec<Cell>> = vec![];
        let mut ongoing: HashMap<usize, (usize, usize)> = HashMap::new();
        for tr in children(n).filter(|x| x.tag_name().name() == "tr") {
            let head = child(tr, "trPr").is_some_and(|p| flag(p, "tblHeader"));
            let mut col = 0;
            let mut row = vec![];
            let mut next = HashMap::new();
            for tc in children(tr).filter(|x| x.tag_name().name() == "tc") {
                let props = child(tc, "tcPr");
                let width = props
                    .and_then(|p| value(p, "gridSpan"))
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(1usize)
                    .clamp(1, 1000);
                let merge = props.and_then(|p| child(p, "vMerge"));
                if let Some(m) = merge {
                    if attr(m, "val") != Some("restart")
                        && let Some(&(r, c)) = ongoing.get(&col)
                    {
                        let cell = &mut rows[r][c];
                        cell.height += 1;
                        let continuation = self.blocks(tc)?;
                        if !crate::db::plain_text(&continuation).trim().is_empty() {
                            cell.html.push_str(&continuation);
                        }
                        next.insert(col, (r, c));
                        col += width;
                        continue;
                    }
                    next.insert(col, (rows.len(), row.len()));
                }
                row.push(Cell {
                    width,
                    height: 1,
                    html: self.blocks(tc)?,
                    head,
                });
                col += width;
            }
            ongoing = next;
            rows.push(row);
        }
        let mut html = String::from("<table><tbody>");
        for row in rows {
            html.push_str("<tr>");
            for cell in row {
                let tag = if cell.head { "th" } else { "td" };
                html.push_str(&format!("<{tag}"));
                if cell.width > 1 {
                    html.push_str(&format!(" colspan=\"{}\"", cell.width));
                }
                if cell.height > 1 {
                    html.push_str(&format!(" rowspan=\"{}\"", cell.height));
                }
                html.push('>');
                html.push_str(&cell.html);
                html.push_str(&format!("</{tag}>"));
            }
            html.push_str("</tr>");
        }
        html.push_str("</tbody></table>");
        Ok(html)
    }
}
