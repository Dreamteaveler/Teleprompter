import {call} from './bridge.js';

function load(path,css=false) {
  return new Promise((resolve,reject)=>{
    const node=document.createElement(css?'link':'script');
    if(css){node.rel='stylesheet';node.href=path;}
    else node.src=path;
    node.onload=resolve;
    node.onerror=()=>reject(Error('无法加载内置组件 ' + path));
    document.head.append(node);
  });
}
let mathReady, cleanReady;
export function ensureMath(){
  return mathReady ??= Promise.all([
    load('vendor/katex.min.css',true),
    load('vendor/katex.min.js').then(()=>load('vendor/mhchem.min.js'))
  ]);
}
export function ensureCleaner(){return cleanReady ??=load('vendor/purify.min.js');}
const tags='p div br h1 h2 h3 h4 h5 h6 blockquote ul ol li b strong i em u s strike del small sub sup mark font span img table colgroup col thead tbody tfoot tr th td caption code pre hr'.split(' ');
const attrs='align colspan rowspan src alt style color start class data-latex data-tex data-display data-width'.split(' ');
const config={
  ALLOWED_TAGS:tags,ALLOWED_ATTR:attrs,ALLOW_DATA_ATTR:false,ALLOW_ARIA_ATTR:false,
  KEEP_CONTENT:true,RETURN_DOM_FRAGMENT:true,
};
// Transparent line drawings often have black strokes meant for white paper.
// Choose a matte for the view only. cleanHtml strips this transient class on save.
let sampler;
document.addEventListener('load',event=>{
  const img=event.target;
  if(!(img instanceof HTMLImageElement) || !img.closest('.rich') || !img.naturalWidth)return;
  img.classList.remove('needs-paper');
  if(!/^data:image\/(?:png|webp|gif|bmp);/i.test(img.getAttribute('src')||''))return;
  if(!sampler){
    const canvas=document.createElement('canvas');
    canvas.width=canvas.height=48;
    sampler=canvas.getContext('2d',{willReadFrequently:true});
    if(!sampler)return;
  }
  sampler.clearRect(0,0,48,48);
  sampler.drawImage(img,0,0,48,48);
  const pixels=sampler.getImageData(0,0,48,48).data;
  let light=0,coverage=0;
  for(let i=0;i<pixels.length;i+=4){
    const alpha=pixels[i+3]/255;
    coverage+=alpha;
    light+=alpha*(.2126*pixels[i]+.7152*pixels[i+1]+.0722*pixels[i+2]);
  }
  if(coverage>0 && coverage<48*48*.98 && light/coverage<128)img.classList.add('needs-paper');
},true);
const imagePattern=/^data:image\/(?:png|jpe?g|gif|webp|bmp);base64,[a-z0-9+/=\r\n]+$/i;
const safeColor = s => /^(?:#[0-9a-f]{3,8}|rgba?\([\d ,.\/%]+\)|[a-z]{1,18})$/i.test(s) && CSS.supports('color',s);
const block='P DIV H1 H2 H3 H4 H5 H6 TABLE TR TD TH TBODY THEAD TFOOT LI UL OL BLOCKQUOTE PRE'.split(' ');
const COL_WIDTH=/^(?:100(?:\.0{1,2})?|[1-9]\d?(?:\.\d{1,2})?|0\.(?:[1-9]\d?|0[1-9]))%$/;
function cleanStyle(n) {
  if (n.tagName==='COL') {
    const w=n.style.width.trim();
    n.removeAttribute('style');
    if (COL_WIDTH.test(w)) n.style.width=w;
    return;
  }
  const style=n.style;
  const color=style.color, bg=style.backgroundColor, weight=style.fontWeight;
  const italics=style.fontStyle, underline=style.textDecorationLine;
  const align=style.textAlign;
  n.removeAttribute('style');
  if (safeColor(color) && !['black','rgb(0, 0, 0)'].includes(color)) n.style.color=color;
  if (safeColor(bg) && !['white','transparent','rgb(255, 255, 255)'].includes(bg)) n.style.backgroundColor=bg;
  if (weight==='bold'||Number(weight)>=600) n.style.fontWeight='bold';
  if (italics==='italic') n.style.fontStyle=italics;
  if (['underline','line-through'].includes(underline)) n.style.textDecoration=underline;
  if (['left','center','right','justify'].includes(align)) n.setAttribute('align',align);
}
export function cleanHtml(html) {
  if(!window.DOMPurify)throw Error('图文组件尚未就绪');
  const root=document.createElement('div');
  root.append(window.DOMPurify.sanitize(String(html || ''),config));
  // Older editor releases stored the editable equation alongside a PNG.
  root.querySelectorAll('img[data-latex], img.formula[alt]').forEach(n=>{
    const tex=n.dataset.latex?.trim() || n.alt.trim();
    if(tex)n.replaceWith(formulaNode(tex,n.dataset.display==='1'));
  });
  root.querySelectorAll('[class],[data-latex]').forEach(n=>{
    n.removeAttribute('class');n.removeAttribute('data-latex');
  });
  root.querySelectorAll('colgroup,col').forEach(n=>{
    for(const a of [...n.attributes])if(n.tagName!=='COL'||a.name!=='style')n.removeAttribute(a.name);
  });
  root.querySelectorAll('[style]').forEach(cleanStyle);
  root.querySelectorAll('font[color]').forEach(n=>{
    if(!safeColor(n.getAttribute('color'))) n.removeAttribute('color');
  });
  root.querySelectorAll('img').forEach(n=>{
    if(!imagePattern.test(n.getAttribute('src') || '')){
      const fallback=document.createElement('mark');
      fallback.textContent='〔图片未嵌入，请插入本地原图〕';
      n.replaceWith(fallback);
    }
  });
  root.querySelectorAll('[data-tex]').forEach(n=>{
    const text=n.dataset.tex;
    const display=n.dataset.display==='1';
    if(n.tagName!=='SPAN' || !text.trim()) n.removeAttribute('data-tex');
    else n.replaceWith(formulaNode(text,display));
  });
  root.querySelectorAll('[colspan],[rowspan]').forEach(n=>{
    for(const key of ['colspan','rowspan']){
      if(n.hasAttribute(key) && !/^[1-9]\d{0,2}$/.test(n.getAttribute(key))) n.removeAttribute(key);
    }
  });
  const whitespace=[];
  const walker=document.createTreeWalker(root,NodeFilter.SHOW_TEXT);
  for(let n=walker.nextNode();n;n=walker.nextNode()){
    if(/^[\r\n\t ]+$/.test(n.data) && (block.includes(n.previousSibling?.nodeName) || block.includes(n.nextSibling?.nodeName)))whitespace.push(n);
  }
  whitespace.forEach(n=>n.remove());
  return root.innerHTML;
}

export function formulaNode(source,display=false) {
  const node=document.createElement('span');
  node.dataset.tex=source.trim();
  node.dataset.display=display?'1':'0';
  node.textContent=display?'\\['+node.dataset.tex+'\\]':'\\('+node.dataset.tex+'\\)';
  return node;
}
function restoreSources(root){
  root.querySelectorAll('[data-tex]').forEach(n=>{
    if(n.nextSibling?.nodeType===Node.TEXT_NODE)n.nextSibling.data=n.nextSibling.data.replace(/^\u200b+/,'');
    n.replaceWith(formulaNode(n.dataset.tex,n.dataset.display==='1'));
  });
  root.querySelectorAll('[contenteditable]').forEach(n=>n.removeAttribute('contenteditable'));
  root.querySelectorAll('[data-pick]').forEach(n=>n.removeAttribute('data-pick'));
}
export function serialize(element) {
  const clone=element.cloneNode(true);
  clone.normalize();
  restoreSources(clone);
  return cleanHtml(clone.innerHTML);
}
const rawPattern=/(?<!\\)(?:\$\$([\s\S]+?)\$\$|\\\[([\s\S]+?)\\\]|\\\((.+?)\\\)|\$(?!\s|\$)((?:\\.|[^$\n\\])+?)(?<!\s)\$(?!\$))/g;
export function detectMath(root) {
  const walker=document.createTreeWalker(root,NodeFilter.SHOW_TEXT);
  const queue=[];
  for(let n=walker.nextNode();n;n=walker.nextNode()){
    if(n.parentElement.closest('code,pre,[data-tex],.katex') || !/[$\\]/.test(n.data))continue;
    let start=0;
    const buf=document.createDocumentFragment();
    for (const m of n.data.matchAll(rawPattern)) {
      const body=m[1]??m[2]??m[3]??m[4];
      if (!body?.trim()) continue;
      buf.append(n.data.slice(start,m.index),formulaNode(body,m[1]!=null || m[2]!=null));
      start=m.index+m[0].length;
    }
    if(start){buf.append(n.data.slice(start));queue.push([n,buf]);}
  }
  for (const [n,buf] of queue) n.replaceWith(buf);
  return queue.length;
}

export function typeset(node,editor=false,exporting=false) {
  const tex=node.dataset.tex;
  const display=node.dataset.display==='1';
  node.classList.remove('math-bad');
  if (editor) {
    node.contentEditable='false';node.title='点击编辑公式';node.setAttribute('aria-label',tex);
    if(node.parentNode && (!node.nextSibling || node.nextSibling.nodeType!==Node.TEXT_NODE))node.after('\u200b');
  }
  try {
    if(tex.length>16384)throw Error('公式过长');
    window.katex.render(tex,node,{
      displayMode:display,throwOnError:true,strict:'ignore',trust:false,
      maxSize:20,maxExpand:1000,output:exporting?'mathml':'html',
    });
    return true;
  } catch(e) {
    node.classList.add('math-bad');
    node.title=String(e.message);
    node.textContent=tex;
    return false;
  }
}
export async function renderMath(root,{editor=false,exporting=false,raw=true}={}) {
  if(raw) detectMath(root);
  const nodes=[...root.querySelectorAll('[data-tex]')];
  if(!nodes.length)return 0;
  await ensureMath();
  let errors=0;
  for(const n of nodes) {
    if (!typeset(n,editor,exporting)) errors++;
  }
  return errors;
}

// Preserve Office equations in both the visible and conditional-comment forms of HTML clipboard data.
export async function pasteHtml(source){
  const equations=[];
  const pattern=/<m:oMath(?:\s[^>]*)?>[\s\S]*?<\/m:oMath>/gi;
  const token=(m)=>'<span data-tex="tpOffice'+(equations.push(m)-1)+'"></span>';
  const html=source.replace(/<!--\[if[^>]*\]>([\s\S]*?)<!\[endif\]-->/gi,(all,body)=>{
    const matches=body.match(pattern);
    return matches?matches.map(token).join(''):'';
  }).replace(pattern,token);
  const temp=document.createElement('div');
  temp.innerHTML=cleanHtml(html);
  if(equations.length){
    const mapped=await call('officeMath',{items:equations});
    temp.querySelectorAll('[data-tex^="tpOffice"]').forEach(n=>{
      const tex=mapped[Number(n.dataset.tex.slice(8))];
      if(tex)n.replaceWith(formulaNode(tex));
      else {
        const note=document.createElement('mark');
        note.textContent='〔粘贴的公式未识别，建议导入 Word 原文件〕';
        n.replaceWith(note);
      }
    });
  }
  return temp.innerHTML;
}
export function readings(text){
  return (text.match(/[a-z0-9]+|[\p{L}\p{N}]/giu)||[]).length;
}
// Works on a detached, disposable fragment. Source formulas already replace KaTeX.
export function plainText(article){
  article.querySelectorAll('br').forEach(b=>b.replaceWith('\n'));
  article.querySelectorAll('p,li,div,tr,h1,h2,h3,blockquote').forEach(n=>n.append('\n'));
  article.querySelectorAll('td,th').forEach(n=>n.append('\t'));
  article.querySelectorAll('img').forEach(n=>n.replaceWith('〔图片〕'));
  return article.textContent;
}
export async function makeExport(doc,format){
  await ensureCleaner();
  const article=document.createElement('article');
  article.innerHTML=cleanHtml(doc.html);
  const title=document.createElement('title');
  title.textContent=doc.title;
  if(format==='txt')return '\ufeff'+doc.title+'\n\n'+plainText(article).trim();
  await renderMath(article,{exporting:true});
  const h=document.createElement('h1');
  h.textContent=doc.title;
  article.prepend(h);
  return '<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">'+
    '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; style-src \'unsafe-inline\'; img-src data:">'+title.outerHTML+
    '<style>body{margin:3em auto;padding:0 6vw;max-width:840px;font:20px/1.8 system-ui;overflow-wrap:anywhere;color:#182827}'+
    'table{width:100%;border-collapse:collapse}td,th{border:1px solid #bcc;padding:.3em}img{max-width:100%;display:block;margin:1em auto}'+
    'math{font-family:"Cambria Math",math;font-size:1.18em}[data-display="1"]{display:block;text-align:center}'+
    '[data-width="25"]{width:25%}[data-width="50"]{width:50%}[data-width="75"]{width:75%}pre{white-space:pre-wrap}</style></head><body>'+
    article.outerHTML+'</body></html>';
}
