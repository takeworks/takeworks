// Frame: the video is a web page running in an isolated frame, with the time sent in by the app.
// When the version changes, the new one loads in the background under the old one and shows when done, so the image does not flicker. The previous version (for comparison) is a second frame, always running at the same second.
import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react"
import type { Cut } from "@/lib/video-kind"
import { N, still } from "@/lib/motion"
import { useTime, useTimeValue, type TimeSource } from "@/lib/playback-clock"
import { useStore } from "@/lib/store"
import { preview } from "@/lib/preview"
import { FPS } from "@/lib/timeline"
import type { Note } from "@/lib/types"
import { linkFrame } from "@/lib/edits"
import { NoteMarks } from "./note-marks"
import { PickFrame } from "./pick-frame"
import { $t } from "@/lib/i18n"

type Frame = { u: string; before: boolean; ready: boolean; code: boolean }
export function VideoFrame({ ref, cutNow, dh, em, hasReview, ask, only, kh, manual_edits, asking, back, grab, marks = true }: { /** the notes are shown on it. Left out where something lies over it */ marks?: boolean; /** see PickFrame */ grab?: (x: number, y: number) => void; /** takes a change back or makes it again, where more than the picture can be changed */ back?: (again: boolean) => void; /** the note being written, so its area stays visible */ asking?: Note; /** Studio: the edit panel is on the right */ manual_edits: boolean; /** in the mode of pointing at the image to leave a note */ only: boolean; kh: { w: number; h: number };
  ref: RefObject<HTMLDivElement | null>; cutNow: Cut | null; dh: TimeSource; em: boolean; hasReview: boolean; ask: (x: number, y: number, n: Note) => void
}) {
  const before = useStore((s) => s.before), current = useTimeValue(dh, (d) => d.current)
  const installed = !!cutNow?.installed, u1 = installed ? `/p/${cutNow!.id}/web/index.html?${cutNow!.version}` : "", u2 = installed && hasReview ? `/p/${cutNow!.id}/web/before.html?${cutNow!.version}` : ""
  const [st, patch] = useState<{ u1: string; u2: string; before: boolean; L: Frame[]; back: string }>({ u1: "", u2: "", before: false, L: [], back: "" })
  if (st.u1 !== u1 || st.u2 !== u2) {
    const manual_edits = st.L.find((k) => !k.before && !k.code), otherOne = st.L.find((k) => k.before)
    let L: Frame[] = []
    if (u1 && u1 === st.u1) L = st.L.filter((k) => !k.before)
    else if (u1) {
      // keep exactly what is on screen as a temporary background. The list only drops items and adds to the end: moving an iframe makes it reload
      const hold = st.before && otherOne?.ready ? otherOne : manual_edits?.ready ? manual_edits : st.L.find((k) => k.code)
      L = [...(hold ? [{ ...hold, before: false, code: true }] : []), { u: u1, before: false, ready: false, code: false }]
    }
    if (u2) L = [...L, st.u2 === u2 && otherOne ? otherOne : { u: u2, before: true, ready: false, code: false }]
    const picture = cutNow?.scenes.findLast((c) => dh.t >= c.a)?.picture ?? cutNow?.scenes[0]?.picture
    patch({ u1, u2, before, L, back: u1 && u1 !== st.u1 && !L.some((k) => k.code) ? `url(/p/${cutNow!.id}/shots/${picture}?${cutNow!.version})` : st.back })
  } else if (st.before !== before) patch({ ...st, before })

  // A page draws everything anew for each time it gets, so while it plays it gets one for each picture of the video and no more,
  // or for every other one when it has to be light. The page that is not seen waits until it stands still.
  const sent = useRef(-1), late = useRef(0)
  const post = (all: boolean) => ref.current?.querySelectorAll("iframe").forEach((x) => { if (all || x.classList.contains("f2") === !!before) x.contentWindow?.postMessage({ t: dh.t }, "*") })
  const send = () => {
    if (dh.current) {
      const picture = Math.floor(Math.floor(dh.t * FPS + 0.001) / (preview().light ? 2 : 1))
      if (picture === sent.current) return
      sent.current = picture
    } else { sent.current = -1; clearTimeout(late.current); late.current = window.setTimeout(() => { if (!dh.current) post(true) }, 160) }
    post(false)
  }
  useEffect(() => () => clearTimeout(late.current), [])
  useEffect(() => { linkFrame(() => ref.current?.querySelector<HTMLIFrameElement>("iframe.ready:not(.f2,.code)") ?? ref.current?.querySelector<HTMLIFrameElement>("iframe:not(.f2,.code)") ?? null) }, [])
  useTime(dh, send)
  useEffect(() => {
    const transcribe = (e: MessageEvent) => {
      if (!e.data?.ready) return
      const x = [...(ref.current?.querySelectorAll("iframe") ?? [])].find((f) => f.contentWindow === e.source)
      if (!x) return
      const u = x.getAttribute("src")!
      x.contentWindow!.postMessage({ t: dh.t }, "*")
      setTimeout(() => patch((s) => ({ ...s, L: s.L.map((k) => (k.u === u ? { ...k, ready: true } : k)) })), 60)
    }
    addEventListener("message", transcribe)
    return () => removeEventListener("message", transcribe)
  }, [])
  const swap = st.L.some((k) => k.code) && st.L.some((k) => !k.code && !k.before && k.ready)
  useEffect(() => {
    if (!swap) return
    const h = setTimeout(() => patch((s) => ({ ...s, L: s.L.filter((k) => !k.code) })), still() ? 40 : N.slow + 60)
    return () => clearTimeout(h)
  }, [swap])
  useLayoutEffect(() => {
    const e = ref.current!, f = () => e.clientWidth && e.style.setProperty("--fit", String(e.clientWidth / kh.w)), clear = new ResizeObserver(f)
    f(); clear.observe(e)
    return () => clear.disconnect()
  }, [kh.w])

  return (
    <div className={`phone${before && st.L.some((k) => k.before && k.ready) ? " before" : ""}${em ? " em" : ""}${only ? " only" : ""}`} ref={ref} hidden={!installed} style={{ backgroundImage: st.back || undefined }}>
      {st.L.map((k) => <iframe key={k.u} sandbox="allow-scripts" title={k.before ? $t`Previous` : "Video"} tabIndex={-1} className={`${k.before ? "f2 " : ""}${k.ready ? "ready" : ""}${k.code ? " code" : ""}`} style={{ transform: "scale(var(--fit))" }} src={k.u} />)}
      {hasReview && <span className="nbt" aria-hidden="true">{$t`Previous`}</span>}
      {installed && !before && <PickFrame aspect={ref} kh={kh} dh={dh} studio={manual_edits} only={only} ask={ask} back={back} grab={grab} />}
      {installed && before && <button className="hit" aria-label={current ? $t`Pause video` : $t`Play video`} onClick={() => dh.play()} />}
      {installed && marks && <NoteMarks clock={dh} kh={kh} asking={asking} />}
    </div>
  )
}
