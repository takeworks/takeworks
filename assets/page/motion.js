/* Motion: timelines that can jump to any second.
 *
 * The recorder and the preview ask a page for one moment at a time, in any order. So everything here is
 * computed from a time: Motion.timeline({paused: true}).to(...), then timeline.time(3.2).
 * Method names follow the common to / from / fromTo / set style, so animators and agents know them already.
 * Part of TakeWorks, AGPL-3.0. */
(() => {
"use strict"
const TINY = 1e-7, HALF_PI = Math.PI / 2
const round = n => Math.round(n * 1e4) / 1e4
const isText = v => typeof v === "string", isNumber = v => typeof v === "number", isElement = v => v instanceof Element
const problem = text => console.error("Motion: " + text)

// ---- eases

const BACK = 1.70158
/** Each is the "in" half. "out" and "inOut" are made from it. */
const IN = {
  power1: () => p => p ** 2, power2: () => p => p ** 3, power3: () => p => p ** 4, power4: () => p => p ** 5,
  sine: () => p => 1 - Math.cos(p * HALF_PI),
  circ: () => p => 1 - Math.sqrt(1 - p * p),
  // shifted and stretched, because the plain curve starts a little above 0
  expo: () => p => (2 ** (10 * p) - 1) / 1023,
  back: (s = BACK) => p => p * p * ((s + 1) * p - s),
  bounce: () => p => 1 - bounceOut(1 - p),
}
Object.assign(IN, { quad: IN.power1, cubic: IN.power2, quart: IN.power3, quint: IN.power4, strong: IN.power4 })
function bounceOut(p) {
  const a = 7.5625, b = 2.75
  if (p < 1 / b) return a * p * p
  if (p < 2 / b) return a * (p -= 1.5 / b) * p + .75
  if (p < 2.5 / b) return a * (p -= 2.25 / b) * p + .9375
  return a * (p -= 2.625 / b) * p + .984375
}
function elasticOut(amplitude = 1, period = .3) {
  const a = Math.max(1, amplitude), k = 2 * Math.PI / (period / Math.min(1, amplitude)), shift = Math.asin(1 / a) / k
  return p => p <= 0 ? 0 : p >= 1 ? 1 : a * 2 ** (-10 * p) * Math.sin((p - shift) * k) + 1
}
const flip = f => p => 1 - f(1 - p)
const both = f => p => p < .5 ? f(p * 2) / 2 : 1 - f((1 - p) * 2) / 2
const known = new Map()
function ease(e) {
  if (typeof e === "function") return e
  if (known.has(e)) return known.get(e)
  const [, name = "", way = "out", list] = /^\s*([a-zA-Z]+\d?)(?:\.(inOut|in|out))?\s*(?:\((.*)\))?\s*$/.exec(e ?? "") ?? []
  const numbers = list ? list.split(",").map(Number) : []
  let f
  if (/^(none|linear|power0)$/i.test(name)) f = p => p
  else if (name === "steps") { const n = numbers[0] || 1; f = p => Math.min(1, Math.floor(p * n + TINY) / n) }
  else if (name === "elastic") { const out = elasticOut(numbers[0], numbers[1] ?? (way === "inOut" ? .45 : .3)); f = way === "out" ? out : way === "in" ? flip(out) : both(flip(out)) }
  else if (IN[name]) { const half = IN[name](...numbers); f = way === "in" ? half : way === "out" ? flip(half) : both(half) }
  else { problem(`there is no ease "${e}", power1.out is used`); f = flip(IN.power1()) }
  known.set(e, f)
  return f
}

// ---- values

const COLOR = /#[0-9a-f]{3,8}\b|\b(?:rgb|hsl)a?\([^)]*\)/gi, NUMBER = /[-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/gi
let paint
/** Any colour as rgba(r,g,b,a), or undefined. */
function rgba(text) {
  paint ??= document.createElement("canvas").getContext("2d", { willReadFrequently: true })
  // an unknown colour leaves the last one, so two different ones tell them apart
  paint.fillStyle = "#010203"; paint.fillStyle = text; const first = paint.fillStyle
  paint.fillStyle = "#040506"; paint.fillStyle = text
  if (first !== paint.fillStyle) return
  if (first[0] !== "#") return first.replace(/\s/g, "")
  return `rgba(${[1, 3, 5].map(i => parseInt(first.slice(i, i + 2), 16)).join(",")},1)`
}
const plainColors = text => text.replace(COLOR, c => rgba(c) ?? c)
const isColorName = text => /^[a-z]+$/i.test(text) && !/^(none|auto|normal|inherit|initial|unset|visible|hidden|block|inline|flex|grid)$/i.test(text)

/** A function from progress to value, for numbers and for texts with numbers in them. */
function between(a, b) {
  if (isNumber(a) && isNumber(b)) return p => a + (b - a) * p
  a = String(a); b = String(b)
  if (isColorName(a)) a = rgba(a) ?? a
  if (isColorName(b)) b = rgba(b) ?? b
  a = plainColors(a); b = plainColors(b)
  if (/^(none|normal|)$/.test(a.trim()) && NUMBER.test(b)) a = nothingLike(b)
  else if (/^(none|normal|)$/.test(b.trim()) && NUMBER.test(a)) { const end = b, zero = nothingLike(a), f = between(a, zero); return p => p >= 1 ? end : f(p) }
  NUMBER.lastIndex = 0
  const from = (a.match(NUMBER) ?? []).map(Number), to = (b.match(NUMBER) ?? []).map(Number), words = b.split(NUMBER)
  if (!to.length || from.length !== to.length) return p => p >= 1 ? b : a
  const inColor = []; let open = false
  for (const w of words) { if (/rgba?\($/.test(w)) open = 0; else if (w.includes(")")) open = false; inColor.push(open !== false && open++ < 3) }
  return p => {
    let text = words[0]
    for (let i = 0; i < to.length; i++) {
      const n = from[i] + (to[i] - from[i]) * p
      text += (inColor[i] ? Math.max(0, Math.min(255, Math.round(n))) : round(n)) + words[i + 1]
    }
    return text
  }
}
/** The same text with numbers that change nothing: blur(8px) becomes blur(0px), brightness(2) becomes brightness(1). */
function nothingLike(text) {
  NUMBER.lastIndex = 0
  return text.replace(/([\w-]+)\(([^()]*)\)/g, (all, name, inside) => /^(brightness|contrast|saturate|opacity|scale\w*)$/.test(name) ? `${name}(${inside.replace(NUMBER, "1")})` : /^rgba?$/.test(name) ? all.replace(/[^,]+\)$/, "0)") : `${name}(${inside.replace(NUMBER, "0")})`)
    .replace(/^[^(]*$/, t => t.replace(NUMBER, "0"))
}
/** "+=20" from 5 is 25. */
function relative(value, start) {
  const m = isText(value) && /^([+\-*])=\s*(-?[\d.]+)(.*)$/.exec(value)
  if (!m) return value
  const now = parseFloat(start) || 0, by = +m[2], n = m[1] === "+" ? now + by : m[1] === "-" ? now - by : now * by
  return isNumber(start) ? n : n + (m[3] || /[a-z%]*$/i.exec(String(start))[0])
}

// ---- elements

const MOVE = { x: 0, y: 0, z: 0, xPercent: 0, yPercent: 0, scaleX: 1, scaleY: 1, rotation: 0, rotationX: 0, rotationY: 0, skewX: 0, skewY: 0, transformPerspective: 0 }
const SAME = { translateX: "x", translateY: "y", translateZ: "z", rotate: "rotation", rotateZ: "rotation", rotationZ: "rotation", rotateX: "rotationX", rotateY: "rotationY", alpha: "opacity" }
const NO_UNIT = /^(opacity|zIndex|fontWeight|lineHeight|flex\w*|order|strokeOpacity|fillOpacity|stopOpacity|floodOpacity|strokeMiterlimit|zoom|aspectRatio|columnCount|scale|orphans|widows)$/
const states = new WeakMap()

/** What is known about an element that moves. A transform it already has is where it starts, and is replaced by what follows. */
function state(e) {
  let s = states.get(e)
  if (s) return s
  s = { ...MOVE, svg: e instanceof SVGElement && !!e.getBBox && !(e instanceof SVGSVGElement && !e.ownerSVGElement), origin: null, shiftX: 0, shiftY: 0, dirty: false }
  const { transform: css, transformOrigin: turnsAt } = getComputedStyle(e), own = s.svg ? e.transform.baseVal.consolidate()?.matrix ?? (css !== "none" && new DOMMatrix(css)) : css !== "none" && new DOMMatrix(css)
  if (own && (s.svg || own.is2D)) {
    const turn = Math.atan2(own.b, own.a), c = Math.cos(turn), n = Math.sin(turn), height = c * own.d - n * own.c
    s.x = own.e; s.y = own.f; s.rotation = turn * 180 / Math.PI; s.scaleX = Math.hypot(own.a, own.b); s.scaleY = height
    s.skewX = height ? Math.atan((c * own.c + n * own.d) / height) * 180 / Math.PI : 0
    // translate(-50%, -50%) stays right when the size of the element changes
    if (!s.svg) for (const [p, size] of [["x", e.offsetWidth], ["y", e.offsetHeight]]) if (size && Math.abs(s[p] + size / 2) < .6) { s[p] = 0; s[p + "Percent"] = -50 }
  }
  if (s.svg) {
    // Its turning point is set now, while it stands still. Set later, a first scale would push the part away.
    const fixed = e.dataset.svgOrigin
    setOrigin(e, s, fixed ?? turnsAt.split(" ").slice(0, 2).join(" "), !!fixed)
    if (css !== "none") {
      // a style already turned around that point, an attribute turns around the corner of its parent
      if (!e.hasAttribute("transform")) s.shiftX = s.shiftY = 0
      e.style.transform = "none"
    }
    // the attribute is written from here on, with the turning point worked in, so the style must not add its own
    e.style.transformOrigin = "0px 0px"; e.style.transformBox = "view-box"
    s.dirty = !!own
  }
  states.set(e, s)
  return s
}
/** The part of the matrix that turns and stretches. */
function linear(s) {
  const r = Math.PI / 180, a = s.rotation * r, kx = Math.tan(s.skewX * r), ky = Math.tan(s.skewY * r), c = Math.cos(a), n = Math.sin(a)
  return [(c - n * ky) * s.scaleX, (n + c * ky) * s.scaleX, (c * kx - n) * s.scaleY, (n * kx + c) * s.scaleY]
}
function box(e) { try { return e.getBBox() } catch { return { x: 0, y: 0, width: 0, height: 0 } } }
/** Sets the point an SVG part turns around, without moving what is on screen. */
function setOrigin(e, s, text, absolute) {
  const WORDS = { left: "0%", top: "0%", center: "50%", right: "100%", bottom: "100%" }
  let parts = String(text).trim().split(/[\s,]+/)
  if (/^(top|bottom)$/.test(parts[0]) || /^(left|right)$/.test(parts[1])) parts = [parts[1] ?? "center", parts[0]]
  const [x = "50%", y = "50%"] = parts.map(w => WORDS[w] ?? w), b = absolute ? null : box(e)
  const place = (v, start, size) => absolute ? parseFloat(v) : start + (v.endsWith("%") ? parseFloat(v) / 100 * size : parseFloat(v))
  const next = [place(x, b?.x, b?.width), place(y, b?.y, b?.height)], old = s.origin ?? [0, 0]
  const [p, q, u, v] = linear(s), away = o => [o[0] - (p * o[0] + u * o[1]), o[1] - (q * o[0] + v * o[1])]
  const a = away(old), c = away(next)
  s.shiftX += a[0] - c[0]; s.shiftY += a[1] - c[1]
  s.origin = next
  s.dirty = true
}
function writeMove(e, s) {
  s.dirty = false
  if (!s.svg) {
    let t = ""
    if (s.transformPerspective) t += `perspective(${round(s.transformPerspective)}px) `
    if (s.xPercent || s.yPercent) t += `translate(${round(s.xPercent)}%,${round(s.yPercent)}%) `
    if (s.x || s.y || s.z) t += s.z ? `translate3d(${round(s.x)}px,${round(s.y)}px,${round(s.z)}px) ` : `translate(${round(s.x)}px,${round(s.y)}px) `
    if (s.rotation) t += `rotate(${round(s.rotation)}deg) `
    if (s.rotationY) t += `rotateY(${round(s.rotationY)}deg) `
    if (s.rotationX) t += `rotateX(${round(s.rotationX)}deg) `
    if (s.skewX || s.skewY) t += `skew(${round(s.skewX)}deg,${round(s.skewY)}deg) `
    if (s.scaleX !== 1 || s.scaleY !== 1) t += `scale(${round(s.scaleX)},${round(s.scaleY)})`
    e.style.transform = t.trim() || "none"
    return
  }
  const [a, b, c, d] = linear(s), [ox, oy] = s.origin, size = s.xPercent || s.yPercent ? box(e) : null
  const tx = s.x + s.shiftX + ox - (a * ox + c * oy) + (size ? size.width * s.xPercent / 100 : 0), ty = s.y + s.shiftY + oy - (b * ox + d * oy) + (size ? size.height * s.yPercent / 100 : 0)
  const fine = n => Math.round(n * 1e6) / 1e6
  if (e.style.transform === "none") e.style.transform = ""
  e.setAttribute("transform", `matrix(${fine(a)},${fine(b)},${fine(c)},${fine(d)},${round(tx)},${round(ty)})`)
}
const cssName = p => p.startsWith("--") ? p : p.replace(/-([a-z])/g, (_, c) => c.toUpperCase())
function readCss(e, p) {
  if (p.startsWith("--")) return e.style.getPropertyValue(p).trim() || getComputedStyle(e).getPropertyValue(p).trim()
  return getComputedStyle(e)[p] ?? ""
}
function writeCss(e, p, v) { p.startsWith("--") ? e.style.setProperty(p, v) : e.style[p] = v }

// ---- one property of one target: how to read it, change it and put it back

/** Lists [read, write, prepared end value] for a property. */
function channel(target, p, wanted) {
  if (!isElement(target)) {
    if (target?.style && !(p in target)) return css(target, p, wanted)
    if (typeof target[p] === "function") return { read: () => target[p](), write: v => target[p](v), end: a => relative(wanted, a) }
    return { read: () => target[p] ?? 0, write: v => { target[p] = v }, end: a => { const v = relative(wanted, a); return isText(v) && isNumber(a) && v.trim() !== "" && !isNaN(v) ? +v : v } }
  }
  p = SAME[p] ?? p
  if (p in MOVE) {
    const s = state(target)
    if (/^[xy]$/.test(p) && isText(wanted) && /%$/.test(wanted) && !/^[+\-*]=/.test(wanted)) return channel(target, p + "Percent", parseFloat(wanted))
    return { read: () => s[p], write: v => { s[p] = v; s.dirty = true }, end: a => pixels(relative(wanted, a), p), move: s }
  }
  if (p in target && /^(textContent|innerText|innerHTML|value|scrollTop|scrollLeft|currentTime)$/.test(p)) {
    return { read: () => isNaN(parseFloat(target[p])) ? target[p] : parseFloat(target[p]), write: v => { target[p] = v }, end: a => { const v = relative(wanted, a); return isNaN(v) ? v : +v } }
  }
  return css(target, cssName(p), wanted)
}
function pixels(v, p) {
  if (isNumber(v)) return v
  const n = parseFloat(v) || 0, unit = /[a-z%]*$/i.exec(String(v).trim())[0]
  if (unit === "rad") return n * 180 / Math.PI
  if (unit === "vw") return n * innerWidth / 100
  if (unit === "vh") return n * innerHeight / 100
  if (/^r?em$/.test(unit) && /^[xyz]$/.test(p)) return n * parseFloat(getComputedStyle(document.documentElement).fontSize)
  return n
}
function css(e, p, wanted) {
  return {
    read: () => { const v = readCss(e, p); return NO_UNIT.test(p) && v !== "" && !isNaN(v) ? +v : v },
    write: v => writeCss(e, p, v),
    keep: () => p.startsWith("--") ? e.style.getPropertyValue(p) : e.style[p],
    end: a => {
      let v = relative(wanted, a)
      if (isNumber(v) || isText(v) && v.trim() !== "" && !isNaN(v)) {
        if (NO_UNIT.test(p) || isNumber(a)) return +v
        return v + (p.startsWith("--") ? /[a-z%]*$/i.exec(String(a).trim())[0] : "px")
      }
      return v
    },
    /** Different units, such as 40px and 50%: both are measured in pixels. */
    measured: v => { const old = e.style[p]; e.style[p] = v; const m = getComputedStyle(e)[p]; e.style[p] = old; return m },
  }
}

// ---- time

/** What a tween and a timeline share: a place on a parent, a length, repeats. */
class Piece {
  constructor(v) {
    this.vars = v; this.start = 0; this.parent = null; this.now = 0; this.shown = -1; this.off = false
    this.repeats = v.repeat ?? 0; this.gap = v.repeatDelay ?? 0; this.yoyo = !!v.yoyo; this.speed = 1; this.isPaused = !!v.paused; this.wasBegun = false
  }
  /** With repeats. A piece that repeats for ever counts as once, so that what follows it still has a place. */
  totalDuration() { const n = Math.max(0, this.repeats), d = this.duration(); return (d * (1 + n) + this.gap * n) / this.speed }
  end() { return this.start + this.totalDuration() }
  /** Shows the moment `t`, counted from its own start. Before 0 it is as if it never ran. */
  show(t) {
    if (this.off) return
    const d = this.duration()
    if (t < 0) { if (this.shown >= 0) { this.shown = -1; this.rewind() } return }
    t *= this.speed
    let inside = t, round_ = 0
    if (this.repeats && d > 0) {
      const cycle = d + this.gap
      round_ = Math.floor(t / cycle + TINY)
      if (this.repeats > 0 && round_ > this.repeats) round_ = this.repeats
      inside = Math.min(d, t - round_ * cycle)
      // exactly at the end of a round, the end is shown and not the next beginning
      if (round_ && inside < TINY && this.repeats > 0 && t >= cycle * (this.repeats + 1) - this.gap - TINY) inside = d
      if (inside < 0) inside = 0
      if (this.yoyo && round_ % 2) inside = d - inside
    } else inside = Math.min(t, d)
    const was = this.shown
    this.shown = t
    if (was === t && this.still) return
    if (!this.wasBegun) { this.wasBegun = true; this.vars.onStart?.apply(this, this.vars.onStartParams ?? []) }
    this.draw(inside)
    this.vars.onUpdate?.apply(this, this.vars.onUpdateParams ?? [])
    const total = this.totalDuration() * this.speed
    if (this.repeats >= 0 && t >= total && was < total) this.vars.onComplete?.apply(this, this.vars.onCompleteParams ?? [])
  }
  time(t) {
    if (t === undefined) return this.now
    const total = this.totalDuration()
    this.now = Math.max(0, this.repeats < 0 ? t : Math.min(t, total)); this.show(this.now)
    return this
  }
  totalTime(t) { return this.time(t) }
  seek(t) { return this.time(isText(t) ? this.place?.(t) ?? 0 : t) }
  progress(p) { const d = this.totalDuration(); return p === undefined ? d ? this.now / d : 0 : this.time(p * d) }
  totalProgress(p) { return this.progress(p) }
  paused(v) { if (v === undefined) return this.isPaused; v ? this.pause() : this.play(); return this }
  pause(t) { this.isPaused = true; cancelAnimationFrame(this.frame); return t === undefined ? this : this.seek(t) }
  /** Runs in real time, for looking at a page on its own. The app never uses this. */
  play(t) {
    if (t !== undefined) this.seek(t)
    this.isPaused = false; cancelAnimationFrame(this.frame)
    const begin = performance.now() - this.now * 1000, step = () => { if (this.isPaused) return; this.time((performance.now() - begin) / 1000); if (this.repeats < 0 || this.now < this.totalDuration()) this.frame = requestAnimationFrame(step); else this.isPaused = true }
    this.frame = requestAnimationFrame(step)
    return this
  }
  restart() { return this.play(0) }
  isActive() { return !this.isPaused }
  timeScale(v) { if (v === undefined) return this.speed; this.speed = v || 1; return this }
  startTime(v) { if (v === undefined) return this.start; this.start = v; this.parent?.sort(); return this }
  delay() { return this.vars.delay ?? 0 }
  repeat(v) { if (v === undefined) return this.repeats; this.repeats = v; return this }
  eventCallback(name, f, params) { if (f === undefined) return this.vars[name]; this.vars[name] = f; if (params) this.vars[name + "Params"] = params; return this }
  kill() { this.off = true; this.parent?.remove(this); return this }
  invalidate() { return this }
  then(f) { return Promise.resolve().then(() => f?.()) }
}

const OWN = new Set("duration delay ease repeat repeatDelay yoyo yoyoEase stagger paused onStart onUpdate onComplete onRepeat onReverseComplete onStartParams onUpdateParams onCompleteParams immediateRender lazy overwrite id data keyframes defaults parent startAt snap modifiers easeEach runBackwards smoothOrigin force3D transformBox callbackScope inherit".split(" "))
const PLUGINS = /^(motionPath|scrollTrigger|morphSVG|drawSVG|scrambleText|text|splitText|physics2D|inertia|bezier)$/

class Tween extends Piece {
  constructor(targets, from, to, v) {
    super(v)
    this.targets = targets; this.from = from; this.to = to; this.length = Math.max(0, v.duration ?? .5); this.ease = ease(v.ease ?? "power1.out"); this.parts = null; this.still = true
    const early = v.immediateRender ?? (!!from && this.length > 0)
    if (early) { this.begin(); this.draw(0) }
  }
  duration(v) { if (v === undefined) return this.length; this.length = v; return this }
  /** Reads where everything is now. Happens when the tween is first shown, so it starts from what came before it. */
  begin() {
    const back = this.vars.immediateRender ?? (this.from && this.length > 0)
    this.parts = []
    this.targets.forEach((target, i) => {
      const value = v => typeof v === "function" && !(target && typeof target[v] === "function") ? v(i, target, this.targets) : v
      const pairs = new Map()
      for (const [side, vars] of [["a", this.from], ["b", this.to]]) for (const [p, raw] of Object.entries(vars ?? {})) {
        if (OWN.has(p)) continue
        if (PLUGINS.test(p)) { problem(`${p} is not available here`); continue }
        const v = p === "attr" ? raw : value(raw)
        for (const [name, one] of p === "scale" && isElement(target) ? [["scaleX", v], ["scaleY", v]] : p === "autoAlpha" ? [["opacity", v], ["visibility", v]] : [[p, v]]) pairs.set(name, { ...pairs.get(name), [side]: one })
      }
      for (const [p, { a, b }] of pairs) {
        if (p === "transformOrigin" || p === "svgOrigin") { this.origin(target, p, b ?? a); continue }
        if (p === "attr") { for (const k of new Set([...Object.keys(a ?? {}), ...Object.keys(b ?? {})])) this.attribute(target, k, a && k in a ? value(a[k]) : undefined, b && k in b ? value(b[k]) : undefined); continue }
        if (p === "className" || p === "zIndex" && !isElement(target)) { continue }
        this.part(target, p, a, b, back)
      }
    })
  }
  origin(target, p, text) {
    if (!isElement(target)) return
    const s = state(target)
    if (s.svg) { if (s.originText !== p + text) { s.originText = p + text; setOrigin(target, s, text, p === "svgOrigin") } }
    else target.style.transformOrigin = text
    this.parts.push({ move: s, target, idle: true })
  }
  attribute(target, k, a, b) {
    const now = target.getAttribute(k) ?? "0", from = a === undefined ? now : String(relative(a, now)), to = b === undefined ? now : String(relative(b, now))
    this.parts.push({ target, name: k, f: between(from, to), write: v => target.setAttribute(k, v), undo: a === undefined ? now : from })
  }
  part(target, p, a, b, back) {
    if (p === "visibility" && isNumber(a ?? b)) {
      const now = readCss(target, p), look = v => v === undefined ? now : v > 0 ? "inherit" : "hidden", x = look(a), y = look(b)
      const hides = y === "hidden"
      this.parts.push({ target, name: p, f: k => hides ? k >= 1 ? y : x : k > 0 ? y : x, write: v => writeCss(target, p, v), undo: x })
      return
    }
    const wanted = b ?? a, c = channel(target, p, wanted), now = c.read(), old = c.keep?.() ?? now
    let from = a === undefined ? now : channel(target, p, a).end(now), to = b === undefined ? now : c.end(now)
    if (c.measured && isText(from) && isText(to)) {
      const unit = t => /^\s*-?[\d.]+([a-z%]+)\s*$/i.exec(t)?.[1]
      if (unit(from) && unit(to) && unit(from) !== unit(to) && !p.startsWith("--")) {
        const end = to, f = between(c.measured(from), c.measured(to))
        this.parts.push({ target, name: p, f: k => k >= 1 ? end : f(k), write: c.write, undo: back ? from : old }); return
      }
    }
    // before its start: a tween that shows its beginning early stays there, any other leaves no trace
    this.parts.push({ target, name: p, move: c.move, f: between(from, to), write: c.write, undo: back || c.move ? from : old, first: now, back })
  }
  draw(t) {
    if (!this.parts) this.begin()
    const p = this.length ? this.ease(t / this.length) : 1, atEnd = this.length === 0 || t >= this.length, { snap, modifiers } = this.vars
    const steps = this.vars.steps
    for (const one of this.parts) {
      if (one.idle) continue
      let v = one.f(atEnd && !steps ? this.ease(1) : p)
      if (snap) { const step = isNumber(snap) ? snap : isText(snap) ? snap === one.name ? 1 : 0 : snap[one.name]; if (step) v = Math.round(parseFloat(v) / step) * step }
      if (modifiers?.[one.name]) v = modifiers[one.name](v, one.target)
      one.write(v)
    }
    this.settle()
  }
  rewind() {
    for (const one of this.parts ?? []) if (!one.idle) one.write(one.move && !one.back ? one.first : one.undo)
    this.settle()
  }
  settle() { for (const one of this.parts ?? []) if (one.move?.dirty) writeMove(one.target, one.move) }
}

class Timeline extends Piece {
  constructor(v = {}) { super(v); this.children = []; this.labels = {}; this.last = null; this.count = 0 }
  duration(v) {
    if (v !== undefined) { const d = this.duration(); if (d) this.speed = d / v; return this }
    return this.children.reduce((m, c) => Math.max(m, c.end()), 0)
  }
  sort() { this.children.sort((a, b) => a.start - b.start || a.order - b.order) }
  /** Where a position such as 2, "+=1", "<", ">-.2" or "label+=1" is. */
  place(at) {
    if (at === undefined || at === null) return this.duration()
    if (isNumber(at)) return at
    const shift = (text, size) => { const m = /^\s*([+-]=?)?\s*([\d.]+)(%)?\s*$/.exec(text); return m ? (m[1]?.[0] === "-" ? -1 : 1) * m[2] * (m[3] ? size / 100 : 1) : 0 }
    if (/^[<>]/.test(at)) { const c = this.last, size = c?.totalDuration() ?? 0; return (at[0] === "<" ? c?.start ?? 0 : c ? c.end() : this.duration()) + shift(at.slice(1), size) }
    if (/^[+-]=/.test(at)) return this.duration() + shift(at, 0)
    const [, label, rest] = /^(.*?)([+-]=.*)?$/.exec(at)
    if (label in this.labels) return this.labels[label] + (rest ? shift(rest, 0) : 0)
    if (!isNaN(label)) return +label
    // an unknown name becomes a label at the end
    return (this.labels[label] = this.duration()) + (rest ? shift(rest, 0) : 0)
  }
  add(child, at) {
    const start = this.place(at)
    if (Array.isArray(child)) { for (const c of child) this.add(c, start); return this }
    if (isText(child)) { this.labels[child] = start; return this }
    if (typeof child === "function") return this.call(child, null, at)
    child.parent?.remove(child); roots.delete(child)
    child.parent = this; child.start = start + child.delay(); child.order = this.count++; child.isPaused = false
    this.children.push(child); this.last = child; this.sort()
    return this
  }
  remove(child) { this.children = this.children.filter(c => c !== child); child.parent = null; return this }
  to(target, v, at) { return this.add(make(target, null, v, this.vars.defaults), at) }
  from(target, v, at) { return this.add(make(target, v, {}, this.vars.defaults, v), at) }
  fromTo(target, a, b, at) { return this.add(make(target, a, b, this.vars.defaults), at) }
  set(target, v, at) { return this.add(make(target, null, { ...v, duration: 0, stagger: undefined, repeat: 0, immediateRender: !!v.immediateRender }, null), at) }
  call(f, params, at) { return this.add(new Call(f, params), at) }
  addLabel(name, at) { this.labels[name] = this.place(at); return this }
  addPause() { return this }
  clear() { this.children = []; this.labels = {}; this.last = null; return this }
  getChildren(nested = true, tweens = true, timelines = true) { return this.children.flatMap(c => c instanceof Timeline ? [...timelines ? [c] : [], ...nested ? c.getChildren(true, tweens, timelines) : []] : tweens ? [c] : []) }
  draw(t) {
    // what has not begun at this moment is undone first, the latest first
    for (let i = this.children.length - 1; i >= 0; i--) { const c = this.children[i]; if (t < c.start - TINY) c.show(-1) }
    // on a jump, everything that begins on the way reads its first values from the moment it begins
    for (let i = 0; i < this.children.length; i++) {
      const c = this.children[i]
      if (c.start > t + TINY) break
      if (c.wasBegun || c.shown >= 0) continue
      if (c.start < t) for (let k = 0; k < i; k++) { const before = this.children[k]; if (before.shown < before.totalDuration() * before.speed - TINY && before.end() > c.start) before.show(c.start - before.start) }
      for (let k = 0; k < i; k++) { const before = this.children[k]; if (before.end() <= c.start + TINY && before.shown < before.totalDuration() * before.speed) before.show(before.totalDuration()) }
      c.show(0)
    }
    for (const c of this.children) { if (c.start > t + TINY) break; c.show(Math.max(0, c.repeats < 0 ? t - c.start : Math.min(t - c.start, c.totalDuration()))) }
  }
  rewind() { for (let i = this.children.length - 1; i >= 0; i--) this.children[i].show(-1) }
}

/** Calls a function when its moment is passed. */
class Call extends Piece {
  constructor(f, params) { super({}); this.f = f; this.params = params; this.still = true }
  duration() { return 0 }
  draw() { this.f(...this.params ?? []) }
  rewind() {}
}

// ---- making them

const roots = new Set()
function all(target, inside = document) {
  if (isText(target)) return [...inside.querySelectorAll(target)]
  if (!target) return []
  if (isElement(target) || target === window || !(Symbol.iterator in Object(target))) return target.current && isElement(target.current) ? [target.current] : [target]
  return [...target].flatMap(t => all(t, inside))
}
/** How long each of `n` things waits. */
function delays(stagger, n, targets) {
  if (typeof stagger === "function") return targets.map((t, i) => stagger(i, t, targets))
  const o = isNumber(stagger) || isText(stagger) ? { each: +stagger } : stagger, from = o.from ?? 0
  const [rows, columns] = Array.isArray(o.grid) ? o.grid : [0, 0]
  const middle = (n - 1) / 2, spot = from === "end" ? n - 1 : from === "center" ? middle : from === "edges" ? middle : isNumber(from) ? from : 0
  let far = targets.map((_, i) => {
    if (columns) { const at = k => [Math.floor(k / columns), k % columns], [r, c] = at(i), [r0, c0] = from === "center" ? [(rows - 1) / 2, (columns - 1) / 2] : from === "end" ? [rows - 1, columns - 1] : at(spot); return o.axis === "x" ? Math.abs(c - c0) : o.axis === "y" ? Math.abs(r - r0) : Math.hypot(r - r0, c - c0) }
    return from === "random" ? i : Math.abs(i - spot)
  })
  if (from === "edges") { const m = Math.max(...far); far = far.map(d => m - d) }
  if (from === "random") far = shuffle(far)
  const least = Math.min(...far), most = Math.max(...far) - least || 1, step = o.amount !== undefined ? o.amount / most : o.each ?? .1, curve = o.ease ? ease(o.ease) : null
  return far.map(d => { d -= least; return curve ? curve(d / most) * most * step : d * step })
}
function make(target, from, to, defaults, options = to) {
  const targets = all(target)
  if (!targets.length && isText(target)) problem(`nothing on the page matches "${target}"`)
  const v = { ...defaults, ...options }
  if (from && from !== options && from.immediateRender !== undefined) v.immediateRender = from.immediateRender
  if (v.keyframes) return frames(targets, v)
  const isFrom = options === from
  if (v.stagger === undefined || v.stagger === null || targets.length < 2) return new Tween(targets, from, isFrom ? {} : to, v)
  // the options of the whole stay outside, those written inside `stagger` belong to each
  const { stagger, repeat, repeatDelay, yoyo, onComplete, onStart, onUpdate, delay, ...each } = v, own = typeof stagger === "object" ? stagger : {}
  const group = new Timeline({ repeat, repeatDelay, yoyo, onComplete, onStart, onUpdate, delay }), waits = delays(stagger, targets.length, targets)
  targets.forEach((t, i) => {
    const value = o => o && Object.fromEntries(Object.entries(o).map(([k, x]) => [k, typeof x === "function" && !OWN.has(k) ? x(i, t, targets) : x]))
    group.add(new Tween([t], value(from), isFrom ? {} : value(to), { ...each, repeat: own.repeat, repeatDelay: own.repeatDelay, yoyo: own.yoyo, onComplete: own.onComplete, onStart: own.onStart }), waits[i])
  })
  return group
}
/** Several steps in one: a list of steps, {"0%": …, "50%": …} or {x: [0, 10, 0]}. */
function frames(targets, v) {
  const { keyframes: k, duration, ease: whole, easeEach, repeat, repeatDelay, yoyo, delay, onUpdate, onComplete, onStart, stagger, ...same } = v
  const line = new Timeline({ repeat, repeatDelay, yoyo, delay, onUpdate, onComplete, onStart })
  if (Array.isArray(k)) {
    const length = duration !== undefined && k.every(f => f.duration === undefined) ? duration / k.length : undefined
    for (const f of k) line.add(new Tween(targets, null, { ...same, ...f }, { ...f, duration: f.duration ?? length ?? .5, ease: f.ease ?? easeEach ?? whole ?? "power1.out", delay: f.delay }))
    return line
  }
  const total = duration ?? .5, inner = k.easeEach ?? easeEach ?? "power1.inOut", steps = []
  for (const [p, x] of Object.entries(k)) {
    if (/%$/.test(p)) steps.push([parseFloat(p) / 100, x])
    else if (Array.isArray(x)) x.forEach((one, i) => steps.push([x.length > 1 ? i / (x.length - 1) : 1, { [p]: one }]))
  }
  steps.sort((a, b) => a[0] - b[0])
  const last = {}
  for (const [at, x] of steps) for (const [p, one] of Object.entries(x)) {
    if (p === "ease") continue
    const begin = last[p] ?? 0, t = (at - begin) * total
    line.add(new Tween(targets, null, { [p]: one }, { duration: t, ease: x.ease ?? inner }), begin * total); last[p] = at
  }
  if (Object.keys(same).length) line.add(new Tween(targets, null, same, { duration: total, ease: whole ?? inner }), 0)
  return line
}

// ---- helpers

/** The same numbers every time, because a page is drawn again and again. */
let seed = 1
function chance() { seed = seed + 0x6d2b79f5 | 0; let t = Math.imul(seed ^ seed >>> 15, 1 | seed); t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t; return ((t ^ t >>> 14) >>> 0) / 4294967296 }
function shuffle(list) { const a = [...list]; for (let i = a.length - 1; i > 0; i--) { const k = Math.floor(chance() * (i + 1)); [a[i], a[k]] = [a[k], a[i]] } return a }
const later = (f, need, given) => given.length < need ? v => f(...given, v) : f(...given)
const utils = {
  toArray: all, shuffle,
  clamp: (...g) => later((a, b, v) => Math.max(a, Math.min(b, v)), 3, g),
  mapRange: (...g) => later((a, b, c, d, v) => c + (v - a) / (b - a) * (d - c), 5, g),
  normalize: (...g) => later((a, b, v) => (v - a) / (b - a), 3, g),
  interpolate: (...g) => later((a, b, p) => between(a, b)(p), 3, g),
  snap: (...g) => later((s, v) => Array.isArray(s) ? s.reduce((m, x) => Math.abs(x - v) < Math.abs(m - v) ? x : m) : Math.round(v / s) * s, 2, g),
  wrap: (...g) => Array.isArray(g[0]) ? later((l, i) => l[(i % l.length + l.length) % l.length], 2, g) : later((a, b, v) => a + ((v - a) % (b - a) + (b - a)) % (b - a), 3, g),
  random: (a, b, step) => { if (Array.isArray(a)) return a[Math.floor(chance() * a.length)]; const v = a + chance() * (b - a); return step ? Math.round(v / step) * step : v },
  pipe: (...f) => v => f.reduce((x, g) => g(x), v),
  selector: scope => s => all(s, scope.current ?? scope),
}
const loose = t => { roots.add(t); return t }
const Motion = {
  timeline: v => loose(new Timeline(v)),
  // on their own they are shown at once and wait to be added to a timeline
  to: (t, v) => make(t, null, v), from: (t, v) => make(t, v, {}, null, v), fromTo: (t, a, b) => make(t, a, b),
  set: (t, v) => { const s = new Tween(all(t), null, v, { duration: 0 }); s.show(0); return s },
  getProperty: (t, p, unit) => { const e = all(t)[0]; const v = channel(e, p === "scale" ? "scaleX" : p, 0).read(), n = parseFloat(v); return unit || isNaN(n) ? v : n },
  quickSetter: (t, p, unit) => v => { Motion.set(t, { [p]: unit ? v + unit : v }) },
  parseEase: ease, utils, defaults: () => ({}), config: () => ({}), registerPlugin: () => {}, killTweensOf: () => {}, ticker: { add: () => {}, remove: () => {}, fps: () => {} },
  delayedCall: () => problem("delayedCall does not work here, use timeline.call"),
  /** Every timeline that is not inside another one. */
  globalTimeline: { getChildren: () => [...roots] },
}
window.Motion = Motion
// pages and templates written before this file call it by this name
window.gsap ??= Motion
})()
