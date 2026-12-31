// The version the agent is still writing: cut to the point where it runs, and know whether any part with a picture exists yet.
import { useEffect, useState } from "react"
import { aspectOf } from "./aspect"
import type { Video } from "./types"

export interface Draft { v: string; measure: boolean; text: string }
export const fetchDraft = (id: string): Promise<Draft> => fetch(`/api/${id}/draft`).then((r) => r.json())

export function cutPoint(t: string) {
  const o = t.lastIndexOf("<script")
  if (o < 0 || t.indexOf("</script", o) > 0) return t.lastIndexOf(">") + 1
  const a = t.indexOf(">", o) + 1
  if (!a) return o
  const j = t.slice(a)
  for (let k = j.length, n = 0; n < 80 && k > 0; ) {
    k = j.lastIndexOf("\n", k - 1)
    if (k <= 0) break
    if (/^[\s})\]`]/.test(j[k + 1] ?? "x")) continue
    n++
    try { new Function(j.slice(0, k)); return a + k } catch { /* statement not complete, back up further */ }
  }
  return a
}
/** Whether any part has a picture yet. Run the draft in an isolated frame hidden off screen and ask it,
 *  because for scenes drawn with code or 3D, you can't tell from the HTML text. */
export function useHasDraft(p: Video, drawing: boolean) {
  const [installed, patch] = useState("")
  useEffect(() => {
    if (!drawing || installed === p.id) return
    let live = true, timer = 0, lock = "", at = 0
    const o = document.createElement("iframe"), kh = aspectOf(p)
    o.setAttribute("sandbox", "allow-scripts"); o.tabIndex = -1; o.setAttribute("aria-hidden", "true")
    o.style.cssText = "position:fixed;left:0;top:0;width:320px;height:320px;opacity:0;pointer-events:none;z-index:-1;border:0"
    const transcribe = (e: MessageEvent) => { if (e.source === o.contentWindow && e.data?.scenes?.some((x: { draw: boolean }) => x.draw)) patch(p.id) }
    addEventListener("message", transcribe)
    const ask = async () => {
      try {
        const r = await fetchDraft(p.id), is_cut = r.measure ? cutPoint(r.text) : -1, k = r.measure ? "d" + is_cut : r.v
        if (live && r.v && is_cut && k !== lock && Date.now() - at > 2500) {
          lock = k; at = Date.now()
          o.src = `/p/${p.id}/web/board.html?w=100&c=3&g=0&h=200&kw=${kh.w}&kh=${kh.h}&d=${r.measure ? 1 : 0}&cut=${is_cut}&v=${encodeURIComponent(k)}`
          if (!o.isConnected) document.body.append(o)
        }
      } catch { /* ask again next beat */ }
      if (live) timer = window.setTimeout(ask, p.running ? 2000 : 8000)
    }
    void ask()
    return () => { live = false; clearTimeout(timer); removeEventListener("message", transcribe); o.remove() }
  }, [p.id, p.running, drawing, installed])
  return drawing && installed === p.id
}
