import {send,on} from './bridge.js';
import {createStage} from './stage.js';
import {keyboardEvent} from './keys.js';
import {followSpeed} from './speed.js';

const stage=createStage(document.querySelector('#mirror'),true);
let seq=0,ready=false,frame={y:0,rate:0},raf=0,layout=null;
function draw(){
  raf=0;
  if(!ready)return;
  const delay=Math.max(0,Math.min(100,Date.now()-frame.time));
  const drift=followSpeed(frame.rate,frame.target,delay/1000);
  stage.position(frame.y+drift.area);
  if(frame.rate)raf=requestAnimationFrame(draw);
}
function display(){
  cancelAnimationFrame(raf);
  draw();
}
on('load',async msg=>{
  const version=++seq;
  ready=false;layout=msg.layout;frame=msg.frame;
  try {
    await stage.load(msg.html);
    if(version!==seq)return;
    stage.layout(layout);ready=true;display();
    send('mirrorPainted');
  } catch(e) {send('remote',{action:'error',message:e.message});}
});
on('layout',msg=>{
  layout=msg.layout;frame=msg.frame;
  if(ready){stage.layout(layout);display();}
});
on('frame',msg=>{frame=msg.frame;display();});
window.addEventListener('resize',stage.fit);
window.addEventListener('keydown',e=>{
  const data=keyboardEvent(e);
  if(!data.token&&!data.escape)return;
  e.preventDefault();
  send('remote',{action:'keydown',...data});
},true);
// A held scroll or speed key may be released with different modifiers or with an IME
// active. End that hold by physical code even when keydown would be ignored.
window.addEventListener('keyup',e=>{
  if(e.code)send('remote',{action:'keyup',code:e.code});
},true);
window.addEventListener('blur',()=>send('remote',{action:'blur'}));
window.addEventListener('wheel',e=>{
  e.preventDefault();send('remote',{action:'wheel',dy:e.deltaY});
},{passive:false});
window.addEventListener('dblclick',()=>send('remote',{action:'full'}));
send('mirrorReady');
