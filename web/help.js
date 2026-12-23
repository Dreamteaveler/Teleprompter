import {actions,defaults,describe,keyToken,resolveKey,validKey} from './keys.js';
import {el,dialog,button} from './ui.js';
const pages = {
  library: [['新建稿件','Ctrl + N'],['导入文件','Ctrl + O'],['搜索标题与正文','Ctrl + F'],['跳转页码','Ctrl + G'],['列表内全选本页','Ctrl + A'],['列表内重命名','F2'],['列表内删除','Delete'],['快捷键设置','F1'],['关闭菜单 / 取消选择','Esc']],
  editor: [['保存稿件','Ctrl + S'],['保存并提词','Ctrl + Enter'],['查找文字','Ctrl + F'],['加粗 / 斜体 / 下划线','Ctrl + B / I / U'],
    ['插入公式','Ctrl + Shift + M'],['插入图片','Ctrl + Shift + I'],['撤销 / 重做','Ctrl + Z / Y'],['粘贴纯文本','Ctrl + Shift + V'],
    ['离开编辑器','Esc'],['快捷键设置','F1']],
};
export async function shortcutDialog(initial,keys) {
  const pending={...keys};
  const body=el('div');
  const tabs=el('div','keytabs'), list=el('div','keylist'), info=el('div','keyinfo');
  const fallback=button('恢复默认键位','quiet');
  const category={player:'提词播放',library:'稿件管理',editor:'编辑器'};
  const byId={};
  let page, target, dispose;
  body.append(tabs,list,info);
  function draw(next) {
    target=null;
    page=next;
    for(const [name,b] of Object.entries(byId))b.classList.toggle('current',name===next);
    list.replaceChildren();
    info.classList.remove('warning');
    info.textContent=next==='player'?'点按键位后按新键。可搭配 Shift。小键盘 0、加减键和 Home 为固定备用键。':'在输入框、中文选词与对话框中，播放键不会触发。';
    fallback.hidden=page!=='player';
    if(next==='player') {
      for(const [action,[name]] of Object.entries(actions)){
        const row=el('div','keyrow');
        const b=button(describe(pending,action),'border');
        b.dataset.bind=action;
        b.onclick=()=>{
          if(target)draw('player');
          const current=list.querySelector('[data-bind="'+action+'"]');
          target=action;
          current.focus();
          current.classList.add('listening');
          current.textContent='按下新键…';
          info.textContent='按 Esc 取消录入';
        };
        row.append(el('span','',name),b);list.append(row);
      }
      const extra=el('div','keyrow');
      extra.append('关闭面板 / 退出全屏 / 返回',el('kbd','','Esc'));list.append(extra);
    }else{
      for(const [name,k] of pages[next]){
        const row=el('div','keyrow');
        row.append(name,el('kbd','',k));list.append(row);
      }
    }
  }
  for(const [id,title] of Object.entries(category)){
    const b=byId[id]=button(title,'quiet');
    b.onclick=()=>draw(id);
    tabs.append(b);
  }
  fallback.onclick=()=>{Object.assign(pending,defaults());draw('player');};
  draw(initial in category ? initial : 'library');
  const capture=e=>{
    if(!target)return;
    e.preventDefault();e.stopImmediatePropagation();
    if(e.key==='Escape'){draw('player');return;}
    if(e.repeat || ['Shift','Control','Alt','Meta'].includes(e.key))return;
    const token=keyToken(e);
    const existing=resolveKey(pending,token);
    if(existing && existing!==target){
      info.classList.add('warning');
      info.textContent='该键已用于“'+actions[existing][0]+'”，请换一个。';
    }else if(!validKey(token)){
      info.classList.add('warning');
      info.textContent='这是系统或固定备用键，请改用其他按键。';
    }else{
      const old=target;
      pending[target]=token;
      draw('player');
      list.querySelector('[data-bind="'+old+'"]').focus();
    }
  };
  try {
    return await dialog({title:'快捷键',wide:true,body,ok:'保存设置',setup:({footer})=>{
      footer.prepend(fallback);
      window.addEventListener('keydown',capture,true);
      dispose=()=>window.removeEventListener('keydown',capture,true);
    },accept:()=>{if(target)throw Error('请完成按键录入，或按 Esc 取消录入');return pending;}});
  } finally {dispose?.();}
}
