//! Office Math (OMML) to editable TeX. Keep structural arguments grouped so a
//! superscript never accidentally attaches to the last operator of a fraction.
use anyhow::{Result, ensure};
use roxmltree::{Document, Node};

pub(crate) fn attr<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == name)
        .map(|a| a.value())
}
pub(crate) fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children()
        .find(|n| n.is_element() && n.tag_name().name() == name)
}
pub(crate) fn flag(n: Node<'_, '_>, key: &str) -> bool {
    child(n, key).is_some_and(|e| !matches!(attr(e, "val"), Some("0" | "false" | "off")))
}
pub(crate) fn formula_html(tex: &str, block: bool) -> String {
    let escaped = html_escape::encode_double_quoted_attribute(tex.trim());
    let (l, r) = if block {
        (r"\[", r"\]")
    } else {
        (r"\(", r"\)")
    };
    format!(
        r#"<span data-tex="{escaped}" data-display="{}">{l}{escaped}{r}</span>"#,
        u8::from(block)
    )
}
pub fn from_clipboard(fragment: &str) -> Result<String> {
    ensure!(fragment.len() < 1_000_000, "公式过长");
    let xml = format!(
        r#"<root xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"
        xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="urn:r"
        xmlns:o="urn:o" xmlns:v="urn:v" xmlns:w14="urn:w14" xmlns:w15="urn:w15" xmlns:mc="urn:mc">{fragment}</root>"#
    );
    let tree = Document::parse(&xml)?;
    let n = tree
        .descendants()
        .find(|n| n.tag_name().name() == "oMath")
        .ok_or_else(|| anyhow::anyhow!("没有找到 Word 公式"))?;
    ensure!(
        n.descendants().all(|x| x.ancestors().take(96).count() < 96),
        "公式层级过深"
    );
    Ok(tex(n))
}
pub(crate) fn symbol(text: &str) -> String {
    let mut s = String::new();
    for c in text.chars() {
        let v = match c {
            '\\' => r"\backslash ",
            '{' => r"\{",
            '}' => r"\}",
            '&' => r"\&",
            '#' => r"\#",
            '_' => r"\_",
            '^' => r"\hat{}",
            '~' => r"\sim ",
            '%' => r"\%",
            '$' => r"\$",
            '⋅' | '·' => r"\cdot ",
            '−' => "−",
            '×' => r"\times ",
            '÷' => r"\div ",
            '±' => r"\pm ",
            '→' => r"\rightarrow ",
            '←' => r"\leftarrow ",
            '⇒' => r"\Rightarrow ",
            '↔' => r"\leftrightarrow ",
            '↑' => r"\uparrow ",
            '↓' => r"\downarrow ",
            '≤' => r"\le ",
            '≥' => r"\ge ",
            '≠' => r"\ne ",
            '∑' => r"\sum ",
            '∏' => r"\prod ",
            '∫' => r"\int ",
            '∮' => r"\oint ",
            '∬' => r"\iint ",
            '∭' => r"\iiint ",
            '∂' => r"\partial ",
            '∇' => r"\nabla ",
            '∞' => r"\infty ",
            '⋯' => r"\cdots ",
            '…' => r"\ldots ",
            'ℏ' => r"\hbar ",
            '∈' => r"\in ",
            '∉' => r"\notin ",
            'ℝ' => r"\mathbb{R}",
            'ℂ' => r"\mathbb{C}",
            '√' => r"\surd ",
            '∪' => r"\cup ",
            '∩' => r"\cap ",
            '⋃' => r"\bigcup ",
            '⋂' => r"\bigcap ",
            'α' => r"\alpha ",
            'β' => r"\beta ",
            'γ' => r"\gamma ",
            'δ' => r"\delta ",
            'θ' => r"\theta ",
            'π' => r"\pi ",
            'λ' => r"\lambda ",
            'ν' => r"\nu ",
            'ψ' => r"\psi ",
            'μ' => r"\mu ",
            'σ' => r"\sigma ",
            'φ' => r"\varphi ",
            'Ω' => r"\Omega ",
            'Ψ' => r"\Psi ",
            'Σ' => r"\Sigma ",
            'Δ' => r"\Delta ",
            'Γ' => r"\Gamma ",
            '\u{2061}' | '\u{2062}' | '\u{200b}' => "",
            '\u{a0}' | ' ' => r"\,",
            _ if ('\u{3400}'..='\u{9fff}').contains(&c) || ('Ⅰ'..='ⅿ').contains(&c) => {
                s.push_str(&format!(r"\text{{{c}}}"));
                continue;
            }
            _ => {
                s.push(c);
                continue;
            }
        };
        s.push_str(v);
    }
    s
}
fn delimiter(s: &str) -> &str {
    match s {
        "{" => r"\{",
        "}" => r"\}",
        "⟨" | "〈" | "<" => r"\langle ",
        "⟩" | "〉" | ">" => r"\rangle ",
        "‖" | "∥" => r"\Vert ",
        "⌈" => r"\lceil ",
        "⌉" => r"\rceil ",
        "⌊" => r"\lfloor ",
        "⌋" => r"\rfloor ",
        "|" | "(" | ")" | "[" | "]" => s,
        _ => ".",
    }
}
pub(crate) fn tex(n: Node<'_, '_>) -> String {
    let tag = n.tag_name().name();
    if tag.ends_with("Pr") || tag.ends_with("PrChange") {
        return String::new();
    }
    let part = |name: &str| child(n, name).map(tex).unwrap_or_default();
    let parts = |name: &str| {
        n.children()
            .filter(|c| c.is_element() && c.tag_name().name() == name)
            .map(tex)
            .collect::<Vec<_>>()
    };
    let props = child(n, &format!("{tag}Pr"));
    let prop = |name: &str| {
        props
            .and_then(|p| child(p, name))
            .and_then(|p| attr(p, "val"))
    };
    let on = |name: &str| props.is_some_and(|p| flag(p, name));
    let sub = || {
        let a = part("sub");
        if a.trim().is_empty() || on("subHide") {
            String::new()
        } else {
            format!("_{{{a}}}")
        }
    };
    let sup = || {
        let a = part("sup");
        if a.trim().is_empty() || on("supHide") {
            String::new()
        } else {
            format!("^{{{a}}}")
        }
    };
    match tag {
        "t" => symbol(n.text().unwrap_or("")),
        "sSub" | "sSup" | "sSubSup" => format!("{{{}}}{}{}", part("e"), sub(), sup()),
        "sPre" => format!("{{}}{}{}{{{}}}", sub(), sup(), part("e")),
        "f" => match prop("type") {
            Some("noBar") => format!(
                r"\genfrac{{}}{{}}{{0pt}}{{}}{{{}}}{{{}}}",
                part("num"),
                part("den")
            ),
            Some("lin" | "skw") => format!("{{{}}}/{{{}}}", part("num"), part("den")),
            _ => format!(r"\frac{{{}}}{{{}}}", part("num"), part("den")),
        },
        "rad" => {
            let d = part("deg");
            let e = part("e");
            if d.is_empty() || on("degHide") {
                format!(r"\sqrt{{{e}}}")
            } else {
                format!(r"\sqrt[{d}]{{{e}}}")
            }
        }
        "nary" => {
            let operator = symbol(prop("chr").unwrap_or("∫"));
            let limits = if prop("limLoc") == Some("undOvr") {
                r"\limits "
            } else {
                ""
            };
            format!(
                r"\mathop{{{operator}}}{limits}{}{}{{{}}}",
                sub(),
                sup(),
                part("e")
            )
        }
        "d" => format!(
            r"\left{}{}\right{}",
            delimiter(prop("begChr").unwrap_or("(")),
            parts("e").join(&symbol(prop("sepChr").unwrap_or("|"))),
            delimiter(prop("endChr").unwrap_or(")"))
        ),
        "m" => format!(
            r"\begin{{matrix}}{}\end{{matrix}}",
            parts("mr").join(r" \\ ")
        ),
        "mr" => parts("e").join(" & "),
        "eqArr" => format!(
            r"\begin{{aligned}}{}\end{{aligned}}",
            parts("e").join(r" \\ ")
        ),
        "bar" => format!(
            "\\{}{{{}}}",
            if prop("pos") == Some("bot") {
                "underline"
            } else {
                "overline"
            },
            part("e")
        ),
        "acc" => {
            let mark = match prop("chr").unwrap_or("̂") {
                "→" | "⃗" => "vec",
                "↔" | "⃡" => "overleftrightarrow",
                "̅" | "¯" => "overline",
                "˙" | "̇" => "dot",
                "¨" | "̈" => "ddot",
                "~" | "̃" => "tilde",
                "̌" => "check",
                "̆" => "breve",
                "̀" => "grave",
                "́" => "acute",
                _ => "hat",
            };
            format!("\\{}{{{}}}", mark, part("e"))
        }
        "groupChr" => format!(
            "\\{}{{{}}}",
            if prop("pos") == Some("top") {
                "overbrace"
            } else {
                "underbrace"
            },
            part("e")
        ),
        "limLow" | "limUpp" => format!(
            "\\{}{{{}}}{{{}}}",
            if tag == "limLow" {
                "underset"
            } else {
                "overset"
            },
            part("lim"),
            part("e")
        ),
        "func" => format!(r"\operatorname{{{}}}{{{}}}", part("fName"), part("e")),
        "phant" => {
            if prop("show") == Some("0") {
                format!(r"\phantom{{{}}}", part("e"))
            } else {
                part("e")
            }
        }
        "borderBox" => format!(r"\boxed{{{}}}", part("e")),
        "box" => part("e"),
        _ => n.children().filter(|c| c.is_element()).map(tex).collect(),
    }
}
