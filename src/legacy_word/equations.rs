//! Read only the MathML representation of an embedded OpenDocument formula.
//! Unknown structures fall through to the picture path instead of dropping
//! operators, or invoking the object's application to activate it.
use super::compound::File;
use crate::omml::{formula_html, symbol};
use roxmltree::{Document, Node, ParsingOptions};
use std::io::{Cursor, Read};
use zip::ZipArchive;

#[derive(Default)]
pub(super) struct Equations<'a> {
    file: Option<&'a File<'a>>,
    attempts: usize,
    bytes: usize,
}

impl<'a> Equations<'a> {
    pub fn new(file: &'a File<'a>) -> Self {
        Self {
            file: Some(file),
            ..Self::default()
        }
    }
    pub fn get(&mut self, id: u32) -> Option<String> {
        if self.attempts >= 512 || self.bytes >= 8 << 20 {
            return None;
        }
        self.attempts += 1;
        let data = self.file?.package(id)?;
        self.bytes += data.len();
        let mut zip = ZipArchive::new(Cursor::new(data)).ok()?;
        if zip.len() > 32 {
            return None;
        }
        let mut mime = String::new();
        zip.by_name("mimetype")
            .ok()?
            .take(64)
            .read_to_string(&mut mime)
            .ok()?;
        if mime.trim() != "application/vnd.oasis.opendocument.formula" {
            return None;
        }
        let mut xml = String::new();
        let mut content = zip.by_name("content.xml").ok()?;
        if content.size() > 256 * 1024 {
            return None;
        }
        (&mut content)
            .take(256 * 1024 + 1)
            .read_to_string(&mut xml)
            .ok()?;
        if xml.len() > 256 * 1024 {
            return None;
        }
        self.bytes += xml.len();
        mathml(&xml)
    }
}

fn mathml(xml: &str) -> Option<String> {
    let tree = Document::parse_with_options(
        xml,
        ParsingOptions {
            nodes_limit: 8192,
            ..ParsingOptions::default()
        },
    )
    .ok()?;
    let root = tree.root_element();
    if !root.has_tag_name(("http://www.w3.org/1998/Math/MathML", "math")) {
        return None;
    }
    let tex = convert(root, 0)?;
    if tex.is_empty() || tex.len() > 16384 {
        return None;
    }
    Some(formula_html(&tex, false))
}

fn convert(n: Node<'_, '_>, depth: usize) -> Option<String> {
    if depth > 48 {
        return None;
    }
    let children = || n.children().filter(|c| c.is_element());
    let arg = |i| convert(children().nth(i)?, depth + 1);
    let seq = || {
        children()
            .map(|c| convert(c, depth + 1))
            .collect::<Option<String>>()
    };
    Some(match n.tag_name().name() {
        "math" | "mrow" | "mstyle" => seq()?,
        "semantics" => arg(0)?,
        "mi" | "mn" | "mo" => symbol(n.text()?.trim()),
        "mtext" => format!(r"\text{{{}}}", symbol(n.text()?)),
        "mspace" => r"\,".into(),
        "msup" => format!("{{{}}}^{{{}}}", arg(0)?, arg(1)?),
        "msub" => format!("{{{}}}_{{{}}}", arg(0)?, arg(1)?),
        "msubsup" => format!("{{{}}}_{{{}}}^{{{}}}", arg(0)?, arg(1)?, arg(2)?),
        "mfrac" => format!(r"\frac{{{}}}{{{}}}", arg(0)?, arg(1)?),
        "msqrt" => format!(r"\sqrt{{{}}}", seq()?),
        "mroot" => format!(r"\sqrt[{}]{{{}}}", arg(1)?, arg(0)?),
        "mover" => format!(r"\overset{{{}}}{{{}}}", arg(1)?, arg(0)?),
        "munder" => format!(r"\underset{{{}}}{{{}}}", arg(1)?, arg(0)?),
        "munderover" => format!(
            r"\overset{{{}}}{{\underset{{{}}}{{{}}}}}",
            arg(2)?,
            arg(1)?,
            arg(0)?
        ),
        _ => return None,
    })
}
