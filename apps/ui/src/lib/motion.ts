// Motion driven by events (tick, pin drop, bubble flying) runs with WAAPI, once and done.
// Motion driven by state (slider thumb, fold open) is a CSS transition, so it can be interrupted midway.
export const reducedMotion = matchMedia("(prefers-reduced-motion:reduce)")
const cssVar = (n: string) => getComputedStyle(document.documentElement).getPropertyValue(n).trim()
export const N = { fast: 120, normal: 180, slow: 280, go: 420, glide: 410, now: 670 }
export const C = {
  out: cssVar("--kn-ease-out") || "cubic-bezier(.22,1,.36,1)", past: cssVar("--kn-ease-inout") || "ease-in-out",
  glide: cssVar("--kn-ease-glide") || "ease-out", now: cssVar("--kn-ease-pop") || "ease-out",
}
export const still = () => reducedMotion.matches || document.hidden
export const animate = (e: Element | null | undefined, kf: Keyframe[], o?: KeyframeAnimationOptions) =>
  !e || still() ? null : e.animate(kf, { duration: N.normal, easing: C.out, fill: "backwards", ...o })
export const appear = (e: Element | null) => void animate(e, [{ opacity: 0, transform: "translateY(6px)" }, { opacity: 1, transform: "none" }])
export const open = (e: Element | null) => void animate(e, [{ opacity: 0.3 }, { opacity: 1 }])
export const leave = (e: HTMLElement, after: () => void) => {
  const a = animate(e, [{ opacity: 1 }, { opacity: 0 }], { duration: N.fast, fill: "both" })
  if (!a) return after()
  e.inert = true
  a.onfinish = a.oncancel = after
}
export const drawTick = (svg: Element | null | undefined, o?: KeyframeAnimationOptions) =>
  void animate(svg?.querySelector("path"), [{ strokeDasharray: "1 1", strokeDashoffset: 1 }, { strokeDasharray: "1 1", strokeDashoffset: 0 }], { duration: N.slow, ...o })

// Digits: one cell per digit, and a digit that changes slides up slightly. lan: only cells before this position slide
const oldDigits = new WeakMap<Element, string>()
export function setDigits(e: HTMLElement | null, t: string, round = 99) {
  if (!e) return
  const old = oldDigits.get(e)
  if (old === t) return
  oldDigits.set(e, t)
  e.setAttribute("role", "img")
  e.setAttribute("aria-label", t)
  if (old === undefined || old.length !== t.length) {
    e.textContent = ""
    for (const c of t) { const i = document.createElement("i"); i.ariaHidden = "true"; i.textContent = c; if (!/\d/.test(c)) i.className = "d"; e.append(i) }
    return
  }
  for (let k = 0; k < t.length; k++)
    if (t[k] !== old[k]) {
      e.children[k].textContent = t[k]
      if (k < round) animate(e.children[k], [{ opacity: 0.1, transform: "translateY(42%)" }, { opacity: 1, transform: "none" }])
    }
}
