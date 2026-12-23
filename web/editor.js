import {call} from './bridge.js';
import {icon} from './icons.js';
import {button,el,toast,report,guard,confirmDialog,modal} from './ui.js';
import {cleanHtml,ensureCleaner,renderMath,serialize,pasteHtml,plainText,readings} from './rich.js';
import {formulaDialog,symbolDialog,tableDialog,markdownDialog} from './insert.js';

const tools=[
  ['undo','撤销  Ctrl+Z'],['redo','重做  Ctrl+Y'],null,
  ['bold','粗体  Ctrl+B','<b>B</b>'],['italic','斜体  Ctrl+I','<i>I</i>'],['underline','下划线  Ctrl+U','<u>U</u>'],
  ['mark','重点标记','highlight'],['color','文字颜色','A'],['superscript','上标','x²'],['subscript','下标','x₂'],
  ['removeFormat','清除格式','Tₓ'],null,
  ['insertUnorderedList','项目符号','list'],['justifyLeft','左对齐','left'],['justifyCenter','居中','center'],null,
  ['formula','插入 LaTeX 公式  Ctrl+Shift+M','ƒx'],['symbol','学术符号','Ω'],
  ['image','插入图片  Ctrl+Shift+I'],['table','插入表格'],['markdown','排版 Markdown','M↓']
];

function iconButton(key,label,content){
  const glyph=['highlight','list','left','center'].includes(content);
  const b=button('','mini quiet',!content?key:glyph?content:'');
  b.dataset.cmd=key;b.title=label;b.setAttribute('aria-label',label);
  if(content&&!glyph)b.innerHTML=content;
  if(['formula','symbol','image','table'].includes(key)){
    b.append(el('span','tool-caption',({formula:'公式',symbol:'符号',image:'图片',table:'表格'})[key]));
    b.classList.remove('mini');b.classList.add('tool-add');
  }
  return b;
}
function cursorWithin(editor,range){
  return !!range && editor.contains(range.commonAncestorContainer);
}
function currentRange(){
  const sel=window.getSelection();
  return sel.rangeCount ? sel.getRangeAt(0).cloneRange() : null;
}
function imageFile(file){
  if(!/^image\/(png|jpeg|gif|webp|bmp)$/i.test(file.type)||file.size>16*1024*1024)throw Error('请选择不超过 16 MiB 的 PNG、JPEG、GIF、WebP 或 BMP 图片');
  return new Promise((resolve,reject)=>{
    const r=new FileReader();
    r.onload=()=>resolve({src:r.result,alt:file.name});
    r.onerror=()=>reject(Error('无法读取剪贴板图片'));
    r.readAsDataURL(file);
  });
}
function images(items){
  return items.map(({src,alt})=>{
    const n=el('img');n.src=src;n.alt=alt||'插图';return n.outerHTML;
  }).join('')+'<p><br></p>';
}

export function createEditor(root,api){
  root.innerHTML='<header class="ed-head"><button id="ed-back" class="ui quiet">'+icon('back')+'<span>稿库</span></button>'+
    '<i></i><div class="ed-location">编辑稿件</div><span id="ed-save-status" role="status"></span>'+
    '<button class="ui quiet mini" id="ed-search" title="查找 Ctrl+F" aria-label="查找">'+icon('find')+'</button>'+
    '<button class="ui quiet mini" id="ed-help" title="快捷键 F1" aria-label="快捷键">'+icon('key')+'</button>'+
    '<button class="ui quiet mini" id="ed-export" title="导出稿件" aria-label="导出">'+icon('export')+'</button>'+
    '<button class="ui border" id="ed-save">'+icon('save')+'保存</button>'+
    '<button class="ui primary" id="ed-play">'+icon('play',16)+'<span>开始提词</span></button></header>'+
    '<div class="ed-toolbar" role="toolbar" aria-label="格式与插入">'+
    '<select id="ed-style" aria-label="段落样式"><option value="p">正文</option><option value="h1">大标题</option><option value="h2">小标题</option><option value="blockquote">引文</option></select></div>'+
    '<div id="ed-find" hidden><input class="entry" type="search" placeholder="在稿件中查找" aria-label="查找文字"><span></span>'+
    '<button class="ui mini quiet" title="上一个">'+icon('prev')+'</button><button class="ui mini quiet" title="下一个">'+icon('next')+'</button>'+
    '<button class="ui mini quiet" title="关闭">'+icon('close')+'</button></div>'+
    '<div class="ed-work"><section class="ed-paper">'+
      '<input id="ed-title" maxlength="300" autocomplete="off" spellcheck="false" placeholder="稿件标题" aria-label="稿件标题">'+
      '<article id="ed-body" role="textbox" aria-label="稿件正文" aria-multiline="true" contenteditable="true" spellcheck="false" class="rich"></article>'+
    '</section></div>'+
    '<footer class="ed-foot"><span class="ed-length"></span><span id="ed-eta"></span><span id="ed-hint">支持粘贴图文，点击公式可修改</span>'+
    '<label>编辑字号 <input type="range" id="ed-zoom" min="14" max="44" step="1" aria-label="编辑字号"><output></output></label></footer>'+
    '<div class="ed-pop" hidden></div>';
  const $=s=>root.querySelector(s);
  const editor=$('#ed-body'),title=$('#ed-title'),status=$('#ed-save-status'),toolbar=$('.ed-toolbar');
  const pop=$('.ed-pop'),findBox=$('#ed-find'),findInput=$('#ed-find input'),zoom=$('#ed-zoom');
  let doc=null,fromPlayer=false,dirty=0,committed=0,timer,saving=null,range=null,conflict=false,leaving=false;
  let picked=null, matches=[],resultIndex=-1, composing=false;
  for(const spec of tools) toolbar.append(spec?iconButton(...spec):el('i'));
  function remember(){
    const r=currentRange();
    if(cursorWithin(editor,r)){
      const anchor=r.startContainer;
      const atom=(anchor.nodeType===1?anchor:anchor.parentElement)?.closest('[data-tex]');
      if(atom && r.collapsed){r.setStartAfter(atom);r.collapse(true);}
      range=r;
    }
    return range?.cloneRange();
  }
  function restore(saved){
    editor.focus({preventScroll:true});
    const sel=getSelection();
    sel.removeAllRanges();
    if(!cursorWithin(editor,saved)){
      saved=document.createRange();saved.selectNodeContents(editor);saved.collapse(false);
    }
    sel.addRange(saved);
    range=saved;
  }
  function selectNode(n,inside=false){
    const r=document.createRange();
    if(inside){r.selectNodeContents(n);r.collapse(true);}else r.selectNode(n);
    return r;
  }
  function evaluateWords(){
    const n=readings(editor.innerText);
    $('.ed-length').textContent=n.toLocaleString('zh-CN')+' 字';
    $('#ed-eta').textContent='约 '+Math.ceil(n/api.prefs.speed*10)/10+' 分钟';
  }
  function setZoom(v){
    zoom.value=String(v);
    $('.ed-foot output').textContent=v+' px';
    editor.style.fontSize=v+'px';
  }
  function hidePop(){
    if(picked)picked.removeAttribute('data-pick');
    picked=null;pop.hidden=true;pop.replaceChildren();
  }
  function dismissSearch(){
    findBox.hidden=true;
    CSS.highlights?.delete('tp-matches');
    CSS.highlights?.delete('tp-current');
    matches=[];resultIndex=-1;
  }
  function changed(){
    if(!doc)return;
    dirty++;
    clearTimeout(timer);
    status.textContent=conflict?'保存冲突 · 点击保全为新稿':'正在编辑';
    if(!composing&&!conflict)timer=setTimeout(()=>save().catch(report),1300);
    clearTimeout(changed.cooldown);
    changed.cooldown=setTimeout(()=>{evaluateWords();if(!findBox.hidden)find();},260);
  }
  async function save(force=false){
    clearTimeout(timer);
    while(saving)await saving;
    if(!doc)return null;
    if(conflict)throw Error('保存有冲突，请点击顶部“保全为新稿”');
    if(dirty===committed && (doc.id || !force))return doc;
    if(composing)throw Error('请先完成输入法选词');
    const ver=dirty;
    const html=serialize(editor);
    const name=title.value.trim() || editor.innerText.trim().split('\n')[0].slice(0,42) || '未命名稿件';
    if(!doc.id && !title.value.trim() && !editor.innerText.trim() && !editor.querySelector('img, table') && !force)return doc;
    status.textContent='保存中…';
    saving=(async()=>{
      try{
        const updates=await call('save',{id:doc.id,revision:doc.revision,title:name,html,folderId:doc.folderId});
        Object.assign(doc,updates,{title:name,html,words:readings(editor.innerText)});
        committed=ver;
        status.textContent=ver===dirty?'已保存':'正在编辑';
        status.classList.remove('failed');
        if(force && ver===dirty){
          if(!title.value.trim())title.value=name;
          evaluateWords();
        }
      } catch(error){
        conflict=error.message.includes('原稿已改动');
        status.textContent=conflict?'保全为新稿':'保存失败 · 重试';
        status.classList.add('failed');throw error;
      } finally {saving=null;}
    })();
    await saving;
    if(force && dirty!==committed)return save(force);
    return doc;
  }
  async function finish(play){
    if(leaving)return;
    if(play&&!editor.textContent.replace(/[\s\u200b]/gu,'')&&!editor.querySelector('img,table,[data-tex]')){
      toast('请先输入正文，再开始提词。');
      editor.focus();return;
    }
    leaving=true;
    try{
      await save(play);
      if(committed!==dirty && (doc.id || title.value.trim() || editor.innerText.trim() || editor.querySelector('img,table')))await save(true);
      hidePop();dismissSearch();
      await api.exit(doc,play || fromPlayer);
    }finally{leaving=false;}
  }
  function movePastEquation(){
    // Chromium can leave the selection inside the last non-editable KaTeX
    // glyph. A caret stop keeps subsequent typing, paste and undo in the editor.
    const anchor=getSelection().anchorNode;
    const atom=(anchor?.nodeType===1?anchor:anchor?.parentElement)?.closest('[data-tex]');
    if(atom && editor.contains(atom) && getSelection().isCollapsed){
      if(atom.nextSibling?.nodeType!==Node.TEXT_NODE)atom.after('\u200b');
      const text=atom.nextSibling;
      const caret=new Range();caret.setStart(text,text.data.startsWith('\u200b')?1:0);caret.collapse(true);restore(caret);
    }
  }
  function insert(html,where=range){
    restore(where);
    movePastEquation();
    if(html.startsWith('<span data-tex='))html+='\u200b';
    if(!document.execCommand('insertHTML',false,html)){
      throw Error('请将光标放在正文的可编辑位置再插入。');
    }
    movePastEquation();remember();changed();
  }
  function apply(cmd,value=null){
    restore(range);
    document.execCommand(cmd,false,value);
    remember();changed();
  }
  async function addImages(dropped=false){
    const where=remember();
    const files=await call(dropped?'droppedImage':'image');
    if(files.length)insert(images(files),where);
  }
  async function math(selected=null){
    const where=selected?selectNode(selected):remember();
    const old=selected?.dataset.tex || where?.toString().trim() || '';
    const html=await formulaDialog(old,selected?.dataset.display==='1');
    if(html)insert(html,where);else restore(where);
  }
  async function insertRich(html,where){
    const stage=el('div');
    stage.innerHTML=cleanHtml(html);
    const errors=await renderMath(stage,{editor:true});
    if(errors)toast(errors+' 个公式无法识别，已显示原文','error');
    if(stage.textContent.includes('图片未嵌入')) toast('剪贴板有未嵌入的图片，可导入 Word 原文件补全。','error');
    insert(stage.innerHTML,where);
  }
  function popup(rect){
    pop.hidden=false;
    const top=rect.top>pop.offsetHeight+72 ? rect.top-pop.offsetHeight-9 : rect.bottom+9;
    pop.style.left=Math.max(10,Math.min(innerWidth-pop.offsetWidth-12,rect.left))+'px';
    pop.style.top=Math.max(10,Math.min(innerHeight-pop.offsetHeight-16,top))+'px';
  }
  function popAction(name,fn){
    const b=button(name,'quiet');
    b.onclick=guard(async()=>{hidePop();await fn();});
    pop.append(b);
  }
  function replaceObject(n,replacement){
    insert(replacement,selectNode(n));
  }
  function imageTools(target){
    hidePop();picked=target;target.dataset.pick='image';
    for(const size of ['25','50','75','100'])popAction(size+'%',()=>{
      const updated=target.cloneNode(true);updated.dataset.width=size;
      replaceObject(target,updated.outerHTML);
    });
    popAction('删除图片',()=>replaceObject(target,''));
    popup(target.getBoundingClientRect());
  }
  function tableTools(cell){
    hidePop();
    const table=cell.closest('table'),row=cell.parentElement;
    const merged=!!table.querySelector('[colspan]:not([colspan="1"]),[rowspan]:not([rowspan="1"])');
    const alter=fn=>{
      const clone=table.cloneNode(true);
      fn(clone,clone.rows[row.rowIndex],cell.cellIndex);
      replaceObject(table,clone.outerHTML);
    };
    if(!merged){
      popAction('下方加行',()=>alter((t,r)=>{
        const add=el('tr');for(const _ of r.cells){const td=el('td');td.append(el('br'));add.append(td);}
        r.after(add);
      }));
      popAction('右侧加列',()=>alter((t,r,i)=>{
        for(const target of t.rows){
          const next=el(target.cells[i]?.nodeName==='TH'?'th':'td');next.append(el('br'));
          target.cells[i]?.after(next);
        }
      }));
      if(table.rows.length>1)popAction('删行',()=>alter((t,r)=>r.remove()));
      if(row.cells.length>1)popAction('删列',()=>alter((t,r,i)=>{for(const tr of t.rows)tr.cells[i]?.remove();}));
    }else pop.append(el('span','form-help','合并表格可直接改字'));
    popAction('删除表格',async()=>{
      if(await confirmDialog({title:'删除这张表格？',message:'整张表格及单元格内容都会移除。',danger:true,ok:'删除'}))replaceObject(table,'');
    });
    popup(cell.getBoundingClientRect());
  }
  function palette(cmd,b){
    hidePop();
    const colors=cmd==='color'?['#162826','#ca3526','#117662','#285cc2','#8a47ac','#c37b0b']:
      ['#fff1a3','#bdf0d4','#bde3ff','#fcd0cd','#decdfa','transparent'];
    for(const c of colors){
      const swatch=button('','mini swatch');
      swatch.style.backgroundColor=c;
      swatch.title=c==='transparent'?'清除高亮':c;
      swatch.onclick=()=>{hidePop();apply(cmd==='color'?'foreColor':'hiliteColor',c);};
      pop.append(swatch);
    }
    popup(b.getBoundingClientRect());
  }
  async function execute(cmd,b){
    const saved=remember();
    if(cmd==='color'||cmd==='mark')return palette(cmd,b);
    hidePop();
    if(cmd==='formula')return math();
    if(cmd==='image')return addImages();
    if(cmd==='markdown'){
      const text=await markdownDialog(saved?.toString()||'');
      if(text?.trim())await insertRich(await call('markdown',{text}),saved);
      else restore(saved);
      return;
    }
    if(cmd==='table'||cmd==='symbol'){
      const result=await (cmd==='table'?tableDialog():symbolDialog());
      if(result)insert(result,saved);
      else restore(saved);
      return;
    }
    apply(cmd);
  }
  function find(){
    const term=findInput.value.toLocaleLowerCase();
    const walker=document.createTreeWalker(editor,NodeFilter.SHOW_TEXT);
    matches=[];resultIndex=-1;
    CSS.highlights?.delete('tp-matches');CSS.highlights?.delete('tp-current');
    if(term){
      for(let n=walker.nextNode();n;n=walker.nextNode()){
        if(n.parentElement.closest('[data-tex]'))continue;
        const content=n.data.toLocaleLowerCase();
        for(let i=content.indexOf(term);i!==-1;i=content.indexOf(term,i+term.length)){
          const r=new Range();r.setStart(n,i);r.setEnd(n,Math.min(n.length,i+term.length));
          matches.push(r);
          if(matches.length>=4000)break;
        }
        if(matches.length>=4000)break;
      }
    }
    if(CSS.highlights)CSS.highlights.set('tp-matches',new Highlight(...matches));
    step(1);
  }
  function step(dir){
    if(matches.length){
      resultIndex=(resultIndex+matches.length+dir)%matches.length;
      const match=matches[resultIndex];
      if(CSS.highlights)CSS.highlights.set('tp-current',new Highlight(match));
      const area=$('.ed-work'),rect=match.getBoundingClientRect();
      area.scrollTop+=rect.top-area.getBoundingClientRect().top-area.clientHeight*.4;
    }
    $('#ed-find span').textContent=matches.length?(resultIndex+1)+' / '+matches.length:'0 / 0';
  }
  function search(){
    hidePop();findBox.hidden=false;findInput.focus();findInput.select();find();
  }
  findInput.oninput=find;
  findInput.onkeydown=e=>{if(e.key==='Enter'&&!e.isComposing){e.preventDefault();step(e.shiftKey?-1:1);}};
  const [prev,next,close]=findBox.querySelectorAll('button');
  prev.onclick=()=>step(-1);next.onclick=()=>step(1);close.onclick=()=>{dismissSearch();editor.focus();};
  toolbar.onmousedown=e=>{remember();if(e.target.closest('button'))e.preventDefault();};
  toolbar.onclick=guard(e=>{
    const b=e.target.closest('[data-cmd]');
    if(b)return execute(b.dataset.cmd,b);
  });
  $('#ed-style').onchange=e=>apply('formatBlock',e.target.value);
  pop.onmousedown=e=>e.preventDefault();
  root.addEventListener('pointerdown',e=>{if(!pop.contains(e.target))hidePop();});
  $('.ed-work').onscroll=hidePop;
  document.addEventListener('selectionchange',()=>{
    if(root.hidden||!doc||modal.open||!cursorWithin(editor,currentRange()))return;
    remember();
    for(const k of ['bold','italic','underline','superscript','subscript','insertUnorderedList']){
      const active=document.queryCommandState(k);
      const b=toolbar.querySelector('[data-cmd="'+k+'"]');
      b.classList.toggle('current',active);b.setAttribute('aria-pressed',String(active));
    }
    const block=document.queryCommandValue('formatBlock');
    $('#ed-style').value=['h1','h2','blockquote'].includes(block)?block:'p';
  });
  // Chromium's default HTML includes computed editor colors. Copy only authored
  // formatting so a paste into Word or another manuscript has no dark canvas.
  editor.oncopy=editor.oncut=e=>{
    const selected=currentRange();
    if(!e.clipboardData || !cursorWithin(editor,selected) || selected.collapsed)return;
    const box=el('div');
    let fragment=selected.cloneContents();
    let parent=selected.commonAncestorContainer;
    if(parent.nodeType===Node.TEXT_NODE)parent=parent.parentElement;
    const tableSelection=parent.matches('tr,tbody,thead,tfoot,table');
    while(parent && parent!==editor){
      if(parent.matches('b,i,em,strong,u,s,del,strike,small,mark,font,span,sub,sup,code') ||
          (tableSelection && parent.matches('tr,tbody,thead,tfoot,table'))){
        const wrap=parent.cloneNode(false);
        wrap.append(fragment);fragment=wrap;
      }
      parent=parent.parentElement;
    }
    box.append(fragment);
    const html=serialize(box);
    if(!html)return;
    box.innerHTML=html;
    const text=plainText(box).replace(/\u200b/g,'');
    e.clipboardData.setData('text/html',html);
    e.clipboardData.setData('text/plain',text);
    e.preventDefault();
    if(e.type==='cut')document.execCommand('delete');
  };
  editor.onpaste=guard(async e=>{
    e.preventDefault();
    const where=remember();
    const data=e.clipboardData;
    const html=data.getData('text/html');
    const text=data.getData('text/plain');
    const files=[...data.files].filter(f=>f.type.startsWith('image/'));
    if(files.length && (!text.trim()||!html)){
      insert(images(await Promise.all(files.map(imageFile))),where);
    }else if(html){
      await insertRich(await pasteHtml(html),where);
    }else if(/<m:oMath[\s>]/i.test(text)){
      await insertRich(await pasteHtml(text),where);
    }else{
      restore(where);movePastEquation();
      if(text&&!document.execCommand('insertText',false,text))throw Error('请把光标放到正文后再粘贴');
      changed();
    }
  });
  editor.ondrop=e=>e.preventDefault();
  editor.onclick=guard(e=>{
    const mathNode=e.target.closest('[data-tex]');
    if(mathNode)return math(mathNode);
    if(e.target.matches('img'))imageTools(e.target);
    else if(e.target.closest('td,th'))tableTools(e.target.closest('td,th'));
  });
  title.oninput=editor.oninput=changed;
  title.oncompositionstart=editor.oncompositionstart=()=>{composing=true;clearTimeout(timer);};
  title.oncompositionend=editor.oncompositionend=()=>{composing=false;changed();};
  title.onkeydown=e=>{if(e.key==='Enter'&&!e.isComposing&&!e.ctrlKey){e.preventDefault();editor.focus();}};
  $('#ed-save').onclick=guard(async()=>{await save(true);toast('稿件已保存','success');});
  $('#ed-help').onclick=api.shortcuts;
  $('#ed-search').onclick=search;
  $('#ed-back').onclick=guard(()=>finish(false));
  $('#ed-export').onclick=guard(async()=>{await save(true);await api.exportDoc(doc.id);});
  $('#ed-play').onclick=guard(()=>finish(true));
  status.onclick=guard(async()=>{
    if(conflict){
      if(!await confirmDialog({title:'保全当前内容？',message:'另建一篇新稿保留当前修改，原稿继续保留。',ok:'新建并保存'}))return;
      doc={...doc,id:null,revision:null,folderId:null,progress:0};
      conflict=false;
      dirty++;
    }
    await save(true);
  });
  zoom.oninput=()=>setZoom(Number(zoom.value));
  zoom.onchange=()=>{api.prefs.editorZoom=Number(zoom.value);api.savePrefs();};
  return {
    async open(data,returnToPlayer=false){
      await ensureCleaner();
      clearTimeout(timer);clearTimeout(changed.cooldown);
      hidePop();dismissSearch();
      range=null;conflict=false;leaving=false;composing=false;
      dirty=committed=0;fromPlayer=returnToPlayer;
      doc={...data};
      $('#ed-back span').textContent=fromPlayer?'回到提词':'稿库';
      $('#ed-play span').textContent=fromPlayer?'保存并返回':'开始提词';
      title.value=doc.title || '';
      status.textContent=doc.id?'已保存':'编辑后自动保存';
      status.classList.remove('failed');
      setZoom(api.prefs.editorZoom);
      editor.innerHTML=cleanHtml(doc.html || '');
      const bad=await renderMath(editor,{editor:true});
      if(bad)toast(bad+' 个公式排版异常，已保留原文','error');
      // Expose inputs only after sanitizing and rendering the original text.
      // Keystrokes in a newly displayed document must never be overwritten.
      api.show();
      $('.ed-work').scrollTop=0;
      evaluateWords();
      (doc.id || doc.html ? editor : title).focus({preventScroll:true});
      if(fromPlayer && doc.progress>0){
        const area=$('.ed-work');
        area.scrollTop=doc.progress*Math.max(0,area.scrollHeight-area.clientHeight);
      }
      remember();
    },
    key(e){
      if(e.key==='Escape'){
        if(!pop.hidden)hidePop();
        else if(!findBox.hidden)dismissSearch();
        else guard(()=>finish(false))();
        return true;
      }
      if(e.ctrlKey&&!e.altKey&&!e.metaKey){
        if(!e.shiftKey&&e.code==='KeyS')$('#ed-save').click();
        else if(!e.shiftKey&&e.code==='KeyF')search();
        else if(!e.shiftKey&&e.code==='Enter')$('#ed-play').click();
        else if(e.shiftKey&&e.code==='KeyM')guard(()=>math())();
        else if(e.shiftKey&&e.code==='KeyI')guard(()=>addImages())();
        else if(e.shiftKey&&e.code==='KeyV')return false;
        else return false;
        return true;
      }
      return false;
    },
    addImages, save,
    clear(){clearTimeout(timer);clearTimeout(changed.cooldown);hidePop();dismissSearch();editor.replaceChildren();doc=null;range=null;},
  };
}
