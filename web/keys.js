// Physical-key mapping shared by the controller and its output window.
import {SPEED} from './speed.js';

export const actions = {
  toggle:['播放 / 暂停','Space'], up:['向上滚动 · 长按加速','ArrowUp'],
  down:['向下滚动 · 长按加速','ArrowDown'], slower:['减速 −'+SPEED.step+' 字/分 · 可长按','Minus'],
  faster:['加速 +'+SPEED.step+' 字/分 · 可长按','Equal'], reset:['回到开头','KeyR'],
  prev:['上一段','ArrowLeft'], next:['下一段','ArrowRight'],
  pageUp:['向上翻页','PageUp'],pageDown:['向下翻页','PageDown'],
  end:['到达末尾','End'], edit:['编辑当前稿','KeyE'],
  mirror:['开关镜像','KeyM'], hflip:['镜像水平翻转','KeyH'],
  vflip:['镜像垂直翻转','KeyV'],full:['主屏全屏','F11'],
  screenFull:['镜像全屏','Shift+F11'], panel:['显示 / 隐藏控制栏','F1'],
  guide:['开关引导框','F2'], settings:['播放设置','KeyS'],
  larger:['增大字号','BracketRight'],smaller:['减小字号','BracketLeft'],
  help:['查看快捷键','Slash'],
};
const labels={
  Space:'空格',Numpad0:'小键盘 0',NumpadAdd:'小键盘 +',NumpadSubtract:'小键盘 −',
  Equal:'+',Minus:'−',ArrowDown:'↓',ArrowUp:'↑',ArrowLeft:'←',ArrowRight:'→',
  BracketLeft:'[',BracketRight:']',Slash:'/',Backslash:'\\',Period:'.',Comma:',',
  Semicolon:'；',Quote:"'",Backquote:'\x60',
};
// A physical clicker may emit Insert with NumLock off, but code remains Numpad0.
// Dedicated Insert and number-row 0 keep their normal meaning.
const fixed={Numpad0:'toggle',NumpadAdd:'faster',NumpadSubtract:'slower',Home:'reset'};
export function label(code) {
  return code.split('+').map(k=>labels[k]||k.replace(/^Key|^Digit/,'').replace('Numpad','小键盘 ')).join(' + ');
}
export const defaults=()=>Object.fromEntries(Object.entries(actions).map(([a,[,k]])=>[a,k]));
export function validKey(chord) {
  return /^(Shift\+)?(Key[A-Z]|Digit[0-9]|F([1-9]|1[012])|Arrow(Up|Down|Left|Right)|End|PageUp|PageDown|Space|Equal|Minus|BracketLeft|BracketRight|Comma|Period|Backslash|Semicolon|Slash|Quote|Backquote|Numpad([1-9]|Decimal|Multiply|Divide))$/.test(chord) &&
    !['Shift+Equal','Shift+Slash','Shift+F10'].includes(chord);
}
export function loadKeys(saved) {
  const result=defaults();
  if(!saved||typeof saved!=='object')return result;
  for (const action of Object.keys(result)) if(validKey(saved[action]))result[action]=saved[action];
  return new Set(Object.values(result)).size===Object.keys(actions).length?result:defaults();
}
export function keyToken(e){
  if(e.ctrlKey || e.altKey || e.metaKey || e.isComposing || e.keyCode===229)return '';
  if(e.code==='Equal' || e.code==='Slash')return e.code;
  if(e.code==='Numpad0' && !e.shiftKey)return 'Numpad0';
  return (e.shiftKey?'Shift+':'')+(e.code || '');
}
export function resolveKey(keys,token) {
  if(!token)return null;
  return fixed[token] || Object.keys(keys).find(k=>keys[k]===token) || null;
}
export const isTyping=n=>!!(n?.isContentEditable || n?.closest?.('textarea,select,input:not([type=range]):not([type=checkbox]),[role="textbox"]'));
export function describe(keys,action){
  return [label(keys[action]),...Object.keys(fixed).filter(c=>fixed[c]===action).map(label)].join(' / ');
}
export function keyboardEvent(e){
  const token=keyToken(e);
  return {token,code:e.code,escape:e.key==='Escape'&&!e.isComposing&&e.keyCode!==229&&!e.ctrlKey&&!e.metaKey&&!e.altKey,repeat:e.repeat};
}
