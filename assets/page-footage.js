// Makes sure that footage on a photo is the footage of exactly that moment.
// The player of WebKit can stall for good, mostly in a page that counts as hidden: a seek ends at once, currentTime is right, and the picture stays the old one or black. Waiting or playing does not help, loading the file again does.
// The programs that photograph and record a page put this into it before its own scripts, so it also helps pages made earlier. After a page has drawn, they ask __twFootage().
(() => {
  const V = HTMLVideoElement.prototype, D = CanvasRenderingContext2D.prototype, draw = D.drawImage, ask = V.requestVideoFrameCallback
  if (!ask) return
  const PATIENCE = [700, 1500, 3000, 4000], known = new WeakMap(), rest = ms => new Promise(r => setTimeout(r, ms)); let drawn = new Map()
  const about = v => { let s = known.get(v); if (!s) known.set(v, s = { asked: null, shows: -1, reports: 0, isAsking: false, work: null }); return s }
  // The moment the page asked for: a file the browser cannot move in goes back to 0 by itself
  const M = HTMLMediaElement.prototype, time = Object.getOwnPropertyDescriptor(M, 'currentTime')
  Object.defineProperty(M, 'currentTime', { ...time, set(t) { if (this instanceof HTMLVideoElement) about(this).asked = t; time.set.call(this, t) } })
  const moment = v => { const { asked } = about(v); return asked === null || !v.paused ? v.currentTime : Math.max(0, Math.min(asked, v.duration || asked)) }
  const isThere = v => { const late = moment(v) - about(v).shows; return !v.seeking && late > -.003 && late < .042 }
  // Remembers which frame a player really shows. Asked only while one is awaited: a question that is always open makes WebKit miss the first seek
  const note = (v, frame) => { const s = about(v); s.shows = frame.mediaTime; s.reports++ }
  const watch = v => { const s = about(v); if (s.isAsking) return; s.isAsking = true; ask.call(v, (_, frame) => { s.isAsking = false; note(v, frame); if (!isThere(v)) watch(v) }) }
  V.requestVideoFrameCallback = function (tell) { return ask.call(this, (now, frame) => { note(this, frame); tell(now, frame) }) }
  async function reload(v, t) {
    const loaded = new Promise(r => v.addEventListener('loadeddata', r, { once: true })); v.load(); await Promise.race([loaded, rest(3000)]); v.currentTime = t }
  async function bring(v) {
    const s = about(v); let before = -1
    for (const [i, patience] of PATIENCE.entries()) {
      if (isMissing(v)) return false
      const t0 = performance.now(), n = s.reports; if (i) await reload(v, moment(v)); if (!isThere(v)) watch(v)
      while (!isThere(v) && performance.now() - t0 < patience) await rest(5)
      if (isThere(v)) return true
      // the same frame again from a player just loaded: this file has frames that stay longer
      if (i && !v.seeking && s.reports > n && s.shows > 0 && s.shows === before) return true
      before = s.shows
    }
    return false }
  const isMissing = v => v.error || v.networkState === HTMLMediaElement.NETWORK_NO_SOURCE || !v.currentSrc  // said elsewhere, and no wait helps
  const get = v => { const s = about(v); return s.work ??= bring(v).finally(() => { s.work = null }) }
  addEventListener('seeking', e => { if (window.__twRecord && e.target instanceof HTMLVideoElement) watch(e.target) }, true)
  addEventListener('seeked', e => { if (window.__twRecord && e.target instanceof HTMLVideoElement && e.target.paused) get(e.target) }, true)
  D.drawImage = function (picture, ...where) { if (picture instanceof HTMLVideoElement) drawn.set(this, [picture, where, isThere(picture)]); return draw.call(this, picture, ...where) }
  // Whether all footage drawn since the last call is that of its moment. What was drawn too early is drawn again.
  window.__twFootage = async () => {
    const all = drawn; drawn = new Map()
    for (const [canvas, [v, where, wasThere]] of all) { if (wasThere || isMissing(v)) continue; if (!await get(v)) return isMissing(v); await rest(30); draw.call(canvas, v, ...where) }
    return true }
})()
