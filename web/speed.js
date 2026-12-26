// All speeds are in characters per minute. Input timing is independent of
// Windows key repeat, the display's refresh rate and the mirror's frame rate.
export const SPEED=Object.freeze({
  min:2, max:700, initial:220, step:10,
  delay:280, ramp:1500, slow:36, fast:150, tau:1/15,
});

export function limitSpeed(value){
  return Number.isFinite(value)
    ? Math.min(SPEED.max,Math.max(SPEED.min,Math.round(value)))
    : SPEED.initial;
}

// Integrate a smoothstep from 36 to 150 units/s, then keep the final slope.
// Round the distance, not the signed result, to keep +/- exactly symmetric.
export function heldSpeed(start,direction,elapsedMs){
  const {delay,ramp,slow,fast,step}=SPEED;
  const t=Math.max(0,elapsedMs-delay)/ramp;
  const integral=t<1 ? t*t*t*(1-t/2) : t-.5;
  const extra=(slow*t+(fast-slow)*integral)*ramp/1000;
  return limitSpeed(start+direction*(step+Math.round(extra)));
}

// Follow a new setting without a jump or overshoot (95% in 200 ms).
// Integrate over the frame so movement is consistent on slow displays too.
export function followSpeed(rate,target,seconds){
  if(rate===target || seconds<=0)return {rate,area:rate*Math.max(0,seconds)};
  const difference=rate-target;
  const k=Math.exp(-seconds/SPEED.tau);
  const area=target*seconds+difference*SPEED.tau*(1-k);
  return {rate:Math.abs(difference*k)<.001?target:target+difference*k,area};
}

// Each text block has a fraction of the reading time (part) and a pixel span.
// Blend time per pixel across a boundary. The integrated correction vanishes
// at both edges, so we keep the same total reading time and a monotone clock.
export function bandPace(bands,index,y,radius){
  const band=bands[index];
  const local=Math.max(0,Math.min(y-band.y,band.span));
  let density=band.part/band.span;
  let elapsed=band.start+local*density;
  const left=local<band.span/2;
  const neighbor=bands[index+(left?-1:1)];
  if(neighbor){
    const width=Math.min(radius,band.span/2,neighbor.span/2);
    const gap=left?local:band.span-local;
    if(gap<width){
      const t=(1-gap/width)/2;
      const delta=neighbor.part/neighbor.span-density;
      elapsed+=(left?-1:1)*delta*width*t*t*t*(2-t);
      density+=delta*t*t*(3-2*t);
    }
  }
  return {scale:1/density,left:Math.max(0,Math.min(1,1-elapsed))};
}
