import {call,send,on} from './bridge.js';
import {toast,guard,report,modal,formatTime} from './ui.js';
import {describe,resolveKey,keyboardEvent,isTyping,loadKeys} from './keys.js';
import {icon} from './icons.js';
import {createStage,clamp} from './stage.js';
import {SPEED,limitSpeed,heldSpeed,followSpeed} from './speed.js';

const sliders={
  speed:['速度',SPEED.min,SPEED.max,1,' 字/分'], size:['字号',24,250,2,' px'], line:['行距',1,3,.05,' 倍'],
  margin:['左右边距',0,40,1,'%'], opacity:['引导框透明度',0,100,1,'%'],
  guideY:['引导框位置',10,86,1,'%'],
};
const switches={showGuide:'显示引导框',mirror:'镜像输出',hflip:'水平翻转',vflip:'垂直翻转',screenFull:'镜像全屏'};
const names={
  back:['返回稿库','back'],edit:['编辑','edit'],reset:['从头开始','reset'],toggle:['播放','play'],
  slower:['减速','minus'],faster:['加速','plus'],smaller:['减小字号','smaller'],larger:['增大字号','larger'],
  guide:['引导框','guide'],mirror:['镜像输出','screen'],screenFull:['镜像全屏','screenFull'],
  full:['主屏全屏','full'],settings:['控制面板','settings'],help:['快捷键','key'],panel:['隐藏控制栏','panel'],
};
function control(action,text=false){
  const [title,glyph]=names[action];
  return '<button type="button" class="p-btn p-'+action+'" data-action="'+action+'" aria-label="'+title+'">'+icon(glyph,action==='toggle'?23:19)+(text?'<span>'+title+'</span>':'')+'</button>';
}
export const initialPrefs={
  speed:SPEED.initial,size:76,line:1.5,margin:9,opacity:75,guideY:36,
  showGuide:true,mirror:false,hflip:true,vflip:false,screenFull:false,
  theme:'white',font:'mix',editorZoom:22,
};
export function preferences(saved={}){
  const p={...initialPrefs};
  for(const [k,[,lo,hi]] of Object.entries(sliders))if(Number.isFinite(saved[k]))p[k]=clamp(saved[k],lo,hi);
  for(const k in switches) if(typeof saved[k]==='boolean')p[k]=saved[k];
  if(['white','warm','yellow'].includes(saved.theme))p.theme=saved.theme;
  if(['mix','sans','serif'].includes(saved.font))p.font=saved.font;
  if(Number.isFinite(saved.editorZoom))p.editorZoom=clamp(saved.editorZoom,14,44);
  p.speed=limitSpeed(p.speed);
  p.keys=loadKeys(saved.keys);
  return p;
}
function slider(key){
  const [label,min,max,step]=sliders[key];
  return '<label class="p-slider"><span>'+label+'</span><input type="range" min="'+min+'" max="'+max+'" step="'+step+'" data-option="'+key+'"><output></output></label>';
}
function switchRow(key){
  const action=key==='showGuide'?'guide':key;
  return '<label class="p-switch"><span>'+switches[key]+'</span><kbd aria-hidden="true" data-key="'+action+'"></kbd><input type="checkbox" data-option="'+key+'"></label>';
}
function drawerHTML(){
  return '<section class="p-drawer" id="p-controls" hidden aria-label="控制面板">'+
    '<header><strong>控制面板</strong>'+
      '<label>字体<select data-option="font"><option value="mix">中文黑体 / 英文衬线</option><option value="sans">无衬线</option><option value="serif">宋体</option></select></label>'+
      '<label>字色<select data-option="theme"><option value="white">黑底白字</option><option value="warm">暖白</option><option value="yellow">浅黄</option></select></label>'+
      '<button type="button" id="p-defaults">恢复默认</button><button type="button" class="p-btn" data-action="settings" aria-label="收起控制面板">'+icon('close')+'</button></header>'+
    '<div class="p-setbody">'+
      '<div class="p-group"><strong>播放与排版</strong>'+slider('speed')+slider('size')+slider('line')+'</div>'+
      '<div class="p-group">'+switchRow('showGuide')+slider('guideY')+slider('opacity')+slider('margin')+'</div>'+
      '<div class="p-group">'+switchRow('mirror')+switchRow('screenFull')+switchRow('hflip')+switchRow('vflip')+'</div>'+
    '</div></section>';
}
function controlsHTML(){
  return '<header class="p-header">'+control('back',true)+'<span class="p-title"></span><span class="p-flag"></span>'+control('edit',true)+control('help')+control('panel')+'</header>'+
    '<div class="p-bottom"><div class="p-seekrow"><span id="p-progress">0%</span><input type="range" id="p-seek" min="0" max="10000" step="1" value="0" aria-label="播放进度"><span id="p-left">00:00</span></div>'+
      '<div class="p-actions">'+
        '<div class="p-grp p-play">'+control('toggle')+control('reset')+'</div><span class="p-sep" aria-hidden="true"></span>'+
        '<div class="p-grp p-pill p-speed" role="group" aria-label="速度">'+control('slower')+'<button type="button" class="p-rate" data-action="settings"><b></b><small>字/分</small></button>'+control('faster')+'</div>'+
        '<div class="p-grp p-pill p-fontsize" role="group" aria-label="字号">'+control('smaller')+'<span class="p-size"></span>'+control('larger')+'</div><span class="p-sep" aria-hidden="true"></span>'+
        control('guide',true)+'<i class="p-gap" aria-hidden="true"></i>'+
        '<div class="p-grp p-screens" role="group" aria-label="屏幕与输出">'+control('full',true)+control('mirror',true)+control('screenFull',true)+'</div><span class="p-sep" aria-hidden="true"></span>'+
        control('settings',true)+
      '</div>'+drawerHTML()+'</div>'+
    '<button type="button" hidden class="p-reveal p-btn" aria-label="显示控制栏" data-action="panel">'+icon('panel')+'</button>';
}

export function createPlayer(root,api){
  const p=api.prefs;
  root.innerHTML=controlsHTML();
  const $=s=>root.querySelector(s);
  const stage=createStage(root);
  const seek=$('#p-seek'), settings=$('.p-drawer');
  let doc=null,loaded=false,playing=false,full=false,panel=true,output=false,ready=false,editing=false;
  let words=1,raf=0,prevTime=0,lastUI=0,lastSync=0,lastWrite=0,lastRatio=-1;
  let hold=null,drag=false,hideTimer,layoutId,layoutCache=null,loading=false,progressTimer,editAnchor;
  const ratio=()=>stage.max?stage.y/stage.max:0;
  const speedLabel=$('.p-rate b'), speedSlider=$('[data-option=speed]');
  speedSlider.title='选中后按 ← 或 →，每次微调 1 字/分';
  let actual=p.speed,speedPress=null;
  const frame=()=>{
    const px=playing&&!hold?stage.pace().scale/(60*words):0;
    return {y:stage.y,rate:px*actual,target:px*p.speed,time:Date.now()};
  };
  const sendMirror=payload=>{if(output&&ready)send('mirrorSend',payload);};
  const sync=()=>sendMirror({type:'frame',frame:frame()});
  const applyLayout=(progress=ratio(),emit=true)=>{
    if(!loaded || root.hidden)return;
    const {size,line,hflip,vflip,font,theme,showGuide,margin,opacity}=p;
    const layout={w:stage.wrapper.clientWidth,h:stage.wrapper.clientHeight,size,line,hflip,vflip,font,theme,showGuide,margin,opacity,guideY:p.guideY/100};
    if(!layout.w||!layout.h)return;
    layoutCache=layout;
    stage.layout(layout);stage.position(stage.max*progress);
    if(emit)sendMirror({type:'layout',layout,frame:frame()});
    updateProgress();
  };
  const queueLayout=()=>{
    cancelAnimationFrame(layoutId);layoutId=requestAnimationFrame(()=>applyLayout());
  };
  function updateProgress(){
    const at=ratio();
    const flag=$('.p-flag');
    const state=playing?'提词中':at>=1?'已读完':'已暂停';
    if(flag.textContent!==state)flag.textContent=state;
    seek.value=String(Math.round(at*10000));
    seek.style.setProperty('--pct',at*100+'%');
    $('#p-progress').textContent=(at>=1?100:Math.min(99,Math.round(at*100)))+'%';
    $('#p-left').textContent='剩余 '+formatTime(stage.pace().left*60*words/p.speed);
  }
  async function persist(){
    if(!doc?.id||!loaded)return;
    const value=ratio();
    if(lastRatio===value)return;
    const current=doc;
    current.progress=value;
    await call('progress',{id:current.id,value});
    if(current===doc)lastRatio=value;
  }
  function refreshUI(){
    const btn=$('.p-toggle');
    const state=playing?'暂停':'播放';
    btn.innerHTML=icon(playing?'pause':'play',23);
    btn.setAttribute('aria-label',state);
    $('.p-rate b').textContent=p.speed;
    $('.p-size').textContent=p.size+' px';
    $('.p-flag').classList.toggle('live',playing);
    // Remember the preferred mode across closes, but show only live output.
    const checked={...p,mirror:output,screenFull:output&&p.screenFull};
    const titles={
      toggle:state,
      full:full?'退出主屏全屏':'主屏全屏',
      mirror:output?'关闭镜像输出':p.screenFull?'开启镜像输出（全屏）':'开启镜像输出',
      screenFull:checked.screenFull?'退出镜像全屏，保留镜像窗口':output?'镜像全屏':'打开镜像并全屏',
      settings:settings.hidden?'展开控制面板':'收起控制面板',
    };
    for(const [action,[label]] of Object.entries(names)){
      const b=$('.p-'+action);
      const hint=action==='slower'||action==='faster'?' · 每次 '+SPEED.step+' 字/分，长按连续调节':'';
      b.title=(titles[action]||label)+hint+'  '+(action==='back'?'Esc':describe(p.keys,action));
    }
    for(const [name,value] of [['mirror',output],['guide',p.showGuide],['full',full],['screenFull',checked.screenFull]]){
      const b=$('.p-'+name);
      if(b.getAttribute('aria-pressed')===String(value))continue;
      b.classList.toggle('on',value);
      b.setAttribute('aria-pressed',String(value));
      if(name==='full'||name==='screenFull'){
        b.querySelector('svg').outerHTML=icon(value?'shrink':names[name][1],19);
      }
    }
    $('.p-settings').classList.toggle('on',!settings.hidden);
    for(const b of root.querySelectorAll('.p-actions [data-action=settings]')){
      b.setAttribute('aria-expanded',String(!settings.hidden));
      b.setAttribute('aria-controls',settings.id);
    }
    $('.p-rate').title=$('.p-settings').title;
    for(const key of settings.querySelectorAll('[data-key]')){
      key.textContent=describe(p.keys,key.dataset.key);
    }
    for(const n of settings.querySelectorAll('[data-option]')){
      const k=n.dataset.option;
      if(n.type==='checkbox')n.checked=checked[k];
      else{
        n.value=String(p[k]);
        if(n.type==='range')n.nextElementSibling.textContent=p[k]+sliders[k][4];
      }
    }
    updateProgress();
  }
  function reveal(){
    clearTimeout(hideTimer);
    root.classList.remove('idle');
    $('.p-reveal').hidden=panel;
    if((full&&playing)||!panel)hideTimer=setTimeout(()=>{
      if(settings.hidden && !drag && !root.querySelector('.p-bottom:hover,.p-header:hover')){
        root.classList.add('idle');
      }
    },2400);
  }
  function setPanel(show){
    panel=show;
    root.classList.toggle('no-panel',!show);
    if(!show&&!settings.hidden){showSettings(false);return;}
    reveal();
  }
  function showSettings(open){
    if(open)setPanel(true);
    else speedSlider.blur();
    settings.hidden=!open;refreshUI();reveal();
  }
  function setSpeed(value){
    if(p.speed===value)return;
    p.speed=value;
    if(!playing||hold)actual=value;
    speedLabel.textContent=value;
    speedSlider.value=String(value);
    speedSlider.nextElementSibling.textContent=value+sliders.speed[4];
  }
  function tickSpeed(now,finish=false){
    const {start,dir,at}=speedPress;
    setSpeed(heldSpeed(start,dir,now-at));
    if(finish||p.speed===SPEED.min||p.speed===SPEED.max){
      speedPress=null;
      updateProgress();
      api.savePrefs();
    }
  }
  function pressSpeed(dir,code,source){
    const at=performance.now();
    speedPress={dir,code,source,at,start:p.speed};
    tickSpeed(at,!code);
    if(speedPress){updateProgress();startClock();}
  }
  function animate(now){
    raf=0;
    if(!loaded||editing||root.hidden)return;
    if(speedPress)tickSpeed(now);
    if(!playing&&!hold&&!speedPress)return;
    const dt=prevTime?clamp((now-prevTime)/1000,0,.1):0;
    prevTime=now;
    if(hold){
      const manual=Math.min(18,.55+Math.pow(Math.max(0,now-hold.at)/580,2.5))*p.size*p.line*hold.dir;
      stage.position(stage.y+manual*dt);
    }else if(playing){
      const {rate,area}=followSpeed(actual,p.speed,dt);
      actual=rate;
      stage.advance(area/(60*words));
      if(stage.y>=stage.max-.001){
        stage.position(stage.max);
        play(false);return;
      }
    }
    if(now-lastUI>85){updateProgress();lastUI=now;}
    if((playing||hold)&&output&&ready&&now-lastSync>(hold?15:42)){sync();lastSync=now;}
    if((playing||hold)&&now-lastWrite>5000){persist().catch(report);lastWrite=now;}
    raf=requestAnimationFrame(animate);
  }
  function startClock(){
    if(!raf){prevTime=0;raf=requestAnimationFrame(animate);}
  }
  function release(code,source){
    const matches=press=>press&&(!code||press.code===code)&&(!source||press.source===source);
    if(matches(speedPress))tickSpeed(performance.now(),true);
    if(matches(hold)){
      hold=null;sync();
      updateProgress();
      if(!playing)persist().catch(report);
    }
  }
  function play(on){
    release();
    if(on && stage.y>=stage.max-.01)stage.position(0);
    playing=on&&stage.max>0;
    actual=p.speed;
    prevTime=0;
    if(playing)startClock();
    else {cancelAnimationFrame(raf);raf=0;persist().catch(report);}
    sync();refreshUI();reveal();
  }
  function jump(y){
    stage.position(y);updateProgress();sync();
    clearTimeout(progressTimer);
    progressTimer=setTimeout(()=>persist().catch(report),650);
  }
  function toggleFull(on){
    full=on;send('fullscreen',{target:'main',on});refreshUI();reveal();
  }
  function setOutput(on,remember=true){
    if(remember){p.mirror=on;api.savePrefs();}
    if(on!==output){
      if(!on)release(null,'mirror');
      output=on;ready=false;
      if(on)send('mirrorOpen',{full:p.screenFull});
      else send('mirrorClose');
    }
    refreshUI();
  }
  function pushContent(){
    if(doc&&layoutCache)sendMirror({type:'load',html:doc.html,layout:layoutCache,frame:frame()});
  }
  function option(k,v){
    if(k==='mirror'){setOutput(v);return;}
    if(k==='speed'){
      speedPress=null;
      setSpeed(limitSpeed(+v));updateProgress();api.savePrefs();return;
    }
    if(sliders[k]){
      const [,min,max]=sliders[k];
      v=clamp(+v,min,max);
      v=Number(v.toFixed(2));
    }
    p[k]=v;
    if(k==='screenFull'){
      if(!output&&v){setOutput(true);return;}
      if(output)send('fullscreen',{target:'mirror',on:v});
    }else queueLayout();
    refreshUI();api.savePrefs();
  }
  async function leave(edit){
    if(editing||loading)return;
    play(false);showSettings(false);
    loading=true;
    try{
      await persist();
      if(edit){
        editing=true;
        editAnchor=stage.anchor();
        doc.progress=ratio();
        await api.edit({...doc});
      }else{
        if(full)toggleFull(false);
        if(output)setOutput(false,false);
        loaded=false;
        stage.clear();doc=null;
        await api.home();
      }
    }catch(e){editing=false;throw e;}
    finally{loading=false;}
  }
  function action(name,code='',source='main'){
    if(!loaded||editing||root.hidden||loading)return;
    switch(name){
      case 'escape':
        if(!settings.hidden)showSettings(false);
        else if(full)toggleFull(false);
        else if(!panel)setPanel(true);
        else guard(()=>leave(false))();
        break;
      case 'back':guard(()=>leave(false))();break;
      case 'edit':guard(()=>leave(true))();break;
      case 'toggle':play(!playing);break;
      case 'reset':play(false);jump(0);persist().catch(report);break;
      case 'end':play(false);jump(stage.max);persist().catch(report);break;
      case 'up':case 'down':{
        const dir=name==='up'?-1:1;
        hold={code,source,dir,at:performance.now()};
        jump(stage.y+dir*p.size*p.line*.34);
        startClock();break;
      }
      case 'prev':case 'next':jump(stage.section(name==='prev'?-1:1));break;
      case 'pageUp':case 'pageDown':jump(stage.y+(name==='pageUp'?-1:1)*root.clientHeight*.78);break;
      case 'slower':case 'faster':pressSpeed(name==='slower'?-1:1,code,source);break;
      case 'smaller':case 'larger':option('size',p.size+(name==='smaller'?-2:2));break;
      case 'guide':option('showGuide',!p.showGuide);break;
      case 'mirror':setOutput(!output);break;
      case 'screenFull':option('screenFull',!output||!p.screenFull);break;
      case 'hflip':case 'vflip':
        option(name,!p[name]);if(!output)toast('已调整镜像设置，打开镜像后生效');break;
      case 'settings':showSettings(settings.hidden);break;
      case 'panel':setPanel(!panel);break;
      case 'full':toggleFull(!full);break;
      case 'help':api.shortcuts();break;
    }
  }
  function keyData({token,escape,code,repeat},source='main'){
    const name=escape?'escape':resolveKey(p.keys,token);
    if(!name)return false;
    if(repeat&&!['larger','smaller','pageUp','pageDown'].includes(name))return true;
    action(name,code,source);
    return true;
  }
  function key(e){
    if(e.code==='Space'&&e.target?.matches?.('input[type=checkbox]'))return false;
    if(e.key==='Escape'&&CSS.supports('selector(:open)')&&e.target?.matches?.('select:open'))return false;
    if(e.key!=='Escape'&&isTyping(e.target)){
      if(e.target.matches('select')&&CSS.supports('selector(:open)')&&!e.target.matches(':open')&&e.key!=='Tab')e.target.blur();
      else return false;
    }
    if(e.target?.matches?.('input[type=range]')&&['ArrowUp','ArrowDown','ArrowLeft','ArrowRight','Home','End','PageDown','PageUp'].includes(e.key))return false;
    return keyData(keyboardEvent(e));
  }
  function wheel(dy){
    if(!loaded||editing||loading)return;
    jump(stage.y+clamp(dy,-root.clientHeight,root.clientHeight)*.84);
  }
  function changedRange(e){
    const input=e.target;
    if(input===seek)jump(Number(input.value)*stage.max/10000);
    else if(input.dataset.option)option(input.dataset.option,input.type==='checkbox'?input.checked:input.value);
  }
  // Capture keeps the release paired with its button even outside the control.
  root.addEventListener('pointerdown',e=>{
    const b=e.target.closest('.p-slower,.p-faster');
    if(!b||!e.isPrimary||e.button!==0)return;
    e.preventDefault();
    b.setPointerCapture(e.pointerId);
    action(b.dataset.action,'pointer:'+e.pointerId);
  });
  for(const event of ['pointerup','pointercancel','lostpointercapture']){
    root.addEventListener(event,e=>release('pointer:'+e.pointerId,'main'));
  }
  root.addEventListener('click',e=>{
    const b=e.target.closest('[data-action]');
    // Real pointer clicks already stepped on press. Enter and assistive clicks
    // have no pointerdown and still activate the button once.
    if(e.detail&&b?.matches('.p-slower,.p-faster'))return;
    if(b){action(b.dataset.action);if(e.detail)b.blur();}
    else if(!settings.hidden&&!settings.contains(e.target))showSettings(false);
  });
  root.addEventListener('input',changedRange);
  root.addEventListener('change',e=>{
    if(e.target===seek)persist().catch(report);
    // Clicking a switch label focuses the checkbox *after* pointerup. Leave
    // Space for playback unless the user navigated to the switch by keyboard.
    if(e.target.matches('select,input[type=checkbox]:not(:focus-visible)'))e.target.blur();
  });
  root.addEventListener('pointerup',e=>{
    // Keep the speed range focused for one-unit arrow adjustments after a drag.
    if(e.target!==speedSlider&&e.target.matches('input[type=range]'))e.target.blur();
  });
  root.addEventListener('pointermove',reveal);
  root.addEventListener('wheel',e=>{
    if(settings.contains(e.target))return;
    e.preventDefault();
    if(!e.ctrlKey)wheel(e.deltaY*(e.deltaMode===1?28:1));
  },{passive:false});
  stage.wrapper.addEventListener('dblclick',()=>action('full'));
  stage.guide.addEventListener('pointerdown',e=>{
    if(e.button!==0)return;
    e.preventDefault();drag=true;stage.guide.setPointerCapture(e.pointerId);
  });
  stage.guide.addEventListener('pointermove',e=>{
    if(drag)option('guideY',Math.round(100*e.clientY/root.clientHeight));
  });
  stage.guide.addEventListener('lostpointercapture',()=>{drag=false;});
  $('#p-defaults').onclick=()=>{
    speedPress=null;
    for(const key of Object.keys(sliders))p[key]=initialPrefs[key];
    if(!playing||hold)actual=p.speed;
    Object.assign(p,{theme:'white',font:'mix',showGuide:true,hflip:true,vflip:false});
    refreshUI();queueLayout();api.savePrefs();
  };
  window.addEventListener('resize',queueLayout);
  window.addEventListener('blur',()=>{drag=false;release(null,'main');});
  window.addEventListener('keyup',e=>{if(e.code)release(e.code,'main');},true);
  on('mirrorReady',()=>{
    if(output){ready=true;pushContent();}
  });
  on('fullscreenChanged',msg=>{
    if(msg.target==='main')full=msg.on;
    else if(output && ready && p.screenFull!==msg.on){p.screenFull=msg.on;api.savePrefs();}
    if(loaded)refreshUI();
  });
  on('mirrorClosed',msg=>{
    release(null,'mirror');
    output=false;ready=false;p.mirror=false;api.savePrefs();
    if(loaded)refreshUI();
    if(msg.error)toast(msg.error,'error');
  });
  on('remote',({data})=>{
    if(data.action==='blur')return release(null,'mirror');
    if(data.action==='keyup')return release(data.code,'mirror');
    if(!output)return;
    if(data.action==='error'){setOutput(false);toast(data.message,'error');return;}
    if(root.hidden||editing||!loaded||modal.open)return;
    if(data.action==='wheel')wheel(data.dy);
    if(data.action==='full')action('screenFull');
    if(data.action==='keydown'){
      if(data.escape&&p.screenFull)option('screenFull',false);
      else if(data.escape)setOutput(false);
      else {
        const name=resolveKey(p.keys,data.token);
        if(['edit','settings','panel','help'].includes(name))send('focusMain');
        keyData(data,'mirror');
      }
    }
  });
  return {
    async open(data){
      const returning=editing;
      editing=false;loaded=false;loading=true;playing=false;
      root.setAttribute('aria-busy','true');
      doc={...data};
      if(!returning){setPanel(true);settings.hidden=true;full=false;}
      lastRatio=-1;
      $('.p-title').textContent=doc.title;
      try{
        const {bad,missing,images}=await stage.load(doc.html);
        if(bad||missing)toast('正文有 '+bad+' 个公式显示原文，'+missing+' 张插图未能解码。请检查稿件。','error');
        words=Math.max(1,Number(doc.words)||[...stage.article.innerText].length)+images*16;
        loaded=true;
        const start=Number(doc.progress)||0;
        applyLayout(start>=.999&&!returning?0:start,false);
        if(returning && editAnchor)stage.position(stage.anchorPosition(editAnchor));
        editAnchor=null;
        refreshUI();
        // The reading surface is ready. Bookkeeping must not steal the first
        // Space or remote command on a slow portable/network drive.
        if(doc.id)call('opened',{id:doc.id}).catch(report);
        if(output&&ready)pushContent();
        else if(p.mirror&&!output)setOutput(true,false);
        reveal();
      }finally{loading=false;root.removeAttribute('aria-busy');}
    },
    key,refreshUI,release,persist,
    pause(){play(false);},
    get isLive(){return playing;},
    get full(){return full;}
  };
}
