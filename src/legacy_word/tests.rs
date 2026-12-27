//! A self-contained compound file fixture. This exercises actual FIB, CLX,
//! mini/regular stream selection and FKP decoding without Office or downloads.
use super::*;
use std::sync::atomic::AtomicBool;

const END: u32 = 0xffff_fffe;
const NONE: u32 = 0xffff_ffff;

fn put16(b: &mut [u8], i: usize, v: u16) {
    b[i..i + 2].copy_from_slice(&v.to_le_bytes());
}
fn put32(b: &mut [u8], i: usize, v: u32) {
    b[i..i + 4].copy_from_slice(&v.to_le_bytes());
}
fn directory(b: &mut [u8], name: &str, kind: u8, right: u32, child: u32, id: u32, size: u32) {
    for (i, c) in name.encode_utf16().enumerate() {
        put16(b, i * 2, c);
    }
    put16(b, 64, (name.len() * 2 + 2) as u16);
    b[66] = kind;
    b[67] = 1;
    for (at, n) in [(68, NONE), (72, right), (76, child), (116, id), (120, size)] {
        put32(b, at, n);
    }
}

fn compound(width: usize) -> Vec<u8> {
    let sectors = 4096 / width;
    let mut bytes = vec![0u8; 3 * width + 8192];
    bytes[..8].copy_from_slice(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1");
    put16(&mut bytes, 24, 0x3e);
    put16(&mut bytes, 26, if width == 512 { 3 } else { 4 });
    put16(&mut bytes, 28, 0xfffe);
    put16(&mut bytes, 30, width.trailing_zeros() as u16);
    put16(&mut bytes, 32, 6);
    for (at, n) in [
        (40, u32::from(width == 4096)),
        (44, 1),
        (48, 1),
        (56, 4096),
        (60, END),
        (68, END),
    ] {
        put32(&mut bytes, at, n);
    }
    bytes[80..512].fill(0xff);
    let fat = &mut bytes[width..width * 2];
    fat.fill(0xff);
    put32(fat, 0, 0xffff_fffd);
    put32(fat, 4, END);
    for i in 0..2 * sectors {
        put32(
            fat,
            (i + 2) * 4,
            if (i + 1) % sectors == 0 {
                END
            } else {
                (i + 3) as u32
            },
        );
    }
    let dir = &mut bytes[width * 2..width * 3];
    directory(dir, "Root Entry", 5, NONE, 1, END, 0);
    directory(&mut dir[128..], "WordDocument", 2, 2, NONE, 2, 4096);
    directory(
        &mut dir[256..],
        "0Table",
        2,
        NONE,
        NONE,
        (2 + sectors) as u32,
        4096,
    );
    let (word, table) = bytes[width * 3..].split_at_mut(4096);
    put16(word, 0, 0xa5ec);
    put16(word, 2, 0xc1);
    put16(word, 32, 14);
    put16(word, 62, 22);
    put16(word, 152, 93);
    // Physical order differs from the logical order. Text after ccpText
    // is another story and must never appear as part of the manuscript.
    let head = b"\x93Hi\x94 \x13 HYPERLINK hidden \x14link\x15 <&> ";
    let tail = "中文🦀\u{b}二行\r后续脚注";
    word[1800..1800 + head.len()].copy_from_slice(head);
    for (i, u) in tail.encode_utf16().enumerate() {
        put16(word, 1100 + i * 2, u);
    }
    put32(
        word,
        76,
        (head.len() + tail.encode_utf16().count() - 4) as u32,
    );
    put32(word, 154 + 33 * 8 + 4, 33);
    table[0] = 2;
    put32(table, 1, 28);
    put32(table, 9, head.len() as u32);
    put32(table, 13, (head.len() + tail.encode_utf16().count()) as u32);
    put32(table, 19, 0x4000_0000 | 3600);
    put32(table, 27, 1100);
    // Character properties for just the two Chinese characters.
    put32(word, 154 + 12 * 8, 64);
    put32(word, 154 + 12 * 8 + 4, 12);
    put32(table, 64, 1100);
    put32(table, 68, 1104);
    put32(table, 72, 5);
    let page = &mut word[5 * 512..6 * 512];
    put32(page, 0, 1100);
    put32(page, 4, 1104);
    page[8] = 250;
    page[511] = 1;
    page[500..504].copy_from_slice(&[3, 0x35, 0x08, 1]);
    bytes
}
fn html(data: &[u8]) -> Result<String> {
    parse(data, &AtomicBool::new(false)).map(|d| d.html)
}

#[test]
fn pieces_preserve_order_formatting_and_only_visible_text() {
    for width in [512, 4096] {
        let data = compound(width);
        assert_eq!(
            html(&data).unwrap(),
            "<p>“Hi” link &lt;&amp;&gt; <strong>中文</strong>🦀<br>二行</p>\n"
        );
    }
}

#[test]
fn hidden_or_deleted_runs_and_field_instructions_are_not_read_out() {
    for op in [0x3c, 0x00] {
        let mut data = compound(512);
        data[3 * 512 + 5 * 512 + 501] = op;
        let text = html(&data).unwrap();
        assert!(!text.contains("中文") && !text.contains("hidden"));
        assert!(text.contains("link") && text.contains("🦀"));
    }
}

#[test]
fn split_surrogate_pair_keeps_the_scalar() {
    let mut data = compound(512);
    let (word, table) = data[3 * 512..].split_at_mut(4096);
    put32(table, 68, 1106);
    put32(word, 5 * 512 + 4, 1106);
    let text = html(&data).unwrap();
    assert!(text.contains("中文🦀</strong>") && !text.contains('\u{fffd}'));
}

#[test]
fn invalid_or_cancelled_files_do_not_produce_a_manuscript() {
    let raw = compound(512);
    assert!(parse(&raw, &AtomicBool::new(true)).is_err());
    for len in [0, 8, 500, 512, 1023, 2200, raw.len() - 1] {
        assert!(html(&raw[..len]).is_err());
    }
    let mut encrypted = raw.clone();
    put16(&mut encrypted, 3 * 512 + 10, 0x100);
    assert!(html(&encrypted).unwrap_err().to_string().contains("密码"));
    for (offset, value) in [
        (512 + 8, 2),                   // FAT loop
        (2 * 512 + 128 + 72, 1),        // directory loop
        (3 * 512 + 76, u32::MAX),       // ccpText
        (3 * 512 + 4096 + 9, 0),        // non-increasing character positions
        (3 * 512 + 4096 + 27, 999_999), // invalid piece offset
        (3 * 512 + 4096 + 72, 1000),    // FKP outside the stream
    ] {
        let mut data = raw.clone();
        put32(&mut data, offset, value);
        assert!(html(&data).is_err(), "offset {offset}");
    }
}

#[test]
fn unsupported_embedded_object_is_visible_without_running_external_code() {
    let mut data = compound(512);
    put16(&mut data, 3 * 512 + 1100, 1);
    let h = html(&data).unwrap();
    assert!(h.contains("未能导入，请检查原稿") && h.contains("文"));
    assert!(!h.contains("HYPERLINK"));
}

#[test]
fn old_word_chinese_body_uses_declared_language() {
    let mut data = compound(512);
    let word = &mut data[3 * 512..];
    let (data, _, _) = encoding_rs::GB18030.encode("旧稿测试。\r");
    put16(word, 0, 0xa5dc);
    put16(word, 2, 0x65);
    put16(word, 6, 0x804);
    put32(word, 24, 768);
    put32(word, 28, 768 + data.len() as u32);
    put32(word, 52, data.len() as u32);
    word[768..768 + data.len()].copy_from_slice(&data);
    assert_eq!(
        old_text(word, 0, &AtomicBool::new(false)).unwrap().html,
        "<p>旧稿测试。</p>\n"
    );
    assert!(old_text(word, 4, &AtomicBool::new(false)).is_err());
}

#[test]
fn symbol_slots_are_mapped_only_when_the_word_font_table_matches() {
    let mut data = compound(512);
    let (word, table) = data[3 * 512..].split_at_mut(4096);
    put32(word, 154 + 15 * 8, 128);
    put32(word, 154 + 15 * 8 + 4, 58);
    put16(table, 128, 1);
    table[132] = 53;
    for (i, u) in "Symbol".encode_utf16().enumerate() {
        put16(table, 172 + i * 2, u);
    }
    let page = 5 * 512;
    word[page + 500..page + 507].copy_from_slice(&[6, 9, 0x6a, 0, 0, 0x61, 0xf0]);
    put16(word, 1100, b'(' as u16);
    assert!(html(&data).unwrap().contains("α文"));
    let word = &mut data[3 * 512..];
    word[page + 500..page + 505].copy_from_slice(&[4, 0x4f, 0x4a, 0, 0]);
    put16(word, 1100, b'p' as u16);
    put16(word, 1102, 0xf0a3);
    let h = html(&data).unwrap();
    assert!(h.contains("π≤🦀") && h.contains("Hi") && !h.contains("Ηι"));
}
