/* Motivational video: classic paintings and words that appear as the voice says them. Use: Paintings.show({...}), see the
   guide. The time of every word comes from NARRATION (kit/painting/problems.js), so a new voice fits by itself. */
(() => {
const COLORS = { red: ["#7a1512", "#2a0705", "#170303"], bronze: ["#7c4a1c", "#251405", "#140a03"], grey: ["#5c5450", "#1d1a19", "#0e0c0c"], plum: ["#5b1f3c", "#1f0914", "#12050b"] }
const FOLDER = "kit/paintings/", css = `
@font-face{font-family:TSerif;font-style:italic;font-weight:400 900;src:url(${FOLDER}PlayfairItalic.ttf)}
@font-face{font-family:TSans;font-weight:500;src:url(${FOLDER}BVMedium.ttf)}
@font-face{font-family:TSans;font-weight:800;src:url(kit/BeVietnamPro-ExtraBold.ttf)}
html,body{margin:0;background:#000}#stage{position:absolute;left:0;top:0;width:1080px;height:1920px;overflow:hidden;color:#fff}
#stage>*,.p-scenes,.p-ground,.p-full,.p-frame{position:absolute}.p-full{left:0;top:0;width:1080px;height:1920px}
.p-ground{left:-60px;top:-107px;width:1200px;height:2134px;object-fit:cover}
.p-frame{left:-30px;top:640px;width:1140px;height:1180px;overflow:hidden;transform-origin:50% 45%;-webkit-mask-image:radial-gradient(ellipse 53% 50% at 50% 50%,#000 44%,transparent 93%);mask-image:radial-gradient(ellipse 53% 50% at 50% 50%,#000 44%,transparent 93%)}
.p-whole{left:0;top:0;width:1080px;height:1920px;-webkit-mask-image:linear-gradient(#000 78%,rgba(0,0,0,.35));mask-image:linear-gradient(#000 78%,rgba(0,0,0,.35))}.p-frame img{position:absolute;max-width:none}
.p-heading{left:90px;width:900px;top:262px;text-align:center;font:italic 700 46px/1.2 TSerif;text-shadow:0 2px 14px rgba(0,0,0,.9)}
.p-channel{left:0;width:1080px;top:222px;text-align:center;font:800 25px/1 TSans;letter-spacing:.14em;opacity:.82}
.p-words{left:80px;width:920px;top:392px;height:240px;display:flex;flex-direction:column;justify-content:center;text-align:center}
.p-words .d{white-space:nowrap;line-height:1.24}.p-words .w{display:inline-block;margin:-.2em .02em;padding:.2em .03em;font:500 1em/1.24 TSans;text-shadow:0 4px 18px rgba(0,0,0,.85)}
.p-words .b{font-weight:800;font-size:1.14em;text-shadow:0 0 18px rgba(255,255,255,.45),0 4px 18px rgba(0,0,0,.8)}
.p-words .i{font:italic 700 1.55em/1.05 TSerif;margin:-.25em -.02em;padding:.25em .06em;text-shadow:0 0 20px rgba(255,255,255,.5),0 0 44px rgba(255,255,255,.22),0 4px 18px rgba(0,0,0,.8)}
.p-closing{left:80px;width:920px;top:430px;text-align:center;font:italic 700 76px/1.18 TSerif;text-shadow:0 0 24px rgba(255,255,255,.35),0 3px 16px rgba(0,0,0,.9)}`
const el = (parent, name, t = "div") => { const e = document.createElement(t); if (name) e.className = name; parent.append(e); return e }
const plain = s => s.normalize("NFC").toLowerCase().replace(/[^\p{L}\p{N}]/gu, "")
const noise = h => { let a = h; return () => ((a = Math.imul(a ^ a >>> 15, 1 | a) + 0x6D2B79F5 | 0, a ^= a + Math.imul(a ^ a >>> 7, 61 | a), (a ^ a >>> 14) >>> 0) / 4294967296) }
function show(o) {
  const L = window.NARRATION, K = window.PAINTINGS, total = L.duration, problems = [], W = []
  L.sentence.forEach((c, i) => { const w = c.text.split(/\s+/).filter(x => plain(x)); w.forEach((s, k) => W.push({ s, sentence: i, t: c.words[Math.min(k, c.words.length - 1)], e: c.words[k + 1] ?? c.end })) })
  el(document.head, "", "style").textContent = css; const stage = el(document.body); stage.id = "stage"
  const [m1, m2, m3] = COLORS[o.color || "red"] || COLORS.red, tl = (window.Motion || gsap).timeline({ paused: true }), spoken = L.sentence.at(-1).end; stage.style.background = m3
  // ---- scenes: a blurred ground and a clear painting, cut on the beat
  const N = L.pace, P = N?.P || .6, onBeat = t => { if (!N) return t; const x = N.drop_at + Math.round((t - N.drop_at) / P) * P; return Math.abs(x - t) < P * .51 ? x : t }
  const C = o.scenes.map(c => ({ ...c, a: c.sentence ? Math.max(0, onBeat((L.sentence[c.sentence]?.start ?? NaN) - .12)) : 0 })); C.forEach((c, i) => { if (!(c.a >= 0) || i && !(c.a > C[i - 1].a)) problems.push(`scene ${i + 1}: "sentence" must be a rising sentence number from 0 to ${L.sentence.length - 1}`) })
  const drop = N?.hits ? (o.drop || []).map(x => typeof x === "string" ? { painting: x } : x) : []; if (N?.hits && drop.length !== N.hits + 1) problems.push(`the drop needs exactly ${N.hits + 1} paintings (${N.hits} beats and a closing one), it has ${drop.length}`)
  for (const c of [...C, ...drop]) for (const x of [c.painting, c.ground]) if (x && !K[x]) problems.push(`there is no painting "${x}"`)
  if (C[0].sentence) problems.push("the first scene needs sentence: 0"); if (problems.length) throw Error(problems.join("; "))
  drop.forEach((c, i) => C.push({ ...c, a: N.drop_at + i * P, quick: i < N.hits, drop: 1, name: c.name || (i < N.hits ? `Beat ${i + 1}: ` : "End: ") + K[c.painting].see }))
  const layers = el(stage, "p-scenes p-full")
  C.forEach((c, i) => {
    const b = C[i + 1]?.a ?? total, d = b - c.a, e = el(stage, "clip"); e.dataset.start = c.a.toFixed(3); e.dataset.duration = d.toFixed(3); e.dataset.label = c.name || K[c.painting].see
    const g = el(layers, "p-full"), n = el(g, "p-ground", "img"); n.src = FOLDER + "grounds/" + (c.ground || c.painting) + ".jpg"; n.style.filter = "brightness(.62)"
    const m = el(g, "p-full"); m.style.cssText = `background:${m1};mix-blend-mode:multiply;opacity:.86`; const r = el(g, "p-full"); r.style.cssText = `background:radial-gradient(ellipse 80% 62% at 50% 42%,${m1}55 0%,${m2}aa 62%,${m3}ee 100%)`
    const k = el(g, c.drop ? "p-frame p-whole" : "p-frame"), [bw, bh] = c.drop ? [1080, 1920] : [1140, 1180], q = K[c.painting], [vx, vy, vw] = c.area || [.5, c.drop ? .4 : .3, 1], s = Math.max(bw / q.w, bh / q.h) / vw, im = el(k, "", "img"); im.src = FOLDER + "pictures/" + c.painting + ".jpg"
    const clamp = (v, a, z) => Math.min(0, Math.max(a - z, v)), x0 = clamp(bw / 2 - vx * q.w * s, bw, q.w * s), y0 = clamp(bh / 2 - vy * q.h * s, bh, q.h * s); im.style.cssText = `width:${q.w * s}px;height:${q.h * s}px;left:${x0}px;top:${y0}px;transform-origin:${bw / 2 - x0}px ${bh / 2 - y0}px`
    const back = i % 2, [z0, z1] = c.quick ? [1.14, 1.04] : back ? [1.13, 1.02] : [1, 1.12]; tl.fromTo(im, { scale: z0 }, { scale: z1, duration: d, ease: c.quick ? "power3.out" : "none" }, c.a); if (!c.drop) tl.fromTo(n, { scale: 1, x: back ? 26 : -26 }, { scale: 1.08, x: back ? -26 : 26, duration: d, ease: "none" }, c.a)
    if (i) { tl.set(g, { autoAlpha: 0 }, 0).set(g, { autoAlpha: 1 }, c.a); if (!c.drop) tl.fromTo(k, { scale: 1.05, filter: "brightness(1.5)" }, { scale: 1, filter: "brightness(1)", duration: .42, ease: "power3.out" }, c.a) } if (i < C.length - 1) tl.set(g, { autoAlpha: 0 }, b)
  })
  if (N) {  // the picture bounces with the drum, goes dark at the key sentence and flashes at the drop
    for (let x = N.drop_at - Math.floor((N.drop_at - N.peak_at * .42) / P) * P, i = 0; x < N.peak_at - .3; x += P, i++) { const k = (x - N.peak_at * .42) / (N.peak_at * .58); if (i % 2 && k < .55) continue; tl.fromTo(layers, { scale: 1 + .008 + .014 * k }, { scale: 1, duration: P * .8, ease: "power2.out", immediateRender: false }, x) }
    const dark = el(stage, "p-full"), flash = el(stage, "p-full"); dark.style.cssText = `background:${m3};opacity:0`; flash.style.cssText = "background:#ffe9c9;opacity:0"
    tl.to(dark, { opacity: .9, duration: .28, ease: "power2.out" }, N.peak_at - .1).to(dark, { opacity: 1, duration: .15 }, Math.max(N.ended + .1, N.drop_at - .4)).set(dark, { opacity: 0 }, N.drop_at)
    tl.fromTo(flash, { opacity: .85 }, { opacity: 0, duration: .34, ease: "power2.out", immediateRender: false }, N.drop_at); for (let i = 1; i <= N.hits; i++) tl.fromTo(flash, { opacity: i % 4 ? .13 : .3 }, { opacity: 0, duration: .22, immediateRender: false }, N.drop_at + i * P)
  }
  // ---- slow bright dust and film grain
  const R = noise(7), dust = el(stage, "p-full"); for (let i = 0; i < 24; i++) { const p = el(dust), z = 3 + R() * 5, x = R() * 1080, y = 500 + R() * 1400; p.style.cssText = `position:absolute;width:${z}px;height:${z}px;border-radius:50%;background:#ffe3b0;filter:blur(${z > 6 ? 2 : 1}px)`; tl.fromTo(p, { x, y, opacity: 0 }, { keyframes: { opacity: [0, .15 + R() * .4, .1, .4, 0] }, x: x + (R() - .5) * 260, y: y - 260 - R() * 500, duration: total, ease: "none" }, 0) }
  const tile = document.createElement("canvas"); tile.width = tile.height = 256; const cx = tile.getContext("2d"), I = cx.createImageData(256, 256); for (let i = 0; i < I.data.length; i += 4) { const v = R() * 255; I.data[i] = I.data[i + 1] = I.data[i + 2] = v; I.data[i + 3] = 255 } cx.putImageData(I, 0, 0)
  const grain = el(stage); grain.style.cssText = `left:-256px;top:-256px;width:1600px;height:2440px;background:url(${tile.toDataURL()});opacity:.032`; const steps = Math.ceil(total * 8), offsets = Array.from({ length: 24 }, () => [R() * 250 | 0, R() * 250 | 0]), o1 = { k: 0 }; tl.to(o1, { k: steps, duration: total, ease: `steps(${steps})`, onUpdate() { const [x, y] = offsets[Math.round(o1.k) % 24]; grain.style.transform = `translate(${x}px,${y}px)` } }, 0)
  el(stage, "p-full").style.background = "linear-gradient(to bottom,rgba(0,0,0,.38) 0%,rgba(0,0,0,.1) 34%,rgba(0,0,0,0) 60%,rgba(0,0,0,.72) 100%)"
  // ---- the lines at the top
  const wordsEnd = N ? Math.min(spoken + .5, N.drop_at - .06) : spoken + .5, headingEnd = N ? N.peak_at - .15 : wordsEnd; for (const [kind, s] of [["p-channel", o.channel], ["p-heading", o.heading]]) if (s) { const e = el(stage, kind); e.textContent = s; tl.fromTo(e, { opacity: 0 }, { opacity: 1, duration: .7 }, .15).to(e, { opacity: 0, duration: N ? .2 : .5 }, headingEnd) }
  // ---- words: one screen for each group, each word shown when it is said
  let v = 0; const screens = o.words.map(s => {
    const large = s.startsWith("!"), c = { large, a: v, lines: [] }; let mark = ""
    for (const d of s.replace(/^!/, "").split("|")) { const r = []; for (let x of d.trim().split(/\s+/).filter(Boolean)) {
      if (!mark) { const m = x.match(/^(\*\*|\*)/); if (m) { mark = m[1]; x = x.slice(mark.length) } } const now = mark; let closes = false; if (mark) { const i = x.lastIndexOf(mark); if (i >= 0) { x = x.slice(0, i) + x.slice(i + mark.length); closes = true } }
      if (closes) mark = ""; if (!plain(x)) continue; const w = W[v]; if (!w || plain(w.s) !== plain(x)) throw Error(`the words do not match the narration at "${s}": found "${x}", the narration says "${w ? W.slice(v, v + 5).map(q => q.s).join(" ") : "nothing more"}"`)
      r.push({ x, k: now === "**" ? "b" : now ? "i" : "", w }); v++ } if (r.length) c.lines.push(r) } c.b = v; return c })
  if (v < W.length) throw Error(`the last words are missing: "${W.slice(v).map(q => q.s).join(" ")}"`)
  const count = (k) => screens.filter(c => c.lines.flat().some(q => q.k === k)).length, italics = count("i"), marked = screens.filter(c => c.lines.flat().some(q => q.k)).length
  if (screens.length > 8 && (italics > screens.length * .3 || marked > screens.length * .6)) problems.push(`too much emphasis: ${italics} screens with italics and ${marked} with any emphasis, out of ${screens.length}. Keep italics on at most ${Math.floor(screens.length * .3)} key screens and leave at least ${Math.ceil(screens.length * .4)} plain`)
  screens.forEach((c, i) => {
    const n = c.b - c.a; if (n > 11) problems.push(`the screen "${W.slice(c.a, c.b).map(q => q.s).join(" ")}" has ${n} words, split it (at most 11)`); if (c.lines.length > 2) problems.push(`the screen that starts with "${W[c.a].s}" has more than 2 lines`)
    const a = Math.max(0, W[c.a].t - .08), b = screens[i + 1] ? W[screens[i + 1].a].t - .08 : wordsEnd, e = el(stage, "clip cap p-words"); e.dataset.start = a.toFixed(3); e.dataset.duration = (b - a).toFixed(3); e.style.fontSize = (c.large ? 80 : 60) + "px"
    for (const d of c.lines) { const r = el(e, "d"); d.forEach((q, j) => { if (j) r.append(" "); const s = el(r, "w " + q.k, "span"); s.textContent = q.x.toLowerCase() === q.x || o.keepCase ? q.x : q.x.replace(/[,.;:!?…]+$/, "") ; s.textContent = s.textContent.replace(/[,.;:]+$/, ""); tl.fromTo(s, { opacity: 0, y: 16, filter: "blur(9px)" }, { opacity: 1, y: 0, filter: "blur(0px)", duration: q.k === "i" ? .3 : .2, ease: "power2.out" }, Math.max(0, q.w.t - .06)) }) }
    if (c.large) tl.fromTo(e, { scale: .96 }, { scale: 1.03, duration: b - a, ease: "power1.out" }, a)
    c.e = e })
  // ---- the end: the closing words stay with the music
  if (o.closing) { const e = el(stage, "p-closing"); e.textContent = o.closing; if (N?.hits) e.style.top = "1130px"; const w = plain(o.closing), said = plain(L.sentence.map(c => c.text).join("")); if (!said.includes(w) && !(o.channel && plain(o.channel) === w)) problems.push(`the closing words "${o.closing}" are not in the narration`); tl.fromTo(e, { opacity: 0, y: 14, filter: "blur(10px)" }, { opacity: 1, y: 0, filter: "blur(0px)", duration: .9 }, N?.hits ? N.drop_at + N.hits * P + .15 : N ? N.drop_at + .2 : spoken + .9) }
  const black = el(stage, "p-full"); black.style.background = "#000"; tl.fromTo(black, { opacity: 0 }, { opacity: 1, duration: .7, ease: "power1.in" }, total - .7)
  document.fonts.ready.then(() => { for (const c of screens) for (const d of c.e.children) { const w = d.scrollWidth, r = [...d.children].reduce((m, x) => m + x.offsetWidth, 0); if (Math.max(w, r) > 920) d.style.fontSize = Math.max(.6, 900 / Math.max(w, r)) + "em" } })
  tl.set({}, {}, total); const ready = () => window.__timelines = { stage: tl }; Promise.all([...stage.querySelectorAll("img")].map(i => (i.decoding = "sync", i.decode().catch(() => {})))).then(ready)  // recording starts once every painting is loaded
  if (problems.length) throw Error(problems.join("; ")); return tl
}
// thrown from a script inside the page, so the check can read the whole message
const report = m => { if (window.__problems) return window.__problems.push("code error: " + m); const s = document.createElement("script"); s.textContent = "throw Error(" + JSON.stringify(m) + ")"; document.body.append(s) }
window.Paintings = { show: o => { try { return show(o) } catch (e) { report(e.message) } } }
// pages of older videos call the kit by its first names
const TODAY = { sac: "color", dau: "heading", kenh: "channel", canh: "scenes", cau: "sentence", tranh: "painting", ten: "name", vung: "area", nen: "ground", chu: "words", dap: "drop", ket: "closing", hoa: "keepCase" }
const OLD_COLORS = { do: "red", dong: "bronze", tro: "grey", tim: "plum" }
const today = x => Array.isArray(x) ? x.map(today) : x && typeof x === "object" ? Object.fromEntries(Object.entries(x).map(([k, v]) => [TODAY[k] || k, today(v)])) : x
window.Tranh = { dung: o => Paintings.show({ ...today(o), color: OLD_COLORS[o.sac] || o.sac }) }
})()
