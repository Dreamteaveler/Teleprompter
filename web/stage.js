// Lay out once in the main screen's logical pixels. The second screen scales
// that exact rectangle around its centre, keeping line breaks identical.
import {cleanHtml,ensureCleaner,renderMath,readings} from './rich.js';
import {bandPace} from './speed.js';
export const clamp=(n,min,max)=>Math.min(max,Math.max(min,n));

export function createStage(host,mirror=false){
  const wrapper=document.createElement('div');
  wrapper.className='viewport';
  wrapper.innerHTML='<div class="stage"><article class="stage-script rich"></article>'+
    '<div class="stage-guide"><i></i><i></i></div></div>';
  host.prepend(wrapper);
  const stage=wrapper.firstElementChild, article=stage.firstElementChild, guide=stage.lastElementChild;
  let layoutData=null,top=0,distance=0,offset=0,sections=[];
  const fit=()=>{
    if(!layoutData)return;
    const {w,h,hflip,vflip}=layoutData;
    const scale=mirror ? Math.min(wrapper.clientWidth/w,wrapper.clientHeight/h) : 1;
    stage.style.transform='translate(-50%,-50%) scale('+(mirror&&hflip?-scale:scale)+','+(mirror&&vflip?-scale:scale)+')';
  };
  function position(y){
    if(!Number.isFinite(y))return;
    offset=clamp(y,0,distance);
    article.style.transform='translate3d(0,'+(top-offset).toFixed(3)+'px,0)';
  }
  let geometry='',description=[],bands=[],firstLine=0,contentHeight=0;
  // Measure positions only when text, scale, or line wrapping changes. Moving
  // the guide or flipping an output never re-renders KaTeX or relays out tables.
  function measure(size,line,inner){
    const allTables=[...article.querySelectorAll('table')];
    for(const table of allTables){
      const cols=Math.max(1,...[...table.rows].slice(0,150).map(r=>[...r.cells].reduce((a,c)=>a+c.colSpan,0)));
      table.style.fontSize=clamp(inner/(cols*5.3),Math.min(size,16),size*.84)+'px';
    }
    const formulas=[...article.querySelectorAll('[data-tex]')];
    for(const node of formulas)node.style.zoom='1';
    article.classList.add('measuring');
    const measures=formulas.map(node=>{
      const cell=node.closest('td,th');
      const column=cell?cell.clientWidth-parseFloat(getComputedStyle(cell).fontSize):inner;
      return clamp((column-3)/Math.max(1,node.scrollWidth),.08,1);
    });
    article.classList.remove('measuring');
    formulas.forEach((node,i)=>{if(measures[i]<.998)node.style.zoom=String(measures[i]);});
    const first=article.firstElementChild;
    firstLine=first?Math.min(first.offsetHeight,parseFloat(getComputedStyle(first).lineHeight)||size*line):size*line;
    contentHeight=article.offsetHeight;
    for(const d of description)d.y=d.node.offsetTop;
  }
  function buildBands(center){
    const lines=[];
    for(const d of description){
      const y=clamp(d.y+top-center+firstLine/2,0,distance);
      if(lines.length && (y<=lines.at(-1).y+1||y>=distance-1))lines.at(-1).weight+=d.weight;
      else lines.push({y,weight:d.weight,key:d.key});
    }
    if(lines.length && lines[0].y>0)lines[0].y=0;
    if(!lines.length)lines.push({y:0,key:'',weight:1});
    const total=Math.max(1,lines.reduce((sum,d)=>sum+d.weight,0));
    let running=0;
    for(let i=0;i<lines.length;i++){
      const d=lines[i];
      d.span=Math.max(1,(lines[i+1]?.y??distance)-d.y);
      // Blend local text density with the overall pace. This leaves time for
      // figures while avoiding abrupt jumps on headings and very short lines.
      d.part=.58*d.weight/total+.42*d.span/Math.max(distance,1);
      d.start=running;
      running+=d.part;
    }
    bands=lines;
    sections=[...new Set([...bands.map(b=>b.y),distance])];
  }
  function indexAt(y){
    let lo=0,hi=bands.length;
    while(lo+1<hi){const mid=(lo+hi)>>1;if(bands[mid].y<=y)lo=mid;else hi=mid;}
    return lo;
  }
  function anchor(){
    if(!bands.length)return null;
    const i=indexAt(offset),b=bands[i];
    return {i,key:b.key,prev:bands[i-1]?.key,next:bands[i+1]?.key,part:(offset-b.y)/b.span};
  }
  function anchorPosition(mark){
    if(!mark||!bands.length)return offset;
    const candidates=bands.map((b,i)=>i).filter(i=>bands[i].key===mark.key);
    let index=candidates.sort((a,b)=>Math.abs(a-mark.i)-Math.abs(b-mark.i))[0];
    if(index==null && mark.prev){
      const prev=bands.findIndex(b=>b.key===mark.prev);
      if(prev>=0)index=prev+1;
    }
    if(index==null && mark.next){
      const next=bands.findIndex(b=>b.key===mark.next);
      if(next>0)index=next-1;
    }
    const b=bands[clamp(index??mark.i,0,bands.length-1)];
    return b.y+b.span*mark.part;
  }
  function pace(y=offset){
    if(!bands.length||!distance)return {scale:0,left:0};
    return bandPace(bands,indexAt(y),y,layoutData.size*layoutData.line);
  }
  function advance(fraction){
    if(!fraction)return;
    // Sample the middle of this step as the local density changes.
    const mid=offset+pace().scale*fraction/2;
    position(offset+pace(mid).scale*fraction);
  }
  let lastBase=0;
  function layout(options){
    layoutData=options;
    const {w,h,size,margin,line,guideY,opacity,showGuide,font,theme}=options;
    stage.dataset.theme=theme;
    stage.dataset.font=font;
    stage.style.width=w+'px';stage.style.height=h+'px';
    article.style.fontSize=size+'px';
    article.style.lineHeight=line;
    article.style.paddingInline=margin+'%';
    stage.style.setProperty('--photo-height',Math.round(h*.64)+'px');
    const center=h*guideY;
    const rowHeight=size*line;
    const zone=Math.min(rowHeight*1.07,h*.5);
    guide.hidden=!showGuide;
    guide.style.top=(center-zone/2)+'px';
    guide.style.height=zone+'px';
    guide.style.opacity=opacity/100;
    fit();
    const inner=w*(1-2*margin/100);
    const signature=[w,h,size,line,margin,font].join('/');
    const recalc=geometry!==signature;
    if(recalc){
      measure(size,line,inner);
      geometry=signature;
    }
    top=Math.max(0,center-firstLine/2);
    distance=Math.max(0,top+contentHeight-center-rowHeight*.35);
    if(recalc||Math.abs(lastBase-(top-center))>.1 || !bands.length){buildBands(center);lastBase=top-center;}
    position(offset);
    return distance;
  }
  return {
    article,guide,wrapper,layout,fit,position,anchor,anchorPosition,pace,advance,
    get max(){return distance;},
    get y(){return offset;},
    section(dir){
      return dir>0 ? sections.find(t=>t>offset+3)??distance : sections.findLast(t=>t<offset-3)??0;
    },
    async load(html){
      await ensureCleaner();
      article.innerHTML=cleanHtml(html);
      // Preserve text emphasis while keeping dark inks legible on black.
      for(const n of article.querySelectorAll('font[color],[style]')){
        // A shaded Word paragraph or table is a page style, not an inline cue.
        // Strip it only in this disposable stage, never in the stored document.
        if(n.style.backgroundColor && (!n.matches('span,font,b,i,strong,em,u,s,small,sub,sup,mark,code') ||
            /^(transparent|rgba\(.+, 0\))$/i.test(n.style.backgroundColor))){
          n.style.removeProperty('background-color');
        }
        const ink=n.style.color || n.getAttribute('color');
        if(ink && /^(windowtext|canvastext|currentcolor|inherit|initial|unset)$/i.test(ink)){
          n.style.removeProperty('color');n.removeAttribute('color');
        }else if(ink){
          n.classList.add('script-ink');
          n.style.setProperty('--ink-original',ink);
        }
      }
      geometry='';
      let inline=null;
      for(const n of [...article.childNodes]){
        if(n.nodeType===1 && n.matches('p,div,ul,ol,h1,h2,h3,h4,h5,h6,table,blockquote,pre,img,hr'))inline=null;
        else{
          if(!inline){inline=document.createElement('p');article.insertBefore(inline,n);}
          inline.append(n);
        }
      }
      description=[...article.children].map(node=>{
        const text=node.textContent.trim();
        const pics=node.matches('img')?1:node.querySelectorAll('img').length;
        const weight=Math.max(1,readings(text)+pics*16);
        return {node,key:node.tagName+':'+(text.slice(0,100)||node.getAttribute('alt')||''),weight,y:0};
      });
      const bad=await renderMath(article);
      const pics=[...article.querySelectorAll('img')];
      await Promise.allSettled(pics.map(img=>img.decode()));
      let missing=0;
      for(const img of pics)if(!img.naturalWidth){
        const mark=document.createElement('mark');mark.textContent='〔插图无法解码〕';
        img.replaceWith(mark);missing++;
      }
      await document.fonts.ready;
      return {bad,missing,images:pics.length};
    },
    clear(){
      article.replaceChildren();layoutData=null;geometry='';description=[];bands=[];sections=[];top=offset=distance=0;
    }
  };
}
