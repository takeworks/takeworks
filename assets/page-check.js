// Which words of a page are visible, and whether they are cut off, covered by a picture, or under the TikTok, Reels and Shorts buttons.
// Safe zone, reported only with TAKEWORKS_KEEP_CLEAR=1 (#SafeZone) and for 1080x1920: top 212, right 927 (from y 803), bottom 1520. Measured on the ink, not on the box.
// What a mask hides (overflow, clip-path, mask) is not seen. Text that moves between two nearby moments is coming in or going out, and is not judged.
// One function without a name: the programs that photograph a page put it into the page.
() => (async () => { const visible = e => { let o = 1; for (let x = e; x && x.nodeType == 1; x = x.parentElement) o *= +getComputedStyle(x).opacity; return o }, SHAPE = /^(path|rect|circle|ellipse|polygon|image|img|text|tspan)$/i
  // What is seen of an element: its box, cut by every parent that hides what lies outside it.
  const seen = e => { const b = e.getBoundingClientRect(), v = { l: b.left, t: b.top, r: b.right, b: b.bottom }
    for (let x = e; x && x != document.documentElement; x = x.parentElement) { const c = getComputedStyle(x); if (!/hidden|clip|scroll|auto/.test(c.overflowX + ' ' + c.overflowY) && (!c.clipPath || c.clipPath == 'none') && (!c.maskImage || c.maskImage == 'none') && (!c.webkitMaskImage || c.webkitMaskImage == 'none')) continue; const p = x.getBoundingClientRect(); v.l = Math.max(v.l, p.left); v.t = Math.max(v.t, p.top); v.r = Math.min(v.r, p.right); v.b = Math.min(v.b, p.bottom) }
    return v }
  const same = (a, b) => Math.abs(a.l - b.l) <= 2 && Math.abs(a.t - b.t) <= 2 && Math.abs(a.r - b.r) <= 2 && Math.abs(a.b - b.b) <= 2, found = []
  for (const e of document.querySelectorAll('body *')) { if (/^(script|style|title|defs|desc)$/i.test(e.tagName) || e.closest('defs,clipPath,mask')) continue; const s = [...e.childNodes].filter(x => x.nodeType == 3).map(x => x.data).join(' ').replace(/\s+/g, ' ').trim(); if (!s) continue
    const c = getComputedStyle(e); if (c.visibility == 'hidden' || c.display == 'none' || visible(e) < .5) continue; const v = seen(e); if (v.r - v.l < 2 || v.b - v.t < 2 || v.r < 0 || v.l > innerWidth || v.b < 0 || v.t > innerHeight) continue
    const b = e.getBoundingClientRect(), cut = v.l < -6 || v.r > innerWidth + 6 || v.t < -6 || v.b > innerHeight + 6; let covered = 0
    for (const k of [.2, .5, .8]) { const x = v.l + (v.r - v.l) * k, y = v.t + (v.b - v.t) * .5; if (x < 0 || y < 0 || x >= innerWidth || y >= innerHeight) continue; const L = document.elementsFromPoint(x, y), i = L.findIndex(q => q == e || e.contains(q)); if (i > 0 && L.slice(0, i).some(q => SHAPE.test(q.tagName) && !q.contains(e) && !/^(text|tspan)$/i.test(q.tagName) && getComputedStyle(q).fill != 'none' && +(getComputedStyle(q).fillOpacity) > .6 && visible(q) > .7)) covered++ }
    let area = ''; if (innerWidth == 1080 && innerHeight == 1920 && !cut) for (const n of e.childNodes) { if (n.nodeType != 3 || !n.data.trim()) continue; const g = document.createRange(), x = (window.__ruler ??= document.createElement('canvas').getContext('2d')); g.selectNodeContents(n); x.font = `${c.fontStyle} ${c.fontWeight} ${c.fontSize} ${c.fontFamily}`; const m = x.measureText(c.textTransform == 'uppercase' ? n.data.trim().toUpperCase() : n.data.trim()), lineHeight = m.fontBoundingBoxAscent + m.fontBoundingBoxDescent; for (const q of g.getClientRects()) { if (q.width < 2) continue; const k = q.height / lineHeight, inkTop = q.top + (m.fontBoundingBoxAscent - m.actualBoundingBoxAscent) * k, inkBottom = q.top + (m.fontBoundingBoxAscent + m.actualBoundingBoxDescent) * k; if (inkTop < 208) area = 'is under the top bar of Reels, move it below y=212'; else if (inkBottom > 1524) area = 'is under the description on TikTok, move it above y=1520'; else if (q.right > 931 && inkBottom > 803) area = 'is under the like and comment buttons, keep it left of x=927' } }
    found.push({ e, s, area, cap: !!e.closest('.cap'), cut, covered: covered > 1, small: b.height < 26, v }) }
  // Text that would be reported is looked at again a moment later: one that moved is coming in or going out.
  const bad = found.filter(x => x.cut || x.covered || x.area || x.small), moving = new Set()
  if (bad.length) { const look = () => { for (const x of bad) if (!same(seen(x.e), x.v)) moving.add(x.e) }
    if (typeof window.__twShow == 'function' && typeof window.__twTime == 'number') { const t = window.__twTime
      try { for (const at of [t + 0.2, t - 0.2]) if (at >= 0) { window.__twShow(at); look() } }
      finally { window.__twShow(t); if (window.__twFootage) await window.__twFootage().catch(() => {}) }
      await new Promise(r => setTimeout(r, 120)); look()
    } else { await new Promise(r => setTimeout(r, 200)); look() }
    for (const x of bad) if (moving.has(x.e)) { x.cut = x.covered = x.small = false; x.area = '' } }
  return found.map(({ e, v, ...x }) => x) })()
