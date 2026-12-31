// The original footage sits under the text. Preview: the video tag plays on its own, and is only pulled back when it drifts. On export: captured from per-frame images to be exactly precise.
const SourceFilm=(()=>{const v=document.getElementById('v'),c=document.getElementById('cv'),x=c.getContext('2d');let T=0,last=-1,clock=0,timer=0,hasStills=null;v.muted=true;if(!window.__twExport)v.src='footage.mp4'
v.addEventListener('seeked',()=>{if(!window.__twRecord)paint(v,v.videoWidth||16,v.videoHeight||9)})  // background frame, so it is never black while the video has not yet shown
const ready=new Promise(r=>v.readyState>1?r():(v.addEventListener('loadeddata',r,{once:true}),setTimeout(r,8000))),frame=()=>Math.floor(T*30+.02)
const seek=t=>{if(Math.abs(v.currentTime-t)>.004)v.currentTime=t}
v.addEventListener('loadeddata',()=>{if(!window.__twRecord)seek(frame()/30+.012)})  // WebKit only draws the first frame after a seek
const at=t=>{T=t;if(window.__twRecord)return;const n=performance.now(),d=t-last,running=d>0&&d<.25&&n-clock<250;last=t;clock=n;clearTimeout(timer)
 if(running){if(v.paused)v.play().catch(()=>{});if(Math.abs(v.currentTime-t)>.14)v.currentTime=t+.03}else{v.pause();seek(frame()/30+.012)}
 timer=setTimeout(()=>{v.pause();seek(frame()/30+.012)},160)}
const still=n=>new Promise((r,k)=>{const i=new Image(),h=setTimeout(()=>{i.src='';k(0)},4000);i.onload=()=>{clearTimeout(h);r(i)};i.onerror=()=>{clearTimeout(h);r(null)};i.src=window.__twFrame?'data:image/jpeg;base64,'+__twFrame:'frames/'+String(n).padStart(5,'0')+'.jpg'})
const getStill=async n=>{for(let k=0;k<4;k++)try{return await still(n)}catch{}throw Error('frame '+n+' does not open')}
const paint=(g,w,h)=>{const k=Math.max(c.width/w,c.height/h);x.drawImage(g,(c.width-w*k)/2,(c.height-h*k)/2,w*k,h*k)}
// A seek ends before its frame can be drawn, and the first frame of a page can take a second: drawn too early it is black. So wait until the browser reports the frame
let reports=!!v.requestVideoFrameCallback
const rest=ms=>new Promise(r=>setTimeout(r,ms))
const showAt=async t=>{for(let k=0;k<3;k++){let shown=!reports,over=false;const t0=performance.now(),watch=(_,f)=>{if(Math.abs(f.mediaTime-t)<.1)shown=true;else if(!over)v.requestVideoFrameCallback(watch)}
 if(reports)v.requestVideoFrameCallback(watch);const sought=new Promise(r=>v.addEventListener('seeked',r,{once:true}));v.currentTime=t+k*.001;await Promise.race([sought,rest(4000)])
 while((!shown||v.seeking)&&performance.now()-t0<4000)await rest(10);over=true;if(shown&&!v.seeking)break;if(!v.seeking)reports=false}
 await rest(30)}
window.__twWait=async()=>{window.__twRecord=1;v.style.visibility='hidden';v.pause();if(hasStills===null)hasStills=!!(await getStill(1))
 if(hasStills){const i=await getStill(frame()+1);if(i)paint(i,i.naturalWidth,i.naturalHeight);return}
 await ready;await showAt(frame()/30+.012);paint(v,v.videoWidth||16,v.videoHeight||9)}
return{at}})()
