import {call,send,on} from './bridge.js';
import {createLibrary} from './library.js';
import {createEditor} from './editor.js';
import {createPlayer,preferences} from './player.js';
import {shortcutDialog} from './help.js';
import {button,el,dialog,confirmDialog,promptDialog,modal,toast,report,guard} from './ui.js';
import {makeExport} from './rich.js';

export async function start(){
  const [info,settings]=await Promise.all([call('info'),call('settings')]);
  const prefs=preferences(settings);
  const roots=Object.fromEntries(['library','editor','player'].map(n=>[n,document.getElementById(n)]));
  let screen='library', navigating=false, importing=false, pendingPrefs=null, closing=false;
  const storePrefs=()=>{
    clearTimeout(pendingPrefs);pendingPrefs=null;
    return call('setSettings',prefs);
  };
  const savePrefs=()=>{clearTimeout(pendingPrefs);pendingPrefs=setTimeout(()=>storePrefs().catch(report),450);};
  const shortcuts=guard(async()=>{
    if(screen==='player')player.pause();
    const next=await shortcutDialog(screen,prefs.keys);
    if(next){
      prefs.keys=next;
      await storePrefs();
      if(screen==='player')player.refreshUI();
      toast('快捷键设置已保存','success');
    }
  });
  function switchTo(name){
    screen=name;
    for(const [id,node] of Object.entries(roots))node.hidden=id!==name;
    document.activeElement?.blur();
  }
  async function home(){
    switchTo('library');
    editor.clear();
    await library.refresh();
  }
  async function openEditor(data,returning=false){
    await editor.open(data,returning);
  }
  async function openPlayer(data){
    const previous=screen;
    // Opening an untitled or title-only draft should lead to an editable
    // cursor, not a fullscreen view with nothing to read.
    if(previous==='library' && !data.words && !/<(?:img|table)\b|data-tex=/i.test(data.html||'')
      && !String(data.html||'').replace(/<[^>]*>|&nbsp;|[\s\u200b]/gu,'')){
      await openEditor(data);
      toast('这篇稿件还没有正文，请先输入内容。');
      return;
    }
    switchTo('player');
    try {
      await player.open(data);
      editor.clear();
    } catch (error) {
      if(previous==='editor')switchTo('editor');
      throw error;
    }
  }
  function navigate(fn){
    return guard(async(...args)=>{
      if(navigating||importing||modal.open)return;
      navigating=true;
      try{await fn(...args);}
      catch(err){
        if(screen!=='library')await home();
        throw err;
      }finally{navigating=false;}
    });
  }
  const exportDoc=guard(async id=>{
    const data=await call('get',{id});
    const label=el('label','field','文件格式');
    const type=el('select');
    type.append(new Option('离线网页 · 保留图文、表格与公式','html'),new Option('纯文本 · 保留公式源码','txt'));
    label.append(type);
    const format=await dialog({title:'导出稿件',body:label,ok:'选择位置',accept:()=>type.value});
    if(!format)return;
    const content=await makeExport(data,format);
    const file=await call('export',{title:data.title,format,content});
    if(file)toast('已导出至 '+file,'success');
  });
  const backup=guard(async()=>{
    const file=await call('backup');
    if(file)toast('稿库已备份至 '+file,'success');
  });
  const about=guard(async()=>{
    const body=el('div','about-pane');
    body.append(el('p','dialog-copy','本机稿库位于'),el('code','data-location',info.db),
      el('p','dialog-copy','退出后，将程序和旁边的 data 文件夹一起复制到可写目录，即可带走稿件与设置。迁入旧版数据请选择原 data 文件夹中的 teleprompter.db。'),
      el('p','form-help','GPL-3.0-or-later · 本地运行 · 使用系统 WebView2、SQLite、KaTeX 和 DOMPurify。'));
    const more=button('查看许可说明','border');
    const text=el('pre','credits');text.hidden=true;
    more.onclick=guard(async()=>{
      if(!text.textContent){
        const docs=['NOTICE','LICENSE','vendor/katex.LICENSE','vendor/dompurify.LICENSE'];
        const licenses=await Promise.all(docs.map(path=>fetch(path).then(r=>r.text())));
        text.textContent=licenses.join('\n\n');
      }
      text.hidden=!text.hidden;
    });
    body.append(more,text);
    await dialog({title:'提词器 '+info.version,body,wide:true,ok:'关闭',cancel:''});
  });
  async function runImport(cmd,folderId){
    if(importing||navigating||modal.open||screen!=='library')return;
    importing=true;
    let close,closed;
    const wrap=el('div','progress-pane'),line=el('p','dialog-copy','正在准备导入…');
    const count=el('div','form-help'),meter=el('progress');
    const stop=button('停止导入','border');
    wrap.append(line,meter,count);
    function openBox(){
      if(close)return;
      closed=dialog({title:cmd==='importLegacy'?'迁入稿库':'导入稿件',body:wrap,ok:'',cancel:'',lock:true,
        setup:({footer,end})=>{close=end;footer.append(stop);}});
    }
    stop.onclick=()=>{send('cancel');stop.disabled=true;stop.textContent='正在停止…';};
    const off=on('importProgress',({data})=>{
      openBox();
      line.textContent=data.name;
      if(data.total){
        meter.max=data.total;meter.value=data.done;
        count.textContent='已处理 '+data.done+' / '+data.total;
      }else{
        meter.removeAttribute('value');count.textContent='可随时停止';
      }
    });
    let result;
    const timer=setTimeout(openBox,550);
    try{result=await call(cmd,{folderId});}
    finally{
      clearTimeout(timer);off();close?.(null);await closed;importing=false;
    }
    if(!result)return;
    const {added,skipped,errors=[],warnings=[],cancelled}=result;
    await library.showImported(cmd==='importFolder'||cmd==='importLegacy'?null:folderId);
    const line1=(cancelled?'已停止，':'')+'导入 '+added+' 篇'+(skipped?'，已跳过 '+skipped+' 篇重复稿件':'');
    if(errors.length||warnings.length){
      const body=el('div');
      body.append(el('p','dialog-copy',line1+'，失败 '+errors.length+' 篇，需检查 '+warnings.length+' 篇'));
      const logs=el('pre','import-issues',[...errors,...warnings].join('\n'));
      body.append(logs);
      await dialog({title:'导入结果',body,ok:'知道了',cancel:'',wide:true});
    }else if(!added&&!skipped&&!cancelled){
      toast('未找到可导入的稿件。支持 DOCX、TXT、Markdown 和旧版 DOC（需桌面版 Word）。','info');
    }else toast(line1,added?'success':'info');
  }
  const library=createLibrary(roots.library,{
    call,prefs,toast,confirm:confirmDialog,prompt:promptDialog,exportDoc,backup,about,shortcuts,
    newDoc:navigate(folderId=>openEditor({title:'',html:'',folderId})),
    edit:navigate(async id=>openEditor(await call('get',{id}))),
    play:navigate(async id=>openPlayer(await call('get',{id}))),
    sample:navigate(async()=>openPlayer((await import('./sample.js')).sample())),
    importFiles:guard(folder=>runImport('importFiles',folder)),
    importFolder:guard(folder=>runImport('importFolder',folder)),
    importLegacy:guard(()=>runImport('importLegacy',null)),
  });
  const editor=createEditor(roots.editor,{
    prefs,savePrefs,shortcuts,exportDoc,
    show:()=>switchTo('editor'),
    exit:async(data,play)=>{if(play)await openPlayer(data);else await home();}
  });
  const player=createPlayer(roots.player,{prefs,savePrefs,shortcuts,home,edit:data=>openEditor(data,true)});
  on('dropped',guard(async()=>{
    if(modal.open||navigating||importing)return;
    if(screen==='library')await runImport('dropImport',library.getFolderId());
    else if(screen==='editor')await editor.addImages(true);
    else toast('请先返回稿库，再拖入稿件。');
  }));
  on('close',guard(async()=>{
    if(closing||modal.open||importing||navigating)return;
    closing=true;
    try{
      if(screen==='player')player.pause();
      if(screen==='editor')await editor.save();
      const yes=await confirmDialog({title:'退出提词器？',message:'稿件和播放进度会保留在本机。',ok:'退出'});
      if(yes){
        if(screen==='player')await player.persist();
        await storePrefs();send('quit');
      }
    }finally{closing=false;}
  }));
  window.addEventListener('keydown',e=>{
    if(e.isComposing||e.keyCode===229||modal.open||navigating||importing||e.defaultPrevented)return;
    const handled=()=>{
      if(screen==='library'&&library.hasOverlay()){
        return e.key==='Escape'&&library.escape();
      }
      if(e.code==='F1'&&screen!=='player'&&!e.shiftKey&&!e.altKey&&!e.metaKey&&!e.ctrlKey){
        if(!e.repeat)shortcuts();return true;
      }
      if(screen==='player')return player.key(e);
      if(screen==='editor')return editor.key(e);
      if(e.key==='Escape')return library.escape();
      if(e.ctrlKey&&!e.shiftKey&&!e.altKey&&!e.metaKey){
        const fn={KeyF:library.search,KeyN:library.newDoc,KeyO:library.importFiles,KeyG:library.focusPage}[e.code];
        if(fn){if(!e.repeat)fn();return true;}
      }
      return false;
    };
    if(handled()){e.preventDefault();e.stopImmediatePropagation();}
  },true);
  window.addEventListener('unhandledrejection',e=>{report(e.reason);});
  await library.refresh();
  send('ready');
  if(info.legacy&&!roots.library.querySelector('.lib-row')){
    toast('已找到旧稿库。点击“迁入旧版数据”并确认文件即可导入，原库会保留。');
  }
}
