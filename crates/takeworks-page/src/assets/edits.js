/* The user's manual edit layer, laid over the picture the agent built. It runs identically when previewing, inspecting and exporting MP4.
   Move, scale and rotate use CSS's separate translate/scale/rotate, so they add to GSAP's motion instead of fighting it. */
(() => {
  const D = document, S = D.createElement("style"), E = new Map(); S.id = "tw-css"; D.head.append(S)
  let L = []
  const wording = e => e.__twT ?? (e.children.length ? "" : (e.textContent || "").trim().slice(0, 60)), classOf = e => (e.getAttribute("class") || "").replace(/\s+/g, " ").trim()
  const isScene = e => e.classList.contains("clip") && !e.classList.contains("cap") && e.dataset.label, GROUPS = { C: ".cap", K: ".clip:not(.cap):not([data-label])" }
  const anchorOf = e => { if (e.id && D.querySelectorAll("#" + CSS.escape(e.id)).length === 1) return "#" + e.id; if (e === D.body) return "B"
    if (isScene(e)) return "L" + [...D.querySelectorAll(".clip[data-label]")].filter(x => x.dataset.label === e.dataset.label).indexOf(e) + "|" + e.dataset.label
    for (const k in GROUPS) if (e.matches(GROUPS[k])) return k + [...D.querySelectorAll(GROUPS[k])].indexOf(e) }
  const pathOf = e => { const q = []; let n; while (!(n = anchorOf(e))) { const c = e.parentElement; if (!c) return null; q.unshift([...c.children].indexOf(e)); e = c } return [n, ...q] }
  const atAnchor = n => n === "B" ? D.body : n[0] === "#" ? D.getElementById(n.slice(1)) : n[0] === "L" ? [...D.querySelectorAll(".clip[data-label]")].filter(x => x.dataset.label === n.slice(n.indexOf("|") + 1))[+n.slice(1, n.indexOf("|"))] : D.querySelectorAll(GROUPS[n[0]] || "x-0")[+n.slice(1)]
  const find = o => { let e = atAnchor(o.p[0]); for (const i of o.p.slice(1)) e = e && e.children[i]
    const same = e && e.localName === o.g && classOf(e) === (o.l || "")
    if (same && (!o.d || wording(e) === o.d)) return e
    if (o.d) { const T = [...D.body.querySelectorAll(o.g)].filter(x => wording(x) === o.d); if (T.length === 1) return T[0] }  // the agent moved things around in the code but the text is unchanged
    return same && o.p.length === 1 && o.p[0][0] === "#" ? e : null }
  const r2 = v => +v.toFixed(3), FORCE = "!important", isNumber = v => typeof v === "number"
  // one colour among those a thing is made of. The places that have it are marked, HTML and SVG apart
  const PART = { f: (q, m) => `[data-tw-f${q}{background:${m}${FORCE}}[data-tw-sf${q}{fill:${m}${FORCE}}`, e: (q, m) => `[data-tw-e${q}{border-color:${m}${FORCE}}[data-tw-se${q}{stroke:${m}${FORCE}}`, t: (q, m) => `[data-tw-t${q}{color:${m}${FORCE};-webkit-text-fill-color:${m}${FORCE};fill:${m}${FORCE}}` }
  // ---- a gradient takes a new hue and stays a gradient: how see-through each stop is, and how much lighter or darker than the others, is kept
  const lin = v => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4, bent = v => 255 * (v <= .0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - .055)
  const lab = ([r, g, b]) => { [r, g, b] = [r, g, b].map(lin); const l = Math.cbrt(.4122214708 * r + .5363325363 * g + .0514459929 * b), m = Math.cbrt(.2119034982 * r + .6806995451 * g + .1073969566 * b), s = Math.cbrt(.0883024619 * r + .2817188376 * g + .6299787005 * b)
    return [.2104542553 * l + .793617785 * m - .0040720468 * s, 1.9779984951 * l - 2.428592205 * m + .4505937099 * s, .0259040371 * l + .7827717662 * m - .808675766 * s] }
  const line = (L, a, b) => { const l = (L + .3963377774 * a + .2158037573 * b) ** 3, m = (L - .1055613458 * a - .0638541728 * b) ** 3, s = (L - .0894841775 * a - 1.291485548 * b) ** 3
    return [4.0767416621 * l - 3.3077115913 * m + .2309699292 * s, -1.2684380046 * l + 2.6097574011 * m - .3413193965 * s, -.0041960863 * l - .7034186147 * m + 1.707614701 * s] }
  const rgb = (L, a, b) => { let k = 1; const fits = q => line(L, a * q, b * q).every(v => v > -.0005 && v < 1.0005); if (!fits(1)) { let lo = 0, hi = 1; for (let i = 0; i < 14; i++) { k = (lo + hi) / 2; fits(k) ? lo = k : hi = k } k = lo }
    return line(L, a * k, b * k).map(v => Math.round(bent(Math.min(1, Math.max(0, v))))) }
  const middle = Q => { let w = 0; const m = [0, 0, 0]; Q.forEach(q => { const k = (q[3] || 1e-6) * (q[4] || 1); w += k; lab(q).forEach((v, i) => m[i] += v * k) }); return m.map(v => v / w) }
  const tint = (Q, colour) => { const to = lab([1, 3, 5].map(i => parseInt(colour.slice(i, i + 2), 16))), P = Q.map(lab), L0 = middle(Q)[0], C = P.map(p => Math.hypot(p[1], p[2])), most = Math.max(...C)
    const L = P.map(p => to[0] + p[0] - L0), seen = L.filter((_, i) => Q[i][3] > 0), hi = Math.max(...seen, 0), lo = Math.min(...seen, 1), by = hi > 1 ? 1 - hi : lo < 0 ? -lo : 0
    return Q.map((q, i) => { const k = most < .02 ? 1 : C[i] / most; return [...rgb(Math.min(1, Math.max(0, L[i] + by)), to[1] * k, to[2] * k), q[3]] }) }
  let dot; const read = c => { const m = /^rgba?\(([\d.]+)[, ]+([\d.]+)[, ]+([\d.]+)(?:[,/ ]+([\d.]+))?\)/.exec(c); if (m) return [+m[1], +m[2], +m[3], m[4] === undefined ? 1 : +m[4]]
    dot ??= Object.assign(D.createElement("canvas"), { width: 1, height: 1 }).getContext("2d", { willReadFrequently: true }); dot.clearRect(0, 0, 1, 1); dot.fillStyle = "#0000"; dot.fillStyle = c; dot.fillRect(0, 0, 1, 1); const [r, g, b, a] = dot.getImageData(0, 0, 1, 1).data; return [r, g, b, a / 255] }
  const COLOURS = /url\((?:"[^"]*"|[^)]*)\)|\b(?:rgba?|color|oklch|oklab|lab|lch)\([^()]*\)/g, isUrl = t => t.startsWith("url(")
  /** The gradient a place is painted with, null without one. */
  const paint = (x, k) => { const s = getComputedStyle(x); if (x.ownerSVGElement) { const v = k === "e" ? s.stroke : s.fill, id = /^url\(["']?#([^"')]+)/.exec(v), g = id && D.getElementById(id[1]); return g && /^(linear|radial)Gradient$/.test(g.localName) ? { key: v, g } : null }
    return k !== "e" && /gradient\(/.test(s.backgroundImage) ? { key: s.backgroundImage + s.backgroundColor, image: s.backgroundImage, back: read(s.backgroundColor) } : null }
  const stopsOf = g => { for (let i = 0; g && i < 6; i++) { const T = [...g.children].filter(c => c.localName === "stop"); if (T.length) return T; const h = g.getAttribute("href") || g.getAttributeNS("http://www.w3.org/1999/xlink", "href"); g = h && h[0] === "#" ? D.getElementById(h.slice(1)) : null } return [] }
  const stopColour = t => { const s = getComputedStyle(t), c = read(s.stopColor); c[3] *= +s.stopOpacity; return c }
  const coloursOf = p => p.g ? stopsOf(p.g).map(stopColour) : [...(p.image.match(COLOURS) || []).filter(t => !isUrl(t)).map(read), ...(p.back[3] ? [[...p.back, 3]] : [])]
  /** For the editor: how see-through it is where it is most, and the colour it is all in all. */
  const mix = (x, k) => { const p = paint(x, k), Q = p ? coloursOf(p) : []; if (!Q.length) return null; const m = middle(Q); return { key: p.key, least: p.back && p.back[3] > .99 ? 1 : Math.min(...Q.map(q => q[3])), light: m[0], hue: "#" + rgb(...m).map(v => v.toString(16).padStart(2, "0")).join("") } }
  // each place gets a gradient of its own next to the one of the page, which others may use too. Where it lies and how it moves it still takes from there
  const KEPT = new Map(), NS = "http://www.w3.org/2000/svg", inline = x => x.style.background + x.style.backgroundImage + x.style.fill + x.style.stroke; let own = null, base = "", more = ""
  const keepGradients = () => { if (!KEPT.size) return
    const late = [...KEPT.values()].filter(r => r.was !== inline(r.x)); if (late.length) { S.disabled = true; for (const r of late) { r.p = paint(r.x, r.k); r.was = inline(r.x) } S.disabled = false }
    const rules = [], known = new Map(); for (const [v, r] of KEPT) { const q = `[${r.a}="${v}"]`, p = r.p
      if (!p) { rules.push(PART[r.k](`="${v}"]`, r.m)); continue }
      if (!p.g) { const Q = coloursOf(p), N = tint(Q, r.m), css = c => `rgba(${c.join(",")})`; let i = 0; rules.push(`${q}{background-image:${p.image.replace(COLOURS, t => isUrl(t) ? t : css(N[i++]))}${FORCE}${p.back[3] ? `;background-color:${css(N.at(-1))}${FORCE}` : ""}}`); continue }
      if (!own) { own = D.createElementNS(NS, "svg"); own.setAttribute("style", "position:absolute;width:0;height:0;overflow:hidden"); own.setAttribute("aria-hidden", "true"); D.body.append(own) }
      let g = r.copy; if (!g || !g.isConnected) { g = r.copy = D.createElementNS(NS, p.g.localName); g.id = "tw-g-" + v; g.setAttribute("href", "#" + p.g.id); own.append(g) }
      let T = known.get(p.g); T || known.set(p.g, T = stopsOf(p.g).map(t => [t, stopColour(t)])); while (g.children.length > T.length) g.lastChild.remove()
      tint(T.map(t => t[1]), r.m).forEach((c, i) => { const t = g.children[i] || g.appendChild(D.createElementNS(NS, "stop")), put = (n, v) => t.getAttribute(n) !== v && t.setAttribute(n, v); put("offset", T[i][0].getAttribute("offset") || "0"); put("stop-color", `rgb(${c.slice(0, 3).join(",")})`); put("stop-opacity", String(+c[3].toFixed(4))) })
      rules.push(`${q}{${r.k === "e" ? "stroke" : "fill"}:url(#${g.id})${FORCE}}`) }
    const now = rules.join("\n"); if (now !== more) { more = now; S.textContent = base + "\n" + more } }
  const MARKS = new Map(), mark = (e, o) => (o.cs || []).forEach((c, n) => { let j = 0; for (const at of c.at) {
    let x = e; for (const i of at ? at.split("/") : []) x = x && x.children[+i]; j++; if (!x) continue
    if (c.g) { const a = "data-tw-" + (x.ownerSVGElement && c.k !== "t" ? "s" : "") + c.k, v = `${o.i}-${n}-${j}`, r = KEPT.get(v); if (!r || r.x !== x) { r?.copy?.remove(); KEPT.set(v, { x, a, k: c.k, m: c.m }) } if (x.getAttribute(a) !== v) { x.setAttribute(a, v); MARKS.set(x, (MARKS.get(x) || new Set()).add(a)) } continue }
    const a = "data-tw-" + (x.ownerSVGElement && c.k !== "t" ? "s" : "") + c.k, v = `${o.i}-${n}`; if (x.getAttribute(a) !== v) { x.setAttribute(a, v); MARKS.set(x, (MARKS.get(x) || new Set()).add(a)) } } })
  // ---- points: a value at some pictures, counted from the first one of the scene. What it is at any other comes from here alone, for the window, the finished file and the agent's photos
  const EASES = { linear: t => t, smooth: t => t * t * (3 - 2 * t), in: t => t * t, out: t => t * (2 - t), hold: () => 0 }
  const between = (K, n) => { const i = K.findIndex(k => k.at > n), b = K[i], a = i < 0 ? K.at(-1) : K[i - 1]; return !a ? b.value : !b ? a.value : a.value + (b.value - a.value) * (EASES[a.ease] || EASES.smooth)((n - a.at) / (b.at - a.at)) }
  /** Moved, size, turned and how much of it is seen, at this picture of its scene. */
  const pose = (o, n) => { const v = (k, usual) => o.keys?.[k]?.length ? between(o.keys[k], n) : isNumber(o[k]) ? o[k] : usual; return { x: v("x", 0), y: v("y", 0), s: v("s", 1), r: v("r", 0), o: v("o", 1) } }
  const picture = () => Math.floor((window.__now ?? 0) * 30 + .001), since = e => Math.round(+(e.closest(".clip[data-start]")?.dataset.start || 0) * 30)
  // fonts of the app. They lie next to the page, so they are the same on every computer
  const FONTS = { "TW BeVietnam": "BeVietnamPro-ExtraBold.ttf", "TW BeVietnam Medium": "BeVietnamPro-Medium.ttf", "TW Anton": "Anton.ttf", "TW Phudu": "Phudu.ttf", "TW Fraunces": "Fraunces.ttf", "TW SpaceGrotesk": "SpaceGrotesk.ttf", "TW PatrickHand": "PatrickHand-Regular.ttf", "TW JetBrainsMono": "JetBrainsMono.ttf" }
  const RANGE = { "TW Phudu": "300 900", "TW Fraunces": "100 900", "TW SpaceGrotesk": "300 700", "TW JetBrainsMono": "100 800" }, familyOf = f => FONTS[f] ? `"${f}",sans-serif` : f
  const faces = () => [...new Set(L.map(o => o.f).filter(f => FONTS[f]))].map(f => `@font-face{font-family:"${f}";src:url(kit/${FONTS[f]});font-weight:${RANGE[f] || "100 900"}}`).join("")
  const isWords = o => o.k === "text" || o.k === "captions", SHADE = "b3" // how much of a shadow is seen
  /** What is done to the finished look of a thing. It comes after what the page does itself. */
  const filterOf = o => { if (o.i === "cap") return ""; const a = [], n = v => r2(1 + v)
    if (o.light) a.push(`brightness(${n(o.light * .7)})`); if (o.contrast) a.push(`contrast(${n(o.contrast * .7)})`); if (o.saturation) a.push(`saturate(${n(o.saturation)})`); if (o.blur) a.push(`blur(${o.blur}px)`)
    if (o.shadow && (o.v || !isWords(o))) a.push(`drop-shadow(0 12px 14px ${o.shadow}${SHADE})`)
    return a.join(" ") }
  // WebKit leaves such functions out inside of a drawing, so there the same is done with a filter of its own
  const LENSES = new Map(); let lenses = null
  const lensOf = (o, e) => { const K = D.createElementNS.bind(D, "http://www.w3.org/2000/svg"), put = (x, A) => { for (const k in A) x.setAttribute(k, A[k]); return x }
    if (!lenses) { lenses = K("svg"); lenses.setAttribute("style", "position:absolute;width:0;height:0;overflow:hidden"); lenses.setAttribute("aria-hidden", "true"); D.body.append(lenses) }
    let f = LENSES.get(o.i); if (!f) { f = lenses.appendChild(put(K("filter"), { id: "tw-l-" + o.i, filterUnits: "userSpaceOnUse", "color-interpolation-filters": "sRGB" })); LENSES.set(o.i, f)
      const slope = (m, b) => { const t = f.appendChild(K("feComponentTransfer")); for (const c of "RGB") t.append(put(K("feFunc" + c), { type: "linear", slope: r2(m), intercept: r2(b) })) }
      if (o.light) slope(1 + o.light * .7, 0); if (o.contrast) { const m = 1 + o.contrast * .7; slope(m, (1 - m) / 2) }
      if (o.saturation) f.append(put(K("feColorMatrix"), { type: "saturate", values: r2(1 + o.saturation) })); if (o.blur) f.append(put(K("feGaussianBlur"), { stdDeviation: o.blur }))
      if (o.shadow) f.append(put(K("feDropShadow"), { dx: 0, dy: 12, stdDeviation: 14, "flood-color": o.shadow, "flood-opacity": .7 })) }
    let b; try { b = e.getBBox() } catch { return "" } const gap = 60 + 3 * (o.blur || 0) + (parseFloat(getComputedStyle(e).strokeWidth) || 0), at = [b.x - gap, b.y - gap, b.width + 2 * gap, b.height + 2 * gap].map(r2).join()
    if (f.__at !== at) { f.__at = at; const [x, y, width, height] = at.split(","); put(f, { x, y, width, height }) }
    return `url(#tw-l-${o.i})` }
  const isLive = o => o.i !== "cap" && (!!filterOf(o) || isNumber(o.o) || Object.values(o.keys || {}).some(K => K.length))
  const place = (o, p) => { const a = [], { s } = p; let { x, y } = p; const g = p.r * Math.PI / 180, fx = o.mirror_x ? -s : s, fy = o.mirror_y ? -s : s
    if (o.v && o.c && (fx !== 1 || fy !== 1 || g)) { const [cx, cy] = o.c, C = Math.cos(g), N = Math.sin(g); x += cx - (C * fx * cx - N * fy * cy); y += cy - (N * fx * cx + C * fy * cy) } // SVG rotates around origin 0 0, compensate so it looks like rotating around the center
    if (x || y) a.push(`translate:${r2(x)}px ${r2(y)}px${FORCE}`); if (fx !== 1 || fy !== 1) a.push(`scale:${r2(fx)}${fx === fy ? "" : " " + r2(fy)}${FORCE}`); if (p.r) a.push(`rotate:${r2(p.r)}deg${FORCE}`); return a }
  // those that change have rules of their own, written for every picture. How much is seen multiplies with what the agent made of it
  const M = D.createElement("style"), LIVE = new Map(); M.id = "tw-moves"; S.after(M)
  const move = (o, e) => { const q = LIVE.get(o.i); if (!q) return; const p = pose(o, picture() - since(e)), a = place(o, p)
    if (p.o !== 1) { let own = e.style.opacity || e.getAttribute("opacity"); if (!own) { if (q.own === undefined) { q.rule.style.removeProperty("opacity"); q.was = ""; q.own = getComputedStyle(e).opacity } own = q.own } a.push(`opacity:${+((Number.isFinite(+own) ? +own : 1) * p.o).toFixed(4)}${FORCE}`) }
    let look = filterOf(o); if (look && o.v) look = lensOf(o, e); if (look) { let own = e.style.filter; if (!own) { if (q.look === undefined) { q.rule.style.removeProperty("filter"); q.was = ""; q.look = getComputedStyle(e).filter } own = q.look } a.push(`filter:${own && own !== "none" ? own + " " : ""}${look}${FORCE}`) }
    const css = `transition:none${FORCE};${a.join(";")}`; if (css !== q.was) { q.was = css; q.rule.style.cssText = css } }
  const ruleFor = o => {
    const q = o.i === "cap" ? ".cap" : `[data-tw="${o.i}"]`, live = isLive(o), a = live ? [] : place(o, pose(o, 0))
    if (o.n && (a.length || live)) a.push(`display:inline-block${FORCE}`)
    if (o.m) a.push(o.k === "visuals" ? (o.v ? `fill:${o.m}${FORCE}` : `background:${o.m}${FORCE}`) : `color:${o.m}${FORCE};-webkit-text-fill-color:${o.m}${FORCE};fill:${o.m}${FORCE}`)
    if (o.a) a.push(`text-align:${o.a}${FORCE};justify-content:${o.a}${FORCE};justify-items:${o.a}${FORCE}`); if (isNumber(o.b)) a.push(`border-radius:${o.b}px${FORCE}`); if ((o.t || "").includes("\n")) a.push(`white-space:pre-line${FORCE}`)
    if (o.plate && !o.v) a.push(`background:${o.plate}${FORCE};box-shadow:0 0 0 .16em ${o.plate}${FORCE};border-radius:.1em${FORCE};-webkit-box-decoration-break:clone;box-decoration-break:clone`)
    if (o.border) { const w = o.border_width || 8; a.push(o.v ? `stroke:${o.border}${FORCE};stroke-width:${w}px${FORCE}` : `outline:${w}px solid ${o.border}${FORCE};outline-offset:-${w}px${FORCE}`) }
    const t = []; if (isWords(o)) { const w = 2 * (o.outline_width || 6)
      if (o.f) t.push(`font-family:${familyOf(o.f)}${FORCE}`); if (o.weight) t.push(`font-weight:${o.weight}${FORCE}`); if (o.italic != null) t.push(`font-style:${o.italic ? "italic" : "normal"}${FORCE}`)
      if (o.upper != null) t.push(`text-transform:${o.upper ? "uppercase" : "none"}${FORCE}`); if (isNumber(o.spacing)) t.push(`letter-spacing:${o.spacing}em${FORCE}`); if (isNumber(o.leading) && !o.v) t.push(`line-height:${o.leading}${FORCE}`)
      // half of the edge lies under the letters, so it is drawn twice as thick
      if (o.outline) t.push(o.v ? `stroke:${o.outline}${FORCE};stroke-width:${w}px${FORCE};stroke-linejoin:round;paint-order:stroke${FORCE}` : `-webkit-text-stroke:${w}px ${o.outline}${FORCE};stroke-linejoin:round;paint-order:stroke fill${FORCE}`)
      if (o.shadow && !o.v) t.push(`text-shadow:0 .05em .12em ${o.shadow}${SHADE}${FORCE}`) }
    return `${q}{${a.join(";")}}` + (t.length ? `${q},${q} *{${t.join(";")}}` : "") + (o.hidden ? `${q},${q} *{visibility:hidden${FORCE}}` : "") + (o.cs || []).map((c, n) => c.g ? "" : PART[c.k](`="${o.i}-${n}"]`, c.m)).join("")
  }
  const apply = () => { for (const o of L) { if (o.i === "cap") continue
    let e = E.get(o.i); if (!e || !e.isConnected) { e = find(o); if (!e) { E.delete(o.i); continue } e.setAttribute("data-tw", o.i); E.set(o.i, e) }
    move(o, e)
    if (o.cs) mark(e, o)
    if (o.t != null) { e.__twT ??= wording(e); e.__twG ??= e.textContent; if (e.textContent !== o.t) e.textContent = o.t }
    if (o.u) { e.__twU ??= e.getAttribute("src"); if (e.getAttribute("src") !== o.u) e.setAttribute("src", o.u) } }
    keepGradients() }
  const setEdits = list => { for (const [x, A] of MARKS) for (const a of A) x.removeAttribute(a); MARKS.clear(); KEPT.clear(); own?.replaceChildren(); lenses?.replaceChildren(); LENSES.clear(); more = ""; const byId = new Map(list.map(o => [o.i, o]))
    for (const [i, e] of E) { const o = byId.get(i); if (e.__twG != null && o?.t == null) { e.textContent = e.__twG; delete e.__twG; delete e.__twT } if (e.__twU != null && !o?.u) { e.setAttribute("src", e.__twU); delete e.__twU } if (!o) { e.removeAttribute("data-tw"); E.delete(i) } }
    L = list; S.textContent = base = faces() + L.map(ruleFor).join("\n")
    const V = L.filter(isLive); LIVE.clear(); M.textContent = V.map(o => `[data-tw="${o.i}"]{}`).join("\n"); V.forEach((o, i) => LIVE.set(o.i, { rule: M.sheet.cssRules[i], was: "" })); apply() }
  window.__tw = { pose, picture, since, mix, light: c => lab(read(c))[0], setEdits, apply, pathOf, wording, classOf, get L() { return L }, lost: () => L.filter(o => o.i !== "cap" && !E.get(o.i)?.isConnected).map(o => o.i) }
  let settle = window.__twWait // the camera calls __twWait after every seek: text that changes with time or late-created elements can still be adjusted before the capture
  Object.defineProperty(window, "__twWait", { configurable: true, get: () => async () => { apply(); if (settle) await settle() }, set: f => { settle = f } })
  // and it defines __twShow, which shows a second. That is how the points know which picture it is
  let show = window.__twShow
  Object.defineProperty(window, "__twShow", { configurable: true, get: () => show && (t => { window.__now = t; return show(t) }), set: f => { show = f } })
  const n = D.getElementById("tw-edits"); setEdits(n ? JSON.parse(n.textContent) : [])
})()
