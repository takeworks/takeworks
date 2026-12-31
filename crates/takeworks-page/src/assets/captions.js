// Word-timed caption styles. Everything is a pure function of t, so preview, seeking and export match. Hand-edited text is split again on the fly.
const WordCaptions=(()=>{const K=document.body.dataset.twCaptions,k=v=>Math.max(0,Math.min(1,v)),em=v=>1-(1-k(v))**3,L=[...document.querySelectorAll('.cap')].map(e=>({e,a:+e.dataset.start,z:+e.dataset.start+ +e.dataset.duration,T:JSON.parse(e.dataset.w||'[]')}));let T=0,loaded=0
const split=o=>{const s=o.e.querySelector('.tw-words');if(o.c===s.textContent&&o.W[0]?.isConnected&&o.v===loaded)return
 const c=s.textContent;s.__twT??=c.trim().slice(0,60);s.textContent='';o.W=[];for(const x of c.split(/(\s+)/)){if(!x)continue;if(/^\s/.test(x)){s.append(x);continue}const w=document.createElement('span');w.className='tw-word';w.textContent=x;s.append(w);o.W.push(w)}
 const n=o.W.length,q=o.T;o.G=n===q.length?q:o.W.map((_,i)=>o.a+((q.at(-1)??o.z-.3)-o.a)*i/Math.max(1,n));o.c=s.textContent;o.v=loaded
 if(K==='block'){const W=s.clientWidth,C=+o.e.dataset.twHeight,Z=o.W.map(w=>{w.style.fontSize='100px';return Math.min(C*.62,100*W/Math.max(1,w.offsetWidth))}),h=Math.min(1,C/(Z.reduce((a,b)=>a+b,0)));o.W.forEach((w,i)=>w.style.fontSize=Z[i]*h+'px')
  const d=[...o.W].sort((a,b)=>b.textContent.length-a.textContent.length)[0];o.W.forEach(w=>w.classList.toggle('tw-longest',w===d&&n>1))}}
const DRAW={
 jump(o,t,i){const b=o.e.querySelector('.o'),w=o.W[Math.max(0,i)],r=o.W[i-1],p=em((t-o.G[i])/.14),c=r&&r.offsetTop===w.offsetTop,m=(a,z)=>c?a+(z-a)*p:z;o.W.forEach((x,j)=>x.classList.toggle('on',p>.55?j===i:j===i-1&&!!c))
  b.style.cssText=`left:${m(r?.offsetLeft,w.offsetLeft)}px;top:${w.offsetTop}px;width:${m(r?.offsetWidth,w.offsetWidth)}px;height:${w.offsetHeight}px;opacity:${i<0?0:1};transform:scale(${c?1:.86+.14*p})`},
 light(o,t,i){o.W.forEach((w,j)=>{const p=k((t-o.G[j])/.18),z=o.G[j+1]??o.z;w.style.opacity=.42+.58*p;w.style.backgroundSize=`${j===i?100*em((t-o.G[j])/Math.max(.15,(z-o.G[j])*.8)):0}% .075em`})},
 block(o,t){o.W.forEach((w,j)=>{const p=em((t-o.G[j]+.03)/.17);w.style.opacity=p;w.style.transform=`translateY(${(1-p)*.32}em)`})},
 paper(o,t){const R=[-2.2,1.5,-1,2.4,-1.7,.9];o.W.forEach((w,j)=>{const p=em((t-o.G[j]+.03)/.16);w.style.opacity=k(p*2);w.style.transform=`rotate(${R[(j+L.indexOf(o))%6]}deg) scale(${.8+.2*p}) translateY(${(1-p)*18}px)`})},
 film(o,t){o.e.querySelector('.tw-words').style.opacity=k((t-o.a)/.16)}}
const at=t=>{T=t;for(const o of L){if(t<o.a-.01||t>=o.z)continue;split(o);let i=-1;o.G.forEach((g,j)=>{if(t>=g-.02)i=j});DRAW[K]?.(o,t,i)}}
const ready=Promise.all([...document.fonts].map(f=>f.load().catch(()=>{}))).then(()=>{loaded++;at(T)}),g=window.__twWait
window.__twWait=async()=>{await ready;at(T);if(g)await g()}
return{at}})()
