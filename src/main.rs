#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
//! One native window at startup. A second WebView is created only for mirror output.
mod jobs;
use anyhow::{Context, Result};
use flate2::read::ZlibDecoder;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    env, fs,
    io::Read,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tao::{
    dpi::{LogicalSize, PhysicalPosition},
    event::{Event as TaoEvent, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    platform::windows::{EventLoopBuilderExtWindows, IconExtWindows, WindowBuilderExtWindows},
    window::{Fullscreen, Icon, Theme, Window, WindowBuilder},
};
use teleprompter::db::Store;
use wry::{
    DragDropEvent, NewWindowResponse, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, http::Response,
};

include!(concat!(env!("OUT_DIR"), "/assets.rs"));
#[derive(Deserialize)]
struct Request {
    #[serde(default)]
    id: u64,
    cmd: String,
    #[serde(default)]
    payload: Value,
}
enum Event {
    FromView(bool, Request),
    Deliver(Value),
    Stopped,
    Files(Vec<PathBuf>),
    FlushWindowDrop,
}
struct View {
    browser: WebView,
    window: Window,
}
impl View {
    fn send(&self, msg: &Value) {
        let _ = self
            .browser
            .evaluate_script(&format!("window.__in?.({msg})"));
    }
    fn full(&self, active: bool) {
        self.window.set_fullscreen(if active {
            Some(Fullscreen::Borderless(self.window.current_monitor()))
        } else {
            None
        });
    }
    fn show(&self) {
        self.window.set_visible(true);
        let _ = self.browser.focus();
    }
}
fn create_view(
    target: &EventLoopWindowTarget<Event>,
    proxy: EventLoopProxy<Event>,
    context: &mut WebContext,
    main: Option<&View>,
) -> Result<View> {
    let mirror = main.is_some();
    let (w, h) = if mirror { (840, 500) } else { (1260, 804) };
    let mut builder = WindowBuilder::new()
        .with_visible(false)
        .with_title(if mirror {
            "提词器 · 镜像输出"
        } else {
            "提词器"
        })
        .with_inner_size(LogicalSize::new(w, h))
        .with_min_inner_size(if mirror {
            LogicalSize::new(320, 200)
        } else {
            LogicalSize::new(840, 560)
        })
        // Tao initializes OLE here, before Wry registers the WebView2 child
        // targets. CoInitializeEx alone is not sufficient for RegisterDragDrop.
        .with_drag_and_drop(!mirror)
        .with_window_icon(Icon::from_resource(32512, None).ok())
        .with_taskbar_icon(Icon::from_resource(32512, None).ok());
    let monitor = if let Some(view) = main {
        let current = view.window.current_monitor();
        target
            .available_monitors()
            .find(|m| Some(m) != current.as_ref())
            .or(current)
    } else {
        target.primary_monitor()
    };
    if let Some(m) = monitor {
        let dpr = m.scale_factor();
        let size = m.size();
        let pos = m.position();
        let width = w.min(((size.width as f64 / dpr) - 40.).max(840.) as i32);
        let height = h.min(((size.height as f64 / dpr) - 90.).max(560.) as i32);
        let x = ((size.width as f64 - width as f64 * dpr) * 0.5).max(0.) as i32;
        let y = ((size.height as f64 - height as f64 * dpr) * 0.42).max(0.) as i32;
        builder = builder
            .with_inner_size(LogicalSize::new(width, height))
            .with_position(PhysicalPosition::new(pos.x + x, pos.y + y));
    }
    let window = builder.build(target)?;
    let file_proxy = proxy.clone();
    let url = if mirror {
        "prompt://localhost/mirror.html"
    } else {
        "prompt://localhost/index.html"
    };
    let mut web=WebViewBuilder::new_with_web_context(context)
        .with_url(url)
        .with_https_scheme(true)
        .with_background_color(if mirror{(0,0,0,255)}else{(13,13,13,255)})
        .with_hotkeys_zoom(false)
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_devtools(false)
        .with_general_autofill_enabled(false)
        .with_new_window_req_handler(|_,_|NewWindowResponse::Deny)
        .with_navigation_handler(move|link|link==url || link==url.replace("prompt://","https://prompt."))
        .with_custom_protocol("prompt".into(),|_,req|{
            let mut bytes=Vec::new();
            let (mime,status)=if let Some((mime,data))=asset(req.uri().path()) {
                if ZlibDecoder::new(data).read_to_end(&mut bytes).is_ok(){(mime,200)}else{("text/plain",500)}
            }else{("text/plain",404)};
            Response::builder().status(status)
                .header("Content-Type",mime)
                .header("Cache-Control","no-store")
                .header("X-Content-Type-Options","nosniff")
                .header("Content-Security-Policy","default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src data: 'self'; font-src 'self'; connect-src 'self'; base-uri 'none'; object-src 'none'; form-action 'none'; frame-ancestors 'none'")
                .body(bytes.into()).unwrap()
        })
        .with_ipc_handler(move|raw|{
            if let Ok(req)=serde_json::from_str::<Request>(raw.body()){
                let _=proxy.send_event(Event::FromView(mirror,req));
            }
        });
    if !mirror {
        web = web.with_drag_drop_handler(move |e| {
            if let DragDropEvent::Drop { paths, .. } = e {
                let _ = file_proxy.send_event(Event::Files(paths));
            }
            true
        });
    }
    let browser = web
        .build(&window)
        .context("无法初始化系统 WebView2。请确认已安装 Microsoft Edge WebView2 运行时")?;
    Ok(View { browser, window })
}
fn run() -> Result<()> {
    let exe = env::current_exe()?;
    let dir = exe.parent().context("未找到程序目录")?.join("data");
    fs::create_dir_all(&dir).context("请把提词器放在可写的目录中")?;
    let instance = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("library.lock"))
        .context("不能写入 data 目录。请把程序放在可写的目录中")?;
    match instance.try_lock() {
        Ok(()) => {}
        Err(fs::TryLockError::WouldBlock) => {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Info)
                .set_title("提词器已打开")
                .set_description(
                    "这份稿库正在使用中。请切回已打开的窗口，或先在另一台电脑上退出提词器。",
                )
                .show();
            return Ok(());
        }
        Err(fs::TryLockError::Error(error)) => {
            return Err(error).context("无法锁定稿库，请检查文件夹权限或网络连接");
        }
    }
    let store = Store::open(&dir.join("library.sqlite3"))?;
    let cache = env::var_os("TELEPROMPTER_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(
                env::var_os("LOCALAPPDATA").unwrap_or_else(|| dir.clone().into_os_string()),
            )
            .join("Teleprompter/WebView")
        });
    // Offer a neighboring old library in the native picker. Opening or
    // changing that library still requires the user's explicit file choice.
    let old_dir = if dir.join("teleprompter.db").is_file() {
        Some(dir.clone())
    } else {
        exe.parent()
            .and_then(|p| p.parent())
            .filter(|p| p.ends_with("dist"))
            .and_then(|p| p.parent())
            .filter(|p| p.join("Cargo.toml").is_file() && p.join("main.py").is_file())
            .map(|p| p.join("data"))
            .filter(|p| p.join("teleprompter.db").is_file())
    };
    let mut context = WebContext::new(Some(cache));
    let events = EventLoopBuilder::<Event>::with_user_event()
        .with_theme(Some(Theme::Dark))
        .build();
    let proxy = events.create_proxy();
    let cancel = Arc::new(AtomicBool::new(false));
    let worker = jobs::start(store, proxy.clone(), cancel.clone());
    let main = create_view(&events, proxy.clone(), &mut context, None)?;
    let mut second: Option<View> = None;
    let mut dropped = Vec::new();
    let mut window_drop = Vec::new();
    let mut started = false;
    let mut responsive = false;
    let mut stopping = false;
    let mut mirror_full = false;
    let mut mirror_time = None::<Instant>;
    let deadline = Instant::now() + Duration::from_secs(12);
    events.run(move|event,target,control|{
        let _keep_alive=&instance;
        *control=if !started{ControlFlow::WaitUntil(deadline)}else if let Some(due)=mirror_time{ControlFlow::WaitUntil(due)}else{ControlFlow::Wait};
        if !started && Instant::now()>=deadline{
            started=true;
            main.show();
            main.window.set_title("提词器 · 界面未能正常加载，请检查 WebView2");
            *control=ControlFlow::Wait;
        }
        if mirror_time.is_some_and(|due|Instant::now()>=due){
            second=None;
            mirror_time=None;
            main.send(&json!({"type":"mirrorClosed","error":"镜像初始化超时，请检查运行环境"}));
        }
        let shutdown = || {
            cancel.store(true,Ordering::Relaxed);
            if worker.send(None).is_err(){ControlFlow::Exit}else{ControlFlow::Wait}
        };
        if stopping {
            *control=if matches!(event,TaoEvent::UserEvent(Event::Stopped)){ControlFlow::Exit}else{ControlFlow::Wait};
            return;
        }
        match event{
            TaoEvent::WindowEvent{event:WindowEvent::Resized(_),window_id,..}=>{
                if window_id==main.window.id() && started {
                    main.send(&json!({"type":"fullscreenChanged","target":"main","on":main.window.fullscreen().is_some()}));
                }else if let Some(s)=&second && s.window.id()==window_id && mirror_time.is_none(){
                    main.send(&json!({"type":"fullscreenChanged","target":"mirror","on":s.window.fullscreen().is_some()}));
                }
            }
            TaoEvent::WindowEvent{event:WindowEvent::CloseRequested,window_id,..}=>{
                if window_id==main.window.id(){
                    if !responsive { stopping=true;*control=shutdown(); }
                    else{main.send(&json!({"type":"close"}));}
                }else if second.as_ref().is_some_and(|s|s.window.id()==window_id){
                    second=None; mirror_time=None;
                    main.send(&json!({"type":"mirrorClosed"}));
                }
            }
            // OLE selects one target. Wry reports a batch on the WebView,
            // while Tao reports one event per path on the native window.
            TaoEvent::WindowEvent{event:WindowEvent::DroppedFile(path),window_id,..}
                if window_id==main.window.id()=>{
                window_drop.push(path);
                if window_drop.len()==1 {
                    let _=proxy.send_event(Event::FlushWindowDrop);
                }
            }
            TaoEvent::UserEvent(source @ (Event::Files(_) | Event::FlushWindowDrop))=>{
                let paths=if let Event::Files(paths)=source {paths}else{std::mem::take(&mut window_drop)};
                if paths.is_empty(){return;}
                let count=paths.len();
                dropped=paths;
                main.send(&json!({"type":"dropped","count":count}));
            }
            TaoEvent::UserEvent(Event::Deliver(message))=>main.send(&message),
            TaoEvent::UserEvent(Event::FromView(true,req))=>{
                if let Some(view)=&second{
                    match req.cmd.as_str(){
                        "mirrorReady"=>main.send(&json!({"type":"mirrorReady"})),
                        "mirrorPainted"=>{
                            if mirror_time.take().is_some(){
                                if mirror_full{view.full(true);}
                                view.show();
                                if main.window.current_monitor() != view.window.current_monitor(){
                                    main.window.set_focus();
                                    let _=main.browser.focus();
                                }
                            }
                        }
                        "remote"=>main.send(&json!({"type":"remote","data":req.payload})),
                        _=>{}
                    }
                }
            }
            TaoEvent::UserEvent(Event::FromView(false,req))=>{
                match req.cmd.as_str(){
                    "ready"|"failed"=>{
                        started=true;
                        responsive=req.cmd=="ready";
                        main.window.set_title("提词器");
                        main.show();
                        *control=ControlFlow::Wait;
                    }
                    "quit"=>{stopping=true;*control=shutdown();}
                    "focusMain"=>{main.window.set_focus();let _=main.browser.focus();}
                    "fullscreen"=>{
                        let on=req.payload["on"].as_bool().unwrap_or(false);
                        if req.payload["target"]=="mirror"{
                            mirror_full=on;
                            if let Some(s)=&second{s.full(on);}
                        }else{main.full(on);}
                    }
                    "mirrorOpen"=>{
                        mirror_full=req.payload["full"].as_bool().unwrap_or(false);
                        if second.is_none(){
                            match create_view(target,proxy.clone(),&mut context,Some(&main)){
                                Ok(view)=>{
                                    second=Some(view);
                                    let due=Instant::now()+Duration::from_secs(16);
                                    mirror_time=Some(due);*control=ControlFlow::WaitUntil(due);
                                }
                                Err(err)=>main.send(&json!({"type":"mirrorClosed","error":format!("{err:#}")}))
                            }
                        }else{main.send(&json!({"type":"mirrorReady"}));}
                    }
                    "mirrorClose"=>{second=None;mirror_time=None;}
                    "mirrorSend"=>{if let Some(s)=&second{s.send(&req.payload);}}
                    "cancel"=>cancel.store(true,Ordering::Relaxed),
                    "info"=>main.send(&json!({"id":req.id,"value":{
                        "legacy":old_dir.is_some(),
                        "db":dir.join("library.sqlite3"),
                        "screens":target.available_monitors().count(),
                        "version":env!("CARGO_PKG_VERSION")
                    }})),
                    cmd=>{
                        if matches!(cmd,"importLegacy"|"importFiles"|"importFolder"|"dropImport"){cancel.store(false,Ordering::Relaxed);}
                        let paths=if matches!(cmd,"dropImport"|"droppedImage"){std::mem::take(&mut dropped)}else{vec![]};
                        let picker=jobs::needs_dialog(cmd).then(||{
                            let dialog=rfd::FileDialog::new().set_parent(&main.window);
                            if cmd=="importLegacy" && let Some(path)=&old_dir {
                                dialog.set_directory(path).set_file_name("teleprompter.db")
                            } else {dialog}
                        });
                        let id=req.id;
                        if worker.send(Some(jobs::Job{req,picker,dropped:paths})).is_err(){
                            main.send(&json!({"id":id,"error":"稿库服务已停止，请关闭后重新打开"}));
                        }
                    }
                }
            }
            _=>{}
        }
    })
}
fn main() {
    if let Err(error) = run() {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("提词器未能打开")
            .set_description(format!("{error:#}"))
            .show();
    }
}
