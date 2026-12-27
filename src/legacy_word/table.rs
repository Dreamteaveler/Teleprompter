//! Rows in a binary DOC have independent cell boundaries. Build a common
//! grid before emitting HTML, so wide cells align even without merge flags.
use super::{properties::Paragraph, u16_at};
use crate::db::MAX_HTML;
use anyhow::{Result, ensure};
use std::collections::HashMap;
use std::fmt::Write;

#[derive(Default)]
pub(super) struct Table {
    rows: Vec<Row>,
    pending: Vec<String>,
    cell: String,
}

struct Row {
    cells: Vec<String>,
    edges: Vec<i16>,
    flags: Vec<u16>,
    header: bool,
}

#[derive(Default)]
struct Cell {
    html: String,
    width: usize,
    height: usize,
}

impl Table {
    pub fn close_to(tables: &mut Vec<Self>, depth: usize, out: &mut String) -> Result<()> {
        while tables.len() > depth {
            let mut child = tables.pop().expect("nonempty table stack");
            let dst = match tables.last_mut() {
                Some(parent) => &mut parent.cell,
                None => &mut *out,
            };
            child.flush(dst)?;
        }
        tables.resize_with(depth, Self::default);
        Ok(())
    }
    pub fn paragraph(&mut self, p: &Paragraph<'_>, html: &str, end_cell: bool) -> Result<()> {
        self.cell.push_str(html);
        if end_cell || p.inner_cell {
            ensure!(self.pending.len() < 1024, "DOC 单行表格过大");
            self.pending.push(std::mem::take(&mut self.cell));
        }
        Ok(())
    }
    pub fn row(&mut self, def: &[u8], header: bool) -> Result<()> {
        if !self.cell.is_empty() {
            self.pending.push(std::mem::take(&mut self.cell))
        }
        if self.pending.is_empty() {
            return Ok(());
        }
        ensure!(self.rows.len() < 65536, "DOC 表格行数过多");
        let n = def.first().copied().unwrap_or(0) as usize;
        let mut edges = vec![];
        let mut flags = vec![0; self.pending.len()];
        if n == self.pending.len() && n <= 63 && def.len() >= 3 + n * 2 {
            edges = (0..=n)
                .map(|i| u16_at(def, 1 + i * 2).unwrap_or(0) as i16)
                .collect();
            if !edges.windows(2).all(|e| e[0] < e[1]) {
                edges.clear()
            }
            for (i, f) in flags.iter_mut().enumerate() {
                *f = u16_at(def, 3 + 2 * n + 20 * i).unwrap_or(0);
            }
        }
        self.rows.push(Row {
            cells: std::mem::take(&mut self.pending),
            edges,
            flags,
            header,
        });
        Ok(())
    }
    pub fn flush(&mut self, out: &mut String) -> Result<()> {
        self.row(&[], false)?;
        if self.rows.is_empty() {
            return Ok(());
        }
        let mut grid: Vec<i16> = self
            .rows
            .iter()
            .flat_map(|r| r.edges.iter().copied())
            .collect();
        grid.sort_unstable();
        // Near-identical edges are common after independent row resizing.
        grid.dedup_by(|a, b| a.abs_diff(*b) <= 18);
        let column = |edge: i16| grid.partition_point(|v| i32::from(*v) + 18 < i32::from(edge));
        let mut cells: Vec<Vec<Cell>> = Vec::with_capacity(self.rows.len());
        let mut previous = HashMap::<(usize, usize), (usize, usize)>::new();
        for row in &mut self.rows {
            let mut current = HashMap::new();
            let mut rendered = vec![];
            let mut i = 0;
            while i < row.cells.len() {
                let mut html = std::mem::take(&mut row.cells[i]);
                let flags = row.flags[i];
                let mut end = i + 1;
                if flags & 3 >= 2 {
                    while end < row.cells.len() && row.flags[end] & 3 == 1 {
                        append_content(&mut html, &row.cells[end]);
                        end += 1;
                    }
                }
                let (left, right) = if row.edges.is_empty() || grid.len() > 256 {
                    (i, end)
                } else {
                    (column(row.edges[i]), column(row.edges[end]))
                };
                let key = (left, right);
                let vertical = (flags >> 5) & 3;
                if vertical == 1
                    && let Some(&(r, c)) = previous.get(&key)
                {
                    let origin = &mut cells[r][c];
                    origin.height += 1;
                    append_content(&mut origin.html, &html);
                    current.insert(key, (r, c));
                } else {
                    if vertical == 3 {
                        current.insert(key, (cells.len(), rendered.len()));
                    }
                    rendered.push(Cell {
                        html,
                        width: right.saturating_sub(left).max(1),
                        height: 1,
                    });
                }
                i = end;
            }
            previous = current;
            cells.push(rendered);
        }
        out.push_str("<table>");
        // Reuse the same grid as colspan. Cumulative rounding in hundredths
        // of a percent avoids drift when several columns are nearly equal.
        if (3..=256).contains(&grid.len())
            && self.rows.iter().all(|r| {
                !r.edges.is_empty()
                    && column(r.edges[0]) == 0
                    && column(r.edges[r.edges.len() - 1]) == grid.len() - 1
                    && r.edges.windows(2).all(|e| column(e[0]) < column(e[1]))
            })
        {
            let width = u32::from(grid[0].abs_diff(grid[grid.len() - 1]));
            let mut last = 0;
            out.push_str("<colgroup>");
            for &edge in &grid[1..] {
                let right = (u32::from(grid[0].abs_diff(edge)) * 10_000 + width / 2) / width;
                let span = right - last;
                write!(
                    out,
                    r#"<col style="width:{}.{:02}%">"#,
                    span / 100,
                    span % 100
                )?;
                last = right;
            }
            out.push_str("</colgroup>");
        }
        out.push_str("<tbody>");
        for (row, cells) in self.rows.drain(..).zip(cells) {
            let tag = if row.header { "th" } else { "td" };
            out.push_str("<tr>");
            for cell in cells {
                write!(out, "<{tag}")?;
                if cell.width > 1 {
                    write!(out, " colspan=\"{}\"", cell.width)?;
                }
                if cell.height > 1 {
                    write!(out, " rowspan=\"{}\"", cell.height)?;
                }
                write!(out, ">{}</{tag}>", cell.html)?;
            }
            out.push_str("</tr>");
            ensure!(out.len() <= MAX_HTML, "DOC 表格过大");
        }
        out.push_str("</tbody></table>");
        Ok(())
    }
}

fn append_content(dst: &mut String, html: &str) {
    if html.contains("<img ") || !crate::db::plain_text(html).is_empty() {
        dst.push_str(html);
    }
}
