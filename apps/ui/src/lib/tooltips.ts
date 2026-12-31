// Hover hint: a single piece for the whole app, reads data-tip and data-key. Waits a beat before showing; if already showing and the mouse moves to another button, it slides along.
// data-cat: only shown when the text in the button is cut off.
import { still } from "./motion"

let T: HTMLElement, o: HTMLElement | null = null, h = 0, am = 0
const isShown = () => T.classList.contains("shown")
export const closeTooltip = () => { clearTimeout(h); if (o && isShown()) am = Date.now(); o = null; T?.classList.remove("shown") }
const isClipped = (e: HTMLElement) => { const x = e.querySelector<HTMLElement>(":scope>span") ?? e; return !x.clientWidth || x.scrollWidth > x.clientWidth + 1 }
function shown(e: HTMLElement) {
  if (!e.isConnected || e !== o) return
  const current = isShown() || (Date.now() - am < 300 && T.style.transform), [wording, shortcut] = T.querySelectorAll<HTMLElement>(":scope>:is(span:not(.heTile),kbd)") as unknown as HTMLElement[]
  wording.textContent = e.dataset.tip!
  shortcut.textContent = e.dataset.shortcut ?? ""
  shortcut.hidden = !e.dataset.shortcut
  const small = e.querySelector(":scope>.heTile")
  T.querySelector(".heTile")?.remove()
  if (small) T.prepend(small.cloneNode(true)) // the same picture, bigger
  T.toggleAttribute("data-tile", !!small)
  const r = e.getBoundingClientRect(), w = T.offsetWidth, c = T.offsetHeight, sidebar = e.closest("#nav") && document.body.classList.contains("rail"), right = e.closest("[data-collapsed] .pc")
  const x = sidebar ? r.right + 8 : right ? r.left - w - 8 : Math.max(8, Math.min(innerWidth - w - 8, r.left + r.width / 2 - w / 2))
  const y = sidebar || right ? r.top + r.height / 2 - c / 2 : r.bottom + c + 12 > innerHeight || e.closest(".pt,.cmp") ? r.top - c - 7 : r.bottom + 7
  const waiting = `translate(${Math.round(x)}px,${Math.round(y)}px)`
  if (!current || still()) { T.style.transition = "none"; T.style.transform = waiting; void T.offsetWidth; T.style.transition = "" } else T.style.transform = waiting
  T.classList.add("shown")
}
const signed_in = (e: EventTarget | null, rightAway = false) => {
  const t = (e as Element | null)?.closest?.<HTMLElement>("[data-tip]") ?? null
  if (t === o) return
  if (!t || ("is_cut" in t.dataset && !isClipped(t))) return closeTooltip()
  clearTimeout(h)
  const hot = isShown() || Date.now() - am < 300
  o = t
  if (rightAway || hot) shown(t); else h = window.setTimeout(() => shown(t), 480)
}
export function startTooltips() {
  T = document.createElement("div"); T.className = "tip"; T.ariaHidden = "true"
  T.append(document.createElement("span"), document.createElement("kbd")); document.body.append(T)
  addEventListener("pointerover", (e) => { if (e.pointerType !== "touch" && !e.buttons) signed_in(e.target) })
  document.documentElement.addEventListener("pointerleave", closeTooltip)
  addEventListener("focusin", (e) => { const t = e.target as Element; if (t.matches(":focus-visible") && !t.matches("input,textarea")) signed_in(t, true) })
  addEventListener("focusout", closeTooltip)
  addEventListener("pointerdown", closeTooltip, true)
  addEventListener("scroll", (e) => { if (o && (e.target as Node).contains?.(o)) closeTooltip() }, true)
  addEventListener("keydown", closeTooltip, true)
  setInterval(() => { if (o && !o.isConnected) closeTooltip() }, 500)
}
