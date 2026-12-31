/* inserted into the picture the agent built: receives the second to view from the app, reports back the scene list, and lets you click each item on the picture to edit by hand */
(async()=>{const drafting=new URLSearchParams(location.search).has('look') // the agent's version is still being written: it may not have reached the timeline registration line yet
for(let i=0;i<(drafting?12:200)&&!(window.__timelines&&Object.keys(window.__timelines).length);i++)await new Promise(r=>setTimeout(r,30));await document.fonts.ready
const T=window.__tw,D=document,C=[...D.querySelectorAll('.clip')].map(e=>[e,+e.dataset.start,+e.dataset.start+ +e.dataset.duration]),L=Object.values(window.__timelines||{});if(drafting&&!L.length&&(window.Motion||window.gsap))L.push(...(window.Motion||gsap).globalTimeline.getChildren(false,false,true).filter(t=>t.paused()));let v=-1,chosen=null,told=''
const tell=m=>parent.postMessage(m,'*'),goTo=t=>{if(t===v)return;v=window.__now=t;for(const[e,a,b]of C){const s=t>=a&&t<b?'visible':'hidden';if(e.style.visibility!==s)e.style.visibility=s}for(const l of L)l.pause().time(t,false);T&&T.apply();report()}
const st=D.createElement('style');st.textContent='*{pointer-events:auto!important}';D.head.append(st)
const boxOf=e=>{const r=e.getBoundingClientRect();return{x:r.x,y:r.y,w:r.width,h:r.height}},dt=e=>{const r=e.getBoundingClientRect();return Math.max(0,Math.min(innerWidth,r.right)-Math.max(0,r.left))*Math.max(0,Math.min(innerHeight,r.bottom)-Math.max(0,r.top))}
const A=()=>innerWidth*innerHeight,hasWords=e=>[...e.childNodes].some(n=>n.nodeType===3&&n.textContent.trim()),opacityOf=e=>{let o=1;for(;e&&e!==D.documentElement;e=e.parentElement){const c=getComputedStyle(e);if(c.visibility==='hidden'&&o===1)return 0;o*=+c.opacity}return o}
const isRoot=e=>e===D.body||e===D.documentElement||e.classList.contains('clip')&&!e.classList.contains('cap')&&!hasWords(e),svg=e=>!!e.ownerSVGElement
// clicking a stroke selects the whole container holding it, as long as that container is not as big as the whole scene
const isSmall=e=>{const r=e.getBoundingClientRect();return dt(e)<=A()*.42&&r.width<=innerWidth*.96&&r.height<=innerHeight*.8}
// what the agent gave a name is one thing. A photo or words alone in it have that name too
const named=e=>{const q=e.closest('[data-name]');return q&&!isRoot(q)&&!ground(q)&&q.dataset.name.trim()?q:null},calledOf=e=>{const q=named(e);if(!q)return'';if(q!==e&&(q.querySelectorAll('img,canvas,video').length!==(e.localName==='img'?1:0)||(q.textContent||'').trim()!==(e.textContent||'').trim()||!svg(e)&&q.querySelector('svg')))return'';return q.dataset.name.trim().slice(0,60)}
const climb=e=>{const q=named(e);if(q)return q;for(let p=e.parentElement;p&&!isRoot(p)&&isSmall(p);p=p.parentElement)e=p;return e}
// a headline is often split into words that come in one by one: a click means the whole of it, the next click the one word
const INLINE=/^(span|b|i|em|strong|small|mark|u|a|br|wbr|sup|sub)$/,onlyWords=p=>p.children.length>0&&!svg(p)&&p.localName!=='svg'&&!!p.textContent.trim()&&[...p.querySelectorAll('*')].every(c=>INLINE.test(c.localName))
const phrase=e=>{if(svg(e)||e.hasAttribute('data-tw'))return e;const size=getComputedStyle(e).fontSize;let r=e;for(let p=e.parentElement;p&&!isRoot(p)&&onlyWords(p)&&[...p.querySelectorAll('*')].every(c=>!hasWords(c)||getComputedStyle(c).fontSize===size);p=p.parentElement)if(p.children.length>1||hasWords(p))r=p;return r}
// a shape that fills the frame is only chosen when nothing smaller is under the click
const hasGround=s=>/gradient/.test(s.backgroundImage)||!!hexOf(s.backgroundColor),ground=e=>e===D.body||e.classList.contains('clip')&&!!e.dataset.label||!svg(e)&&!!e.querySelector('.clip')
// a haze over the picture: a gradient that lets it through, or one thin colour over nearly all of it. `null` for everything else
const clearIn=c=>{const m=/(?:,|\/) ?([\d.]+)\)$/.exec(c);return/^rgba|\//.test(c)&&m?+m[1]:1}
const haze=e=>{const S=dt(e)/A();if(S<.12||e.children.length||hasWords(e)||/^(img|canvas|video|svg)$/.test(e.localName))return null;const s=getComputedStyle(e),q=T?.mix(e,'f');if(svg(e)&&!clear(s.stroke)&&parseFloat(s.strokeWidth)>0)return null
 const plain=svg(e)?s.fill:s.backgroundColor,o=+s.opacity*(svg(e)?+s.fillOpacity:1);if(!q&&(clear(plain)||/^url/.test(plain)||!svg(e)&&s.backgroundImage!=='none'))return null
 return(q?q.least:clearIn(plain))*o<(S>.7?.95:q?.35:0)?((q?q.light:T.light(plain))>.6?'glow':'shade'):null}
/** Nothing under it can be seen, so nobody means what is there. */
const solid=e=>{if(e.children.length||hasWords(e)||opacityOf(e)<.99)return false;const s=getComputedStyle(e),q=T?.mix(e,'f'),c=svg(e)?s.fill:s.backgroundColor;return q?q.least>.99:!clear(c)&&/^rgb/.test(c)&&clearIn(c)*(svg(e)?+s.fillOpacity:1)>.99}
const thingAt=(x,y,deeper)=>{let backdrop=null,veil=null;for(const e of D.elementsFromPoint(x,y)){if(e!==D.documentElement&&ground(e)&&!hasWords(e)){const s=getComputedStyle(e);if(s.visibility!=='hidden'&&hasGround(s))backdrop??=e;continue}if(isRoot(e)||e.localName==='script'||opacityOf(e)<.08)continue
 const c=e.closest('.cap');if(c)return c
 if(e.localName==='canvas'||e.localName==='video'){if(dt(e)>A()*.5)return'3d';return e}
 if(hasWords(e))return e.localName==='tspan'?e.closest('text'):deeper?e:phrase(e)
 if(e.localName==='img'&&(deeper||dt(e)<A()*.98))return e
 if(e.localName==='svg')continue;if(haze(e)){veil??=e;continue}if(dt(e)>A()*.7){if(solid(e))return backdrop??e;if(!e.children.length||hexOf(getComputedStyle(e).backgroundColor))backdrop??=e;continue}
 return deeper?e:climb(e)}return backdrop??veil}
const hexOf=c=>{const m=/rgba?\(([\d.]+), ?([\d.]+), ?([\d.]+)(?:, ?([\d.]+))?/.exec(c);return m&&m[4]!=='0'?'#'+[1,2,3].map(i=>Math.round(+m[i]).toString(16).padStart(2,'0')).join(''):''}
const inverseOf=e=>{const p=e.parentElement;if(svg(e)){const m=e.parentNode.getScreenCTM().inverse();return[m.a,m.b,m.c,m.d,m.e,m.f]}const w=p&&p.offsetWidth,k=w?p.getBoundingClientRect().width/w:1;return[1/(k||1),0,0,1/(k||1),0,0]}
// captions often have a wrapper layer: edit the text at the innermost layer, apply the style to the whole block
const innermost=e=>{const c=e.querySelector(":scope>.tw-words");if(c)return c;let l=e;while(l.children.length===1&&!hasWords(l))l=l.children[0];return l.children.length?e:l}
// the colours a thing is made of, as the agent drew them: fill, edge and words, and the places inside of it that have each. `mixed`: a gradient, `hue` is its colour all in all, `see`: it lets something through
const paletteOf=e=>{const css=D.getElementById('tw-css'),M=new Map(),only=ground(e);if(css)css.disabled=true
 const put=(key,q,at)=>{const o=M.get(key)||{...q,at:[]};o.at.push(at);M.set(key,o)}
 const plain=(k,c,at)=>{const m=/^rgba?\(([\d.]+), ?([\d.]+), ?([\d.]+)(?:, ?([\d.]+))?/.exec(c);if(!m||+m[4]===0)return;const al=m[4]!==undefined?Math.round(+m[4]*255).toString(16).padStart(2,'0'):'',o=hexOf(c)+(al==='ff'?'':al);put(k+o,{k,o,mixed:0},at)}
 const add=(k,c,at,x)=>{const g=T.mix(x,k);g?put(k+g.key,{k,o:'',mixed:1,hue:g.hue,see:g.least<.99?1:0},at):plain(k,c,at)}
 let n=0;const walk=(x,at)=>{if(/^(script|style|defs|clipPath|mask|symbol|title|desc|filter|marker|pattern)$/.test(x.localName)||n++>400)return;const s=getComputedStyle(x);if(s.display==='none')return
  if(svg(x)){if(/^(path|rect|circle|ellipse|line|polyline|polygon|use)$/.test(x.localName)){if(x.localName!=='line')add('f',s.fill,at,x);add('e',s.stroke,at,x)}else if(/^(text|tspan)$/.test(x.localName)&&hasWords(x)){add('t',s.fill,at,x);add('e',s.stroke,at,x)}}
  else{if(x.localName!=='svg'&&!/^(img|canvas|video)$/.test(x.localName)){const words=s.webkitBackgroundClip==='text'&&hasWords(x);if(!words)add('f',s.backgroundColor,at,x)}if(!only){const k=['Top','Right','Bottom','Left'].find(k=>parseFloat(s['border'+k+'Width'])>0&&hexOf(s['border'+k+'Color']));if(k)add('e',s['border'+k+'Color'],at,x);if(hasWords(x))s.webkitBackgroundClip==='text'?add('t',s.color,at,x):plain('t',s.color,at)}}
  if(!only)[...x.children].forEach((c,i)=>walk(c,at?at+'/'+i:String(i)))}
 walk(e,'');if(css)css.disabled=false;return[...M.values()].filter(q=>q.at.length<=80).sort((a,b)=>b.at.length-a.at.length).slice(0,12)}
/** As the agent drew it, without what was changed by hand. */
const asDrawn=(e,f)=>{const css=e.hasAttribute('data-tw')&&D.getElementById('tw-css');if(!css)return f();css.disabled=true;try{return f()}finally{css.disabled=false}}
/** Is `a` under `b`? Both say what lies over what, from the outside in. */
const under=(a,b)=>{for(let i=0;i<Math.max(a.length,b.length);i++)if(a[i]!==b[i])return(a[i]??-1)<(b[i]??-1);return false}
// ---- what is really seen. A ground can be covered by the wall of the scene: a colour for it would change nothing
/** Is this canvas filled there? `at`: from 0 to 1. One that cannot be read counts as filled. */
const drawnOn=(e,at)=>{try{const g=e.getContext('webgl2')||e.getContext('webgl');if(g&&g.getContextAttributes()?.alpha===false)return true;const c=D.createElement('canvas');c.width=c.height=1;const q=c.getContext('2d');q.drawImage(e,Math.min(e.width-1,Math.floor(at[0]*e.width)),Math.min(e.height-1,Math.floor(at[1]*e.height)),1,1,0,0,1,1);return q.getImageData(0,0,1,1).data[3]>250}catch{return true}}
/** Nothing under it is seen at this place. */
const covers=(e,x,y)=>{const n=e.localName;if(opacityOf(e)<.99||n==='svg')return false;if(n==='canvas'){const r=e.getBoundingClientRect();return drawnOn(e,[(x-r.left)/r.width,(y-r.top)/r.height])}if(n==='video')return true
 const photo=u=>/\.jpe?g\b|^data:image\/jpe?g/i.test(u||'');if(n==='img')return photo(e.getAttribute('src'));const s=getComputedStyle(e);if(svg(e)&&hasWords(e))return false;if(!svg(e)&&photo(/url\("?([^")]*)/.exec(s.backgroundImage)?.[1]))return true
 const q=T?.mix(e,'f'),c=svg(e)?s.fill:s.backgroundColor;return q?q.least>.99:!clear(c)&&/^rgb/.test(c)&&clearIn(c)*(svg(e)?+s.fillOpacity:1)>.99}
/** From the top down to the one that hides the rest. */
const visibleAt=(x,y)=>{const q=[];for(const e of D.elementsFromPoint(x,y)){if(e===D.documentElement)break;q.push(e);if(covers(e,x,y))break}return q}
const COLS=9,LINES=16
/** What lies behind everything at this moment, and how much of the frame it takes: the large thing one sees when the small ones are taken away. `open`: how much of the frame shows a ground itself. */
const behind=()=>{const M=new Map(),open=new Map(),one=1/COLS/LINES;for(let i=0;i<COLS;i++)for(let j=0;j<LINES;j++){const x=(i+.5)/COLS*innerWidth,y=(j+.5)/LINES*innerHeight,top=visibleAt(x,y).at(-1);if(top&&ground(top))open.set(top,(open.get(top)||0)+one)
  for(const e of D.elementsFromPoint(x,y))if(e!==D.documentElement&&(ground(e)||dt(e)>A()*.35&&!haze(e))&&covers(e,x,y)){M.set(e,(M.get(e)||0)+one);break}}
 return{M,open}}
const MOSTLY=.45,isBehind=e=>{const[x,n]=[...behind().M].sort((a,b)=>b[1]-a[1])[0]||[];return n>=MOSTLY&&(x===e||target(x,1)===e)&&(ground(e)||lowest(e))}
/** Is it there, and everywhere under something else? Asked at places all over it. */
const buried=e=>{const r=e.getBoundingClientRect(),a=Math.max(0,r.left),b=Math.max(0,r.top),w=Math.min(innerWidth,r.right)-a,h=Math.min(innerHeight,r.bottom)-b;if(w<=0||h<=0)return true
 let there=0;for(let i=0;i<7;i++)for(let j=0;j<7;j++){const x=a+(i+.5)/7*w,y=b+(j+.5)/7*h,L=D.elementsFromPoint(x,y);if(!L.some(q=>e.contains(q)))continue;there++;if(visibleAt(x,y).some(q=>e.contains(q)))return false}return there>2}
/** Something large is a background only when nothing smaller lies under it. */
const lowest=e=>{const at=stack(e);return!seen().some(([x,S])=>x!==e&&S<=.7&&!x.contains(e)&&!e.contains(x)&&!haze(x)&&under(stack(x),at))}
/** How it is without what was changed by hand, for the controls to start from. */
const ownStyle=e=>asDrawn(e,()=>{const s=getComputedStyle(e),size=parseFloat(s.fontSize)||1,n=v=>Math.round((parseFloat(v)||0)/size*100)/100;return{size,weight:+s.fontWeight||400,italic:s.fontStyle!=='normal',upper:s.textTransform==='uppercase',spacing:n(s.letterSpacing),leading:n(s.lineHeight)||1.2}})
const describe=(e,light)=>{const l=e.classList.contains('cap')?innermost(e):e,id=l.getAttribute('data-tw'),o=id&&T.L.find(q=>q.i===id)||{},isCaption=e.classList.contains('cap'),k=isCaption?'captions':hasWords(e)||(o.t!=null)||onlyWords(e)?'text':e.localName==='img'?'picture':'visuals',s=getComputedStyle(e),r=boxOf(e),n=inverseOf(e),X=r.x+r.w/2,Y=r.y+r.h/2
 const t=(e.textContent||'').replace(/\s+/g,' ').trim(),q=e.closest('.clip[data-label]'),holder=(p=>p&&!isRoot(p)&&p.localName!=='svg'&&!isCaption)(e.parentElement)
 return{...(light?{}:{colors:paletteOf(l)}),since:T.since(l),ground:ground(l)?(l.dataset.label?'scene':'page'):undefined,called:calledOf(l),i:id||'',p:T.pathOf(l),g:l.localName,l:T.classOf(l),d:T.wording(l),k,v:svg(e)?1:0,n:!svg(e)&&s.display==='inline'?1:0,c:o.c||[n[0]*X+n[2]*Y+n[4],n[1]*X+n[3]*Y+n[5]],label:k==='text'||isCaption?t.slice(0,40):k==='picture'?(e.getAttribute('src')||'').split('/').pop():(e.getAttribute('data-name')||e.id||(e.getAttribute('class')||'').split(' ')[0]||'').slice(0,40),t:l.children.length?null:l.textContent,color:k==='visuals'?hexOf(svg(e)?s.fill:s.backgroundColor):hexOf(svg(e)?s.fill:s.color),is_large:!e.children.length||k==='text'||isCaption,...(z=>({haze:z||undefined,fills:!z&&!light&&dt(l)>A()*.35&&isBehind(l)}))(k==='visuals'?asDrawn(l,()=>haze(l)):null),b:parseFloat(s.borderRadius)||0,...(light?{}:{own:ownStyle(l)}),parent:ground(l)?false:holder,r,ng:n,scene:q?q.dataset.label:'',shared:!q&&!isCaption&&D.querySelectorAll('.clip[data-label]').length>1?1:undefined}}
// ---- what is in a part of the page: the things a click would select, and the pictures each of near is seen in. Asked of a copy of the page that nobody sees
const pathOf=e=>(T.pathOf(e)||[]).join('/'),byPath=o=>{const F=[...D.getElementsByTagName(o.g)],p=o.p.join('/');return F.find(e=>pathOf(e)===p)||(o.d?(q=>q.length===1?q[0]:null)(F.filter(e=>T.wording(e)===o.d)):null)}
const SKIP=/^(script|style|defs|clipPath|mask|symbol|title|desc|template|filter|marker|pattern|linearGradient|radialGradient)$/,SHAPES=/^(path|rect|circle|ellipse|line|polyline|polygon|use|image)$/,clear=c=>!c||c==='none'||c==='transparent'||/, ?0\)$/.test(c)
const clipped=s=>{const m=/^inset\(([^)]*)\)/.exec(s.clipPath||'');if(!m)return false;const v=m[1].split(' round')[0].trim().split(/\s+/).map(x=>x.endsWith('%')?parseFloat(x):0),[a,b=a,c=a,d=b]=v;return a+c>=99.5||b+d>=99.5}
/** Does the element itself put anything on the picture? */
const paints=(e,s)=>{const n=e.localName;if(n==='img'||n==='canvas'||n==='video'||hasWords(e))return true;if(svg(e))return SHAPES.test(n)&&(!clear(s.fill)||!clear(s.stroke))
 return n!=='svg'&&(!clear(s.backgroundColor)||s.backgroundImage!=='none'||['Top','Right','Bottom','Left'].some(k=>parseFloat(s['border'+k+'Width'])>0&&!clear(s['border'+k+'Color'])))}
/** Everything that is seen at this moment: the element, and how much of the frame it takes. */
const seen=()=>{let earth=null;const out=[],walk=(e,o,R)=>{if(SKIP.test(e.localName)||out.length>600)return;const s=getComputedStyle(e);if(s.display==='none')return;o*=+s.opacity;if(o<.08||clipped(s))return
  const r=e.getBoundingClientRect(),a=Math.max(R[0],r.left),b=Math.max(R[1],r.top),c=Math.min(R[2],r.right),d=Math.min(R[3],r.bottom),w=c-a,h=d-b,isSeen=s.visibility!=='hidden'&&w>=0&&h>=0&&Math.max(r.width,r.height)>=2&&(svg(e)||Math.min(r.width,r.height)>=.5),S=Math.max(1,w)*Math.max(1,h)/A()
  if(e.classList.contains('cap')){if(isSeen&&(e.textContent||'').trim())out.push([e,S,o]);return}
  if(e.localName==='text'){if(isSeen&&e.textContent.trim())out.push([e,S,o]);return}
  if(isSeen&&ground(e)&&!hasWords(e)){if(s.visibility!=='hidden'&&hasGround(s))earth=e}else if(isSeen&&!isRoot(e)&&paints(e,s))out.push([e,S,o])
  if(s.overflow!=='visible'&&!isRoot(e))R=[a,b,c,d];if(R[2]<=R[0]||R[3]<=R[1])return
  for(const x of e.children)walk(x,o,R)}
 walk(D.body,1,[0,0,innerWidth,innerHeight]);if(earth)out.push([earth,1,1]);return out}
/** What a click on it selects. */
const target=(e,S)=>{if(ground(e)&&!hasWords(e))return e;if(e.classList.contains('cap'))return e;if(e.localName==='canvas'||e.localName==='video')return S>.5?'3d':e;if(hasWords(e)||e.localName==='text')return phrase(e);if(e.localName==='img')return e;if(dt(e)>A()*.7)return!e.children.length||hexOf(getComputedStyle(e).backgroundColor)&&!e.querySelector('.clip')?e:null;return climb(e)}
/** What lies over what: the layer and the place in the page, from the outside in. */
const stack=e=>{const q=[];for(;e&&e!==D.body;e=e.parentElement){const s=getComputedStyle(e);q.unshift(s.position==='static'?0:+s.zIndex||0,[...e.parentElement.children].indexOf(e))}return q}
/** Lets the window breathe. A timer would wait a second each time while the window is covered. */
const pause=()=>new Promise(r=>{const c=new MessageChannel();c.port1.onmessage=()=>{c.port1.close();r()};c.port2.postMessage(0)})
const listThings=async({k,a,b})=>{const LEAVES=new Map(),FOUND=new Map(),done=new Set();let rest=performance.now()
 const look=async n=>{if(done.has(n))return;done.add(n);goTo(n/30);const M=new Map();for(const[e,S,o]of seen()){const g=target(e,S);if(!g)continue
   const m=M.get(e)??pathOf(e),x=g==='3d'?'3d':pathOf(g);if(!m||!x)continue
   let q=LEAVES.get(m);q||LEAVES.set(m,q={n:[],x:new Map()});q.n.push(n);q.x.set(x,(q.x.get(x)||0)+1)
   let z=FOUND.get(x);z||FOUND.set(x,z={x,g:g==='3d'?'':g.localName,p:g==='3d'?[]:T.pathOf(g),best:n,S:0,o:0});const O=Math.round(o*10)/10*Math.min(1,Math.sqrt(S));if(O>z.o+.02){z.o=O;z.S=S;z.best=n}}
  if(performance.now()-rest>9){await pause();rest=performance.now()}}
 // every picture, unless the page is slow to draw one
 let STEP=1;const t0=performance.now();for(let n=a;n<b;n+=STEP){await look(n);if(n===a+4&&performance.now()-t0>200)STEP=5}await look(b-1)
 const gather=()=>{const G=new Map();for(const q of LEAVES.values()){const x=[...q.x].sort((u,v)=>v[1]-u[1])[0][0],g=G.get(x)||{a:1/0,b:-1,n:0};g.a=Math.min(g.a,...q.n);g.b=Math.max(g.b,...q.n);g.n++;G.set(x,g)}return G}
 // to the picture: only around the first and the last sight of each
 const near=new Set();for(const g of gather().values())for(let i=1;i<STEP;i++){if(g.a-i>=a)near.add(g.a-i);if(g.b+i<b)near.add(g.b+i)}
 for(const n of[...near].sort((x,y)=>x-y))await look(n)
 const L=[],E=new Map();for(const[x,g]of[...gather()].sort((u,v)=>FOUND.get(u[0]).best-FOUND.get(v[0]).best)){const z=FOUND.get(x),base={key:x,from:g.a,to:g.b+1,best:Math.min(g.b,Math.max(g.a,z.best)),area:z.S,parts:g.n}
  if(x==='3d'){L.push({...base,k:'3d',order:[-1],inside:[]});continue}
  goTo(base.best/30);const e=byPath(z);if(!e)continue;const{r,ng,...m}=describe(e,1);E.set(x,e);L.push({...m,...base,order:stack(e),words:(e.textContent||'').replace(/\s+/g,' ').trim().slice(0,160)})
  if(performance.now()-rest>9){await pause();rest=performance.now()}}
 // one is the background: what is seen behind everything for most of the scene. A ground that is never seen is no thing of this scene, others that are always covered are told apart
 const back=new Map(),open=new Map(),at=[.1,.3,.5,.7,.9].map(q=>Math.min(b-1,Math.round(a+(b-a)*q))),free=new Set()
 for(const n of at){goTo(n/30);const q=behind();for(const[e,s]of q.M){const g=ground(e)?e:target(e,1);if(g&&g!=='3d')back.set(g,(back.get(g)||0)+s/at.length)}for(const[e,s]of q.open)open.set(e,Math.max(open.get(e)||0,s))
  for(const[x,e]of E)if(!free.has(x)&&!ground(e)&&!buried(e))free.add(x);await pause()}
 for(const o of L){const e=E.get(o.key);if(!e||ground(e)||free.has(o.key))continue;goTo(o.best/30);if(buried(e))o.covered=1;if(performance.now()-rest>9){await pause();rest=performance.now()}}
 const[last,much]=[...back].sort((x,y)=>y[1]-x[1])[0]||[];for(const o of L)o.fills=much>=MOSTLY&&E.get(o.key)===last&&!L.some(x=>x!==o&&x.k!=='3d'&&!x.haze&&!x.ground&&!x.covered&&x.area<=.7&&x.from<o.to&&x.to>o.from&&!E.get(x.key).contains(last)&&!last.contains(E.get(x.key))&&under(x.order,o.order))
 for(let i=L.length;i--;)if(L[i].ground&&(open.get(E.get(L[i].key))||0)<.03){E.delete(L[i].key);L.splice(i,1)}
 for(const o of L){const e=E.get(o.key);if(e)o.inside=L.filter(q=>q!==o&&E.get(q.key)?.contains(e)).map(q=>q.key)}
 tell({things:{k,L,pictures:done.size}})}
// ---- a small picture of one thing alone, as an SVG that holds the page with everything else hidden (not the <svg> around it: WebKit would leave out all of it). It is shown in an <img>, where nothing in it can run
const ALONE='*{visibility:hidden!important;animation:none!important;transition:none!important}svg{visibility:visible!important}svg:not([data-alone],[data-alone] *){background:none!important;border-color:transparent!important;box-shadow:none!important;outline:none!important}[data-alone],[data-alone=all] *{visibility:visible!important}[data-alone] [data-unseen]{visibility:hidden!important}:is(defs,symbol,mask,clipPath,pattern,marker) *{visibility:inherit!important}:is(mask,clipPath,pattern,marker):is(*,#_){visibility:visible!important}'
const alone=e=>{const r=e.getBoundingClientRect(),gap=Math.max(6,Math.max(r.width,r.height)*.03),x=Math.max(0,r.left-gap),y=Math.max(0,r.top-gap),w=Math.min(innerWidth,r.right+gap)-x,h=Math.min(innerHeight,r.bottom+gap)-y;if(w<2||h<2)return null
 if(e.localName==='img')return{src:e.getAttribute('src')||''}
 const crop=[x,y,w,h].map(n=>Math.round(n*10)/10)
 if(e.localName==='canvas'||e.localName==='video'||!ground(e)&&e.querySelector('img,canvas,video,image'))return null // files are not loaded inside of such a picture
 const unseen=[...e.querySelectorAll('*')].filter(c=>getComputedStyle(c).visibility==='hidden');e.setAttribute('data-alone',ground(e)?'ground':'all');unseen.forEach(c=>c.setAttribute('data-unseen',''))
 const page=D.documentElement.cloneNode(true);e.removeAttribute('data-alone');unseen.forEach(c=>c.removeAttribute('data-unseen'))
 for(const c of page.querySelectorAll('script,link,meta,title,base,audio,iframe,object,img,canvas,video'))c.remove()
 // other scenes only for the colours and shapes that are defined there
 for(const c of page.querySelectorAll('.clip'))if(!c.closest('[data-alone=all]')&&!c.querySelector('[data-alone],defs,symbol,mask,clipPath,pattern,filter,marker,linearGradient,radialGradient'))c.replaceChildren()
 const css=D.createElement('style');css.textContent=ALONE;page.querySelector('head').append(css)
 const svg=`<svg xmlns="http://www.w3.org/2000/svg" width="${innerWidth}" height="${innerHeight}"><foreignObject x="0" y="0" width="${innerWidth}" height="${innerHeight}">${new XMLSerializer().serializeToString(page)}</foreignObject></svg>`
 return svg.length>400000?null:{svg,crop,frame:[innerWidth,innerHeight]}}
const takePictures=async({k,L})=>{const out={};let rest=performance.now();for(const o of[...L].sort((x,y)=>x.best-y.best)){goTo(o.best/30);const e=byPath(o),q=e&&alone(e);if(q)out[o.key]=q;if(performance.now()-rest>9){await pause();rest=performance.now()}}
 tell({pictures:{k,L:out}})}
const report=()=>{if(!chosen||!T)return;if(!chosen.isConnected){chosen=null;return tell({item:null})}const h=opacityOf(chosen)>.02||chosen.hasAttribute('data-tw')&&getComputedStyle(chosen).visibility==='hidden'&&!1,r=boxOf(chosen),w=when(chosen),k=JSON.stringify([r,h,w]);if(k!==told){told=k;tell({box:h?r:null,ng:inverseOf(chosen),...w})}}
/** The picture of its scene that is seen, how many that has, and where the thing is there by hand. */
const when=e=>{const i=e.getAttribute('data-tw'),q=e.closest('.clip[data-start]'),at=T.picture()-T.since(e);return{at,long:Math.round((q?+q.dataset.duration:Math.max(...C.map(c=>c[2])))*30)||1,pose:T.pose(i&&T.L.find(o=>o.i===i)||{},at)}}
const select=(e,fills)=>{chosen=e&&e!=='3d'?e:null;told='';tell({item:e==='3d'?{k:'3d'}:chosen?{...describe(chosen),...(fills===undefined?{}:{fills})}:null});report()}
addEventListener('message',e=>{if(e.source!==parent||!e.data)return;const d=e.data
 if(typeof d.t==='number')goTo(d.t);if(!T)return
 if(d.edits){T.setEdits(d.edits);tell({lost:T.lost()});report()}
 if(d.pick)select(thingAt(d.pick.x,d.pick.y,d.pick.after));if(d.clear)chosen=null
 if(d.choose){const x=d.choose==='3d'?'3d':byPath(d.choose);select(x&&x!=='3d'&&x.closest('.cap')||x,d.choose.fills)}if(d.pictures)takePictures(d.pictures).catch(()=>tell({pictures:{k:d.pictures.k,L:{}}}));if(d.list)listThings(d.list).catch(x=>tell({things:{k:d.list.k,failed:String(x)}}))
 if(d.parent&&chosen){const p=chosen.parentElement;if(p&&!isRoot(p)&&p.localName!=='svg')select(p)}
 if(d.find){const o=T.L.find(q=>q.i===d.find),x=o&&D.querySelector(`[data-tw="${o.i}"]`);x&&select(x.closest('.cap')||x)}})
D.documentElement.style.overflow='hidden';goTo(0);tell({ready:1});T&&tell({lost:T.lost()})})()
