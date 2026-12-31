// Whole looks for a cut video. Everything is a pure function of t, so preview, seeking and export match. Hand-edited text is split again on the fly.
const Look=(()=>{
const K=LOOK.look,D=document,clamp=v=>Math.max(0,Math.min(1,v)),out=v=>1-(1-clamp(v))**3,back=v=>{v=clamp(v)-1;return 1+2.2*v**3+1.2*v*v}
const read=e=>({e,a:+e.dataset.start,z:+e.dataset.start+ +e.dataset.duration,T:JSON.parse(e.dataset.w||'[]')})
const caps=[...D.querySelectorAll('.cap')].map(read),items=[...D.querySelectorAll('.lk')].map(read),key=o=>o.e.classList.contains('key')
let now=0,fonts=0
// a tall frame only has a strip above the head, a wide one has the space beside it
const TOP=innerHeight*(innerWidth/innerHeight<1.2?.115:.34)
// same number for the same moment, instead of Math.random
const dice=n=>{const x=Math.sin(n*127.1+11.7)*43758.5453;return x-Math.floor(x)}
const split=(o,s,name)=>{if(o.text===s.textContent&&o.W?.[0]?.isConnected&&o.v===fonts)return false
 const c=s.textContent;s.__twT??=c.trim().slice(0,60);s.textContent='';o.W=[]
 for(const x of c.split(/(\s+)/)){if(!x)continue;if(/^\s/.test(x)){s.append(' ');continue}const w=D.createElement('span');w.className=name;w.textContent=x;s.append(w);o.W.push(w)}
 const n=o.W.length,q=o.T;o.G=n===q.length?q:o.W.map((_,i)=>o.a+((q.at(-1)??o.z-.3)-o.a)*i/Math.max(1,n));o.text=s.textContent;o.v=fonts;return true}
// shrink text until it fits its box
const fit=(s,W,H)=>{s.style.fontSize='';let f=parseFloat(getComputedStyle(s).fontSize);for(let i=0;i<24;i++){const Q=[...s.querySelectorAll('.w')],wide=Math.max(...Q.map(w=>w.offsetLeft+w.offsetWidth))-Math.min(...Q.map(w=>w.offsetLeft));if(wide<=W&&s.offsetHeight<=H)break;f*=.93;s.style.fontSize=f+'px'}}
const word=(o,t)=>{let i=-1;o.G.forEach((g,j)=>{if(t>=g-.02)i=j});return i}
// a title is said while it shows on the first line, otherwise its words follow each other quickly
const stagger=(o,t,i,gap)=>clamp((t-o.a-i*gap)/.18)

const board=(()=>{const A='ABCDEFGHIJKLMNOPQRSTUVWXYZ',lay=(s,cols,rows)=>{const L=[''];for(const w of s.toUpperCase().split(/\s+/)){const l=L.at(-1);if(l&&l.length+1+w.length>cols)L.push(w);else L[L.length-1]=l?l+' '+w:w}
  const R=L.slice(0,rows),up=Math.floor((rows-R.length)/2);return Array.from({length:rows},(_,y)=>{const l=[...(R[y-up]||'')].slice(0,cols),x=Math.floor((cols-l.length)/2);return Array.from({length:cols},(_,c)=>l[c-x]||' ')}).flat()}
 // enough columns for the longest word, and for the whole text to fit in the rows
 const columns=(s,rows)=>{const W=s.split(/\s+/);let c=Math.max(11,...W.map(w=>w.length));for(;c<24;c++){let n=1,l=0;for(const w of W){if(l&&l+1+w.length>c){n++;l=w.length}else l+=(l?1:0)+w.length}if(n<=rows)break}return c}
 return(o,t,before)=>{const g=o.e.querySelector('.grid'),s=o.e.querySelector('.t').textContent.trim(),rows=+g.dataset.rows,cols=columns(s,rows)
  if(o.text!==s||o.v!==fonts){g.style.gridTemplateColumns=`repeat(${cols},1fr)`;g.innerHTML='<div class="cell"><b></b><i></i></div>'.repeat(cols*rows);o.C=[...g.children].map(c=>[c.firstChild,c.lastChild]);o.R=lay(s,cols,rows);o.F=before?lay(before.e.querySelector('.t').textContent.trim(),cols,rows):Array(cols*rows).fill(' ');const h=g.firstChild.offsetHeight;g.style.fontSize=h*.72+'px';o.text=s;o.v=fonts}
  o.C.forEach(([b,i],n)=>{const from=o.F[n],to=o.R[n],x=n%cols,steps=from===to?0:3+Math.floor(dice(n+o.a*7)*4),q=(t-o.a-x*.014)/.05,k=Math.floor(q);b.textContent=q<0?from:k>=steps?to:A[Math.floor(dice(n*31+k*17+o.a)*26)];i.style.transform=`scaleY(${q<0||k>=steps?0:.5*(1-(q-k))})`})}})()

const ITEM={
 slam(o,t){const s=o.e.querySelector('.t');if(split(o,s,'w'))fit(s,key(o)?innerWidth*.92:o.e.clientWidth,key(o)?innerHeight*.5:TOP)
  if(!key(o)){o.W.forEach((w,i)=>{const p=stagger(o,t,i,.1);w.style.opacity=p>0?1:0;w.style.transform=`scale(${2.3-1.3*out(p)})`});s.style.opacity=clamp((o.z-t)/.08);return}
  const d=t-o.a,p=out(d/.11),q=Math.exp(-d*11)*(d>.09),n=Math.floor(t*30);s.style.transform=`translate(${(dice(n)-.5)*70*q}px,${(dice(n+9)-.5)*70*q}px) rotate(${(dice(n+5)-.5)*5*q}deg) scale(${2.6-1.6*p+d*.07})`},
 editorial(o,t){const s=o.e.querySelector('.t');if(split(o,s,'w')){fit(s,o.e.clientWidth-60,TOP);const L=[...o.W].sort((a,b)=>b.textContent.length-a.textContent.length);o.W.forEach(w=>w.classList.toggle('mark',key(o)||w===L[0]))}
  const leave=out((o.z-t)/.16);o.e.style.opacity=leave;o.e.querySelector('.rule').style.transform=`scaleY(${out((t-o.a)/.3)})`
  o.W.forEach((w,i)=>{const p=out((t-o.a-.06-i*.05)/.3);w.style.opacity=p;w.style.transform=`translateX(${(1-p)*-26}px)`;w.style.backgroundSize=`${100*out((t-o.a-.3-(key(o)?i*.12:0))/.38)}% .3em`})},
 leak(o,t){const s=o.e.querySelector('.t'),l=o.e.querySelector('path');if(split(o,s,'w'))fit(s,o.e.clientWidth*.96,TOP)
  const N=o.W.map(w=>w.textContent.length),all=N.reduce((a,b)=>a+b,0)||1,d=key(o)?.34:.95;let at=0;o.W.forEach((w,i)=>{const p=clamp(((t-o.a)/d*all-at)/N[i]);at+=N[i];w.style.clipPath=`inset(-20% ${100*(1-p)-8*p}% -30% -10%)`})
  if(l){l.style.strokeDasharray='1 1';l.style.strokeDashoffset=1-out((t-o.a-.26)/.3)}o.e.style.opacity=clamp((o.z-t)/.14)},
 board(o,t){board(o,t,items[items.indexOf(o)-1])}}

const CAP={
 slam(o,t){const p=out((t-o.a)/.1);o.e.querySelector('.tw-words').style.transform=`scale(${1.55-.55*p})`;const s=o.e.querySelector('.tw-words');if(o.fit!==o.text+fonts){o.fit=o.text+fonts;s.style.fontSize='';const W=o.e.clientWidth;if(s.offsetWidth>W||s.offsetHeight>parseFloat(getComputedStyle(s).fontSize)*1.4){s.style.whiteSpace='nowrap';s.style.fontSize=Math.min(1,W/s.offsetWidth)+'em'}}},
 editorial(o,t,i){o.W.forEach((w,j)=>{const z=o.G[j+1]??o.z,p=j===i?out((t-o.G[j])/Math.min(.12,(z-o.G[j])*.5)):0;w.style.backgroundSize=`${100*p}% 100%`;w.classList.toggle('on',p>.5)})},
 leak(o,t){o.W.forEach((w,j)=>{const p=clamp((t-o.G[j]+.04)/.12);w.style.opacity=p;w.style.backgroundPosition=`${j*67}px ${j*41}px,0 0`})},
 board(o,t,i){o.W.forEach((w,j)=>{w.classList.toggle('said',j<i);w.classList.toggle('on',j===i)})}}

const holder=D.getElementById('tw-frame'),picture=[...D.querySelectorAll('#tw-footage>*')],leak=D.querySelector('.fx.leak'),grain=D.querySelector('.fx.grain')
const near=t=>LOOK.keys.reduce((m,[a])=>t>=a?Math.max(m,Math.exp(-(t-a)*2.4)):m,0)
const PICTURE={
 // the face jumps closer on each key word, then drifts back out
 slam(t){let z=1;for(const[a,b]of LOOK.keys)if(t>=a&&t<b+1.1)z=1+.24*out((t-a)/.12)*(1-out((t-b-.5)/.6))+.02*(t-a);for(const e of picture)e.style.transform=`scale(${z})`},
 leak(t){leak.style.opacity=.3+.16*Math.sin(t*1.3)+.75*Math.max(near(t),Math.exp(-t*2.2));leak.style.transform=`translate(${Math.sin(t*.7)*9}%,${Math.cos(t*.5)*6}%) rotate(${Math.sin(t*.4)*8}deg)`;const n=Math.floor(t*12);grain.style.backgroundPosition=`${Math.floor(dice(n)*320)}px ${Math.floor(dice(n+3)*320)}px`},
 board(t){holder.classList.toggle('pair',LOOK.pairs.some(([a,b])=>t>=a-.001&&t<b-.001))}}
for(const e of picture)e.style.transformOrigin='50% 34%'

const at=t=>{now=t;PICTURE[K]?.(t);for(const o of items)if(t>=o.a-.01&&t<o.z)ITEM[K](o,t);for(const o of caps)if(t>=o.a-.01&&t<o.z){split(o,o.e.querySelector('.tw-words'),'tw-word');CAP[K](o,t,word(o,t))}}
const ready=Promise.all([...D.fonts].map(f=>f.load().catch(()=>{}))).then(()=>{fonts++;at(now)}),before=window.__twWait
window.__twWait=async()=>{await ready;at(now);if(before)await before()}
return{at}})()
for(const l of Object.values(window.__timelines)){const f=l.eventCallback('onUpdate');l.eventCallback('onUpdate',()=>{if(f)f();Look.at(l.time())})}
