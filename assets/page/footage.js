// Plays the user's own clips on canvases: <canvas class="footage" data-clip="beach-1" data-at="3.2" data-for="4" width="1080" height="1920"></canvas>
// Call Footage.start(tl) once, after the timeline is built. Preview lets a hidden video run and only pulls it back when it drifts; export draws one still per frame, so it is exact.
const Footage = (() => {
  const FPS = 30, L = []
  const frame = (o, t) => Math.max(0, Math.min(Math.floor((t - o.at) * FPS + .02), Math.round(o.dur * FPS) - 1))
  const paint = (o, g, w, h) => { const c = o.c, k = Math[o.fit === "contain" ? "min" : "max"](c.width / w, c.height / h); o.x.clearRect(0, 0, c.width, c.height); o.x.drawImage(g, (c.width - w * k) / 2, (c.height - h * k) / 2, w * k, h * k) }
  const seek = (o, n) => { const s = n / FPS + .012; if (Math.abs(o.v.currentTime - s) > .004) o.v.currentTime = s }
  const on = (o, t) => { const y = t >= o.at - .001 && t < o.at + o.dur; o.c.style.visibility = y ? '' : 'hidden'; return y }
  function show(t) {
    if (window.__twRecord) return
    const now = performance.now()
    for (const o of L) {
      if (!on(o, t)) { o.v.pause(); if (t < o.at && o.at - t < 2) seek(o, 0); continue }
      const d = t - o.last, running = d > 0 && d < .25 && now - o.clock < 250; o.last = t; o.clock = now; clearTimeout(o.stop)
      if (running) { if (o.v.paused) o.v.play().catch(() => {}); if (Math.abs(o.v.currentTime - (t - o.at)) > .14) o.v.currentTime = t - o.at + .03; paint(o, o.v, o.v.videoWidth || 16, o.v.videoHeight || 9) }
      else { o.v.pause(); seek(o, frame(o, t)) }
      o.stop = setTimeout(() => { o.v.pause(); seek(o, frame(o, t)) }, 160)
    }
  }
  // null: there is no such picture. One that is only slow is asked for again: on a busy computer it must not count as missing
  const load = (o, n) => new Promise((ok, slow) => { const i = new Image(), late = setTimeout(slow, 4000); i.onload = () => { clearTimeout(late); ok(i) }; i.onerror = () => { clearTimeout(late); ok(null) }; i.src = `clips/${o.clip}/${String(n + 1).padStart(5, "0")}.jpg` })
  const still = async (o, n) => { for (let k = 0; k < 4; k++) try { return await load(o, n) } catch {} throw Error(`${o.clip}: frame ${n} does not open`) }
  // A seek ends before its frame can be drawn, and the first frame of a page can take a second: drawn too early it is black. So wait until the browser reports the frame.
  let reports = "requestVideoFrameCallback" in HTMLVideoElement.prototype
  const rest = (ms) => new Promise((r) => setTimeout(r, ms))
  async function shown(v, t) {
    for (let k = 0; k < 3; k++) {
      let seen = !reports, over = false
      const t0 = performance.now(), watch = (_, f) => { if (Math.abs(f.mediaTime - t) < .1) seen = true; else if (!over) v.requestVideoFrameCallback(watch) }
      if (reports) v.requestVideoFrameCallback(watch)
      const sought = new Promise((r) => v.addEventListener("seeked", r, { once: true })); v.currentTime = t + k * .001; await Promise.race([sought, rest(4000)])
      while ((!seen || v.seeking) && performance.now() - t0 < 4000) await rest(10)
      over = true; if (seen && !v.seeking) break
      if (!v.seeking) reports = false
    }
    await rest(30)
  }
  async function exact(t) {
    for (const o of L.filter((o) => on(o, t))) {
      const n = frame(o, t); o.v.pause(); if (o.stills === undefined) o.stills = !!(await still(o, 0))
      if (o.stills) { const i = (await still(o, n)) ?? o.prev; if (!i) throw Error(`${o.clip}: frame ${n} did not open`); o.prev = i; paint(o, i, i.naturalWidth, i.naturalHeight); continue }
      await o.ready; await shown(o.v, n / FPS + .012); paint(o, o.v, o.v.videoWidth || 16, o.v.videoHeight || 9)
    }
  }
  function start(tl) {
    for (const c of document.querySelectorAll("canvas.footage")) {
      const v = document.createElement("video"), d = c.dataset, o = { c, x: c.getContext("2d"), v, clip: d.clip, at: +d.at || 0, dur: +d.for || 1, fit: d.fit, last: -1, clock: 0, stop: 0 }
      v.muted = true; v.playsInline = true; v.preload = "auto"; v.src = `clips/${o.clip}.mp4`; v.style.cssText = "position:absolute;width:2px;height:2px;opacity:0;pointer-events:none"; document.body.append(v)
      o.ready = new Promise((r) => { v.addEventListener("loadeddata", r, { once: true }); setTimeout(r, 8000) })
      v.addEventListener("loadeddata", () => { if (!window.__twRecord) seek(o, 0) }, { once: true }); v.addEventListener("seeked", () => { if (!window.__twRecord) paint(o, v, v.videoWidth || 16, v.videoHeight || 9) }); L.push(o)
    }
    const end = Math.max(tl.duration(), ...L.map((o) => o.at + o.dur)); tl.to({}, { duration: end, ease: "none", onUpdate: () => show(tl.time()) }, 0)
    const before = window.__twWait; window.__twWait = async () => { window.__twRecord = 1; if (before) await before(); await exact(tl.time()) }
  }
  return { start }
})()
