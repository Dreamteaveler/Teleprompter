use flate2::{Compression, write::ZlibEncoder};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("web source directory") {
        let p = entry.unwrap().path();
        if p.is_dir() {
            collect(&p, files);
        } else if matches!(
            p.extension().and_then(|e| e.to_str()),
            Some("html" | "js" | "css" | "woff2" | "LICENSE" | "svg")
        ) {
            files.push(p);
        }
    }
}
fn main() {
    println!("cargo:rerun-if-changed=web");
    println!("cargo:rerun-if-changed=text.ico");
    println!("cargo:rerun-if-changed=LICENSE");
    println!("cargo:rerun-if-changed=NOTICE");
    if !Path::new("web/vendor/katex.min.js").is_file() {
        panic!("Run python -X utf8 tools/prepare.py once before building");
    }
    if env::var_os("CARGO_CFG_WINDOWS").is_some() {
        tauri_winres::WindowsResource::new()
            .set_icon("text.ico")
            .set("FileDescription", "提词器")
            .set("ProductName", "提词器")
            .set("OriginalFilename", "提词器.exe")
            .set("LegalCopyright", "GPL-3.0-or-later")
            .compile()
            .expect("Windows SDK resource compiler");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut files = vec![PathBuf::from("LICENSE"), PathBuf::from("NOTICE")];
    collect(Path::new("web"), &mut files);
    files.sort();
    let mut index =
        String::from("fn asset(name:&str)->Option<(&'static str,&'static [u8])>{match name{\n");
    for (i, p) in files.iter().enumerate() {
        let name = p
            .strip_prefix("web")
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/");
        let mime = match p.extension().and_then(|e| e.to_str()) {
            Some("css") => "text/css; charset=utf-8",
            Some("js") => "text/javascript; charset=utf-8",
            Some("html") => "text/html; charset=utf-8",
            Some("woff2") => "font/woff2",
            Some("svg") => "image/svg+xml",
            _ => "text/plain; charset=utf-8",
        };
        let mut data = ZlibEncoder::new(Vec::new(), Compression::best());
        data.write_all(&fs::read(p).unwrap()).unwrap();
        fs::write(out.join(format!("{i}.z")), data.finish().unwrap()).unwrap();
        index.push_str(&format!(
            "\"/{name}\"=>Some(({mime:?},include_bytes!(\"{i}.z\"))),\n"
        ));
    }
    index.push_str("_=>None}}\n");
    fs::write(out.join("assets.rs"), index).unwrap();
}
