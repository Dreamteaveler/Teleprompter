import {icon} from './icons.js';

export const el = (tag, cls = '', text) => {
  const n = document.createElement(tag);
  if (cls) n.className = cls;
  if (text != null) n.textContent = text;
  return n;
};
export function button(text, cls='', glyph = '') {
  const b = el('button', 'ui ' + cls);
  b.type = 'button';
  if (glyph) b.innerHTML = icon(glyph);
  if (text) b.append(text);
  return b;
}
export function toast(text, type = 'info') {
  const stack = document.querySelector('#toasts');
  if (!stack) return;
  const box = el('div', 'notice ' + type, String(text));
  box.setAttribute('role', type === 'error' ? 'alert' : 'status');
  if (stack.children.length >= 3) stack.firstChild.remove();
  stack.append(box);
  box.onclick = () => box.remove();
  setTimeout(() => box.remove(), type === 'error' ? 7800 : 3200);
}
export const report = e => toast(e?.message ?? String(e), 'error');
export const guard = fn => async (...args) => {
  try { return await fn(...args); } catch (err) { report(err); }
};
export const modal = document.getElementById('modal');
let finish = null;
export function dismiss() { if (finish) finish(null); }
// Content is always built with DOM APIs. Untrusted titles are never used in markup.
export function dialog({title, body, ok='确定', cancel='取消', danger=false, wide=false, accept, focus, setup, lock=false}) {
  if (finish) return Promise.resolve(null);
  return new Promise(resolve => {
    const prev = document.activeElement;
    const header = el('header', 'dialog-head');
    const h = el('h2', '', title);
    h.id='dialog-title';
    const x=button('', 'mini quiet', 'close');
    x.setAttribute('aria-label','关闭');
    header.append(h,x);
    const panel=el('section','dialog-body');
    if (typeof body === 'string') panel.append(el('p','dialog-copy',body));
    else if (body) panel.append(body);
    const footer=el('footer','dialog-foot');
    const error=el('span','form-error');
    error.setAttribute('role','alert');
    footer.append(error);
    const no=button(cancel, 'border');
    const yes=button(ok,danger?'danger':'primary');
    if (cancel) footer.append(no);
    if (ok) footer.append(yes);
    modal.className=wide?'wide':'';
    modal.replaceChildren(header,panel,footer);
    let busy=false;
    const end = value => {
      if (!finish) return;
      finish=null;
      modal.onkeydown=modal.oncancel=null;
      modal.close();
      modal.replaceChildren();
      if (prev?.isConnected) prev.focus({preventScroll:true});
      resolve(value);
    };
    const reject = () => {if(!busy && !lock) end(null);};
    finish=reject;
    x.hidden=lock;
    no.onclick=x.onclick=reject;
    modal.oncancel = e => {e.preventDefault(); reject();};
    yes.onclick = async () => {
      if(busy) return;
      yes.disabled=busy=true;
      try {
        const result = accept ? await accept() : true;
        end(result);
      } catch (err) {
        error.textContent = err.message;
        yes.disabled=busy=false;
      }
    };
    modal.onkeydown=e=>{
      if(e.isComposing || e.keyCode===229) return;
      if(e.key==='Enter' && !e.defaultPrevented && ok && !danger &&
         (e.target.matches('input:not([type=button])') || e.ctrlKey)) {
        e.preventDefault(); yes.click();
      }
    };
    modal.showModal();
    (focus || (danger ? no : ok ? yes : no)).focus();
    setup?.({end,yes,no,panel,footer,x,error});
  });
}
export const confirmDialog = async ({title,message,ok='确定',danger=false}) =>
  !!(await dialog({title,body:message,ok,danger}));
export function promptDialog({title,label,value='',ok='确定'}) {
  const l=el('label','field',label);
  const input=el('input');
  input.value=value || ''; input.maxLength=300; l.append(input);
  return dialog({title,body:l,ok,focus:input,setup:()=>input.select(),accept:()=>{
    if(!input.value.trim()) throw Error('请输入名称');
    return input.value.trim();
  }});
}
export function inputField(label,value,type='text') {
  const wrap=el('label','field',label), input=el('input');
  input.type=type; input.value=value; wrap.append(input);
  return {wrap,input};
}
export function formatTime(seconds) {
  const n=Math.max(0,Math.round(seconds)||0);
  return [Math.floor(n/60),n%60].map(v=>String(v).padStart(2,'0')).join(':');
}
