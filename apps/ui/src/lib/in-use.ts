import { send } from "@/lib/store"

const BETWEEN = 60_000

/** Tells the app that somebody is clicking, typing or scrolling, so an app left open on a desk does not count as in use. */
export function watchUse() {
  let last = -BETWEEN
  const used = () => {
    if (performance.now() - last < BETWEEN) return
    last = performance.now()
    void send("in-use", {}).catch(() => {})
  }
  for (const kind of ["pointerdown", "keydown", "wheel"]) addEventListener(kind, used, { capture: true, passive: true })
}
