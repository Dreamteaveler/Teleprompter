//! Legacy binary Word files are converted by a private desktop Word instance.
//! Only a disposable copy ever reaches Word. The regular DOCX reader owns all
//! rendering and the caller still uses the original path for title and dedup.
use crate::import::ParsedDocument;
use anyhow::{Context, Result, anyhow, bail, ensure};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::System::{
        Com::{
            CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateGuid, CoCreateInstance,
            CoInitializeEx, CoUninitialize, DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET,
            DISPATCH_PROPERTYPUT, DISPPARAMS, IDispatch, STGM_READ, STGM_SHARE_EXCLUSIVE,
            StructuredStorage::StgOpenStorage,
        },
        Ole::DISPID_PROPERTYPUT,
        Variant::VARIANT,
    },
    core::{BSTR, GUID, HSTRING, PCWSTR, w},
};

const WORD: GUID = GUID::from_u128(0x000209ff_0000_0000_c000_000000000046);
const TIMEOUT: Duration = Duration::from_secs(60);

// A modal Office error must not trap the import queue or lock the library.
// Only the STA thread owns Word, the converted file and its cleanup. A late
// result cannot write anything to SQLite once the receiver has gone away.
static WORD_SERVER: Mutex<()> = Mutex::new(());

pub(crate) fn read(path: &Path, cancel: &AtomicBool) -> Result<ParsedDocument> {
    // Reject renamed text and ZIP files before copying anything or starting Word.
    let mut magic = [0u8; 8];
    let mut source = fs::File::open(path).context("无法读取旧版 DOC")?;
    ensure!(
        source.read_exact(&mut magic).is_ok() && magic == *b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1",
        "不是有效的旧版 Word DOC，请检查文件格式或用 Word 另存为 DOCX"
    );
    drop(source);
    let (send, receive) = mpsc::sync_channel(1);
    let path = path.to_path_buf();
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = stop.clone();
    thread::Builder::new()
        .name("Word DOC".into())
        .spawn(move || {
            let result = convert(&path, &worker_stop);
            let _ = send.send(result);
        })?;
    let start = Instant::now();
    loop {
        match receive.recv_timeout(Duration::from_millis(80)) {
            Ok(result) => return result,
            Err(RecvTimeoutError::Disconnected) => bail!("Word 转换异常结束"),
            Err(RecvTimeoutError::Timeout) => {}
        }
        // Ask Word to finish its current call, then close the private instance
        // and remove the copy before the jobs thread acknowledges cancellation.
        // Otherwise an immediate app exit could strand both resources.
        if cancel.load(Ordering::Relaxed) {
            stop.store(true, Ordering::Relaxed);
        }
        if start.elapsed() >= TIMEOUT {
            stop.store(true, Ordering::Relaxed);
            bail!("Word 转换超时，请检查文件能否打开，或另存为 DOCX 再导入");
        }
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // This guard lives on the same thread as the successful CoInitializeEx.
        unsafe { CoUninitialize() };
    }
}
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn convert(path: &Path, stop: &AtomicBool) -> Result<ParsedDocument> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let _sta = Apartment;
    let dir = env::temp_dir().join(format!("tp-word-{:?}", unsafe { CoCreateGuid()? }));
    fs::create_dir(&dir).context("无法创建 Word 转换目录")?;
    let work = Scratch(dir);
    let input = work.0.join("input.doc");
    let output = work.0.join("output.docx");
    fs::copy(path, &input).context("无法建立旧版 DOC 的临时副本")?;
    let mut permissions = fs::metadata(&input)?.permissions();
    if permissions.readonly() {
        // Keep Windows copy semantics (including any zone identifier). Only
        // clear the read-only bit of our private copy so it can be removed.
        #[expect(
            clippy::permissions_set_readonly_false,
            reason = "Windows-only scratch copy"
        )]
        permissions.set_readonly(false);
        fs::set_permissions(&input, permissions)?;
    }
    validate(&input)?;
    let had_cells = {
        let _exclusive = WORD_SERVER
            .try_lock()
            .map_err(|_| anyhow!("上一次 Word 转换尚未退出，请稍后再试"))?;
        ensure!(!stop.load(Ordering::Relaxed), "已停止导入");
        save_docx(&input, &output, stop)?
    };
    ensure!(!stop.load(Ordering::Relaxed), "已停止导入");
    let html = crate::word::read_docx(&output).context("无法读取 Word 转换后的 DOCX")?;
    Ok(ParsedDocument {
        flattened_table: had_cells && !html.contains("<table>"),
        html,
    })
}

fn validate(input: &Path) -> Result<()> {
    let name = HSTRING::from(input.as_os_str());
    let mode = STGM_READ | STGM_SHARE_EXCLUSIVE;
    // Require a WordDocument stream, not just a compound file or .doc suffix.
    let file = unsafe { StgOpenStorage(&name, None, mode, None, 0) }
        .map_err(|_| anyhow!("无法读取旧版 DOC 的文件结构，请检查文件是否损坏"))?;
    let data = unsafe { file.OpenStream(w!("WordDocument"), None, mode, 0) }
        .map_err(|_| anyhow!("没有可读取的 Word 正文，请检查格式或文档密码"))?;
    let mut fib = [0u8; 12];
    let mut read = 0;
    unsafe {
        data.Read(fib.as_mut_ptr().cast(), fib.len() as u32, Some(&mut read))
            .ok()?
    };
    ensure!(
        read == 12 && fib.starts_with(&[0xec, 0xa5]),
        "Word 文件头无效"
    );
    ensure!(fib[11] & 1 == 0, "请先用 Word 解除文档密码");
    Ok(())
}

// Minimal late binding, keeping the program independent of a particular Word
// type library. Arguments are supplied in VBA order, reversed for IDispatch.
struct Object(IDispatch);
impl Object {
    fn invoke(&self, name: PCWSTR, flags: DISPATCH_FLAGS, args: &mut [VARIANT]) -> Result<VARIANT> {
        let mut id = 0;
        let mut put = DISPID_PROPERTYPUT;
        let mut params = DISPPARAMS::default();
        if !args.is_empty() {
            args.reverse();
            params.rgvarg = args.as_mut_ptr();
            params.cArgs = args.len() as u32;
        }
        if flags == DISPATCH_PROPERTYPUT {
            params.rgdispidNamedArgs = &mut put;
            params.cNamedArgs = 1;
        }
        let mut value = VARIANT::default();
        // All strings, variants and named-argument storage live through Invoke.
        unsafe {
            self.0
                .GetIDsOfNames(&GUID::zeroed(), &name, 1, 0, &mut id)?;
            self.0.Invoke(
                id,
                &GUID::zeroed(),
                0,
                flags,
                &params,
                Some(&mut value),
                None,
                None,
            )?;
        }
        Ok(value)
    }
    fn get(&self, name: PCWSTR) -> Result<VARIANT> {
        self.invoke(name, DISPATCH_PROPERTYGET, &mut [])
    }
    fn object(&self, name: PCWSTR) -> Result<Self> {
        Ok(Self(IDispatch::try_from(&self.get(name)?)?))
    }
    fn put(&self, name: PCWSTR, value: impl Into<VARIANT>) -> Result<()> {
        self.invoke(name, DISPATCH_PROPERTYPUT, &mut [value.into()])?;
        Ok(())
    }
    fn call(&self, name: PCWSTR, args: &mut [VARIANT]) -> Result<VARIANT> {
        self.invoke(name, DISPATCH_METHOD, args)
    }
}

fn save_docx(input: &Path, output: &Path, stop: &AtomicBool) -> Result<bool> {
    // Word.Application is a single-use COM server. Never bind to an active instance.
    let word = Object(
        unsafe { CoCreateInstance(&WORD, None, CLSCTX_LOCAL_SERVER) }
            .context("旧版 DOC 需要本机可用的桌面版 Microsoft Word，也可先另存为 DOCX")?,
    );
    let docs = word.object(w!("Documents"))?;
    let private = || -> Result<bool> {
        Ok(!bool::try_from(&word.get(w!("Visible"))?)?
            && i32::try_from(&docs.get(w!("Count"))?)? == 0)
    };
    ensure!(private()?, "无法创建独立的 Word 转换窗口，请稍后重试");
    let result = (|| {
        let options = word.object(w!("Options"))?;
        let links = options.get(w!("UpdateLinksAtOpen"))?;
        let security = word.get(w!("AutomationSecurity"))?;
        let alerts = word.get(w!("DisplayAlerts"))?;
        let result = (|| {
            word.put(w!("DisplayAlerts"), 0)?;
            word.put(w!("AutomationSecurity"), 3)?; // msoAutomationSecurityForceDisable
            options.put(w!("UpdateLinksAtOpen"), false)?;
            ensure!(!stop.load(Ordering::Relaxed), "已停止导入");
            open_and_save(&docs, input, output, stop)
        })();
        let _ = options.put(w!("UpdateLinksAtOpen"), links);
        let _ = word.put(w!("AutomationSecurity"), security);
        let _ = word.put(w!("DisplayAlerts"), alerts);
        result
    })();
    if private().unwrap_or(false) {
        let _ = word.call(w!("Quit"), &mut [0.into()]);
    }
    result
}

fn open_and_save(docs: &Object, input: &Path, output: &Path, stop: &AtomicBool) -> Result<bool> {
    // No conversion prompt, read-only, no recent file, no password prompt,
    // wdOpenFormatDocument, hidden. Never pass the actual source path.
    let input = input.to_str().context("Word 无法识别临时目录路径")?;
    let opened = docs
        .call(
            w!("Open"),
            &mut [
                input.into(),
                false.into(),
                true.into(),
                false.into(),
                "".into(),
                "".into(),
                false.into(),
                "".into(),
                "".into(),
                1.into(),
                0.into(),
                false.into(),
            ],
        )
        .context("Word 无法打开此 DOC，请检查文档权限、密码和格式")?;
    let doc = Object(IDispatch::try_from(&opened)?);
    let saved = (|| {
        ensure!(!stop.load(Ordering::Relaxed), "已停止导入");
        // Word may flatten a legacy table even before SaveAs2. In that case
        // the source Range still carries end-of-cell pairs (CR, BEL).
        let had_cells = doc
            .object(w!("Content"))
            .and_then(|content| content.get(w!("Text")))
            .ok()
            .and_then(|value| BSTR::try_from(&value).ok())
            .is_some_and(|text| text.windows(2).any(|pair| pair == [13, 7]));
        // wdFormatXMLDocument = 12. Do not add the scratch file to recent files.
        let output = output.to_str().context("Word 无法识别临时目录路径")?;
        doc.call(
            w!("SaveAs2"),
            &mut [
                output.into(),
                12.into(),
                false.into(),
                "".into(),
                false.into(),
            ],
        )
        .context("Word 未能生成 DOCX，请先用 Word 另存为 DOCX")?;
        Ok(had_cells)
    })();
    let closed = doc.call(w!("Close"), &mut [0.into()]);
    let had_cells = saved?;
    closed?;
    Ok(had_cells)
}
