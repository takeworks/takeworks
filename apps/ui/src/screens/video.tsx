// One video. The conversation, the sound and the frame around them stay where they are, whatever else is shown: Chat or Studio,
// scenes that are still being drawn, or the timeline. So nothing somebody is writing gets lost, and nothing starts again.
import { useExportNotice } from "@/lib/export-video"
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react"
import { aspectOf, aspectStyle } from "@/lib/aspect"
import { serverText } from "@/lib/format"
import { hasAgent } from "@/lib/has-agent"
import { PlayClock } from "@/lib/playback-clock"
import { hasTimeline, receiveVideo, send, shownView, useStore } from "@/lib/store"
import type { Video, ViewMode } from "@/lib/types"
import { Conversation, type About } from "@/parts/conversation"
import { useChatHidden, useChatStyle } from "@/parts/floating-chat"
import { $t } from "@/lib/i18n"
import { TimelineBody } from "./editor"
import { putMarks, type Frame, type Marks } from "./marks"
import { Workspace } from "./workspace"

/** Whether somebody is in the middle of a word that would lose its place. */
const isTyping = (view: ViewMode) => {
  const e = document.activeElement as HTMLInputElement | null
  if (document.querySelector(".pop")) return true
  return !!e?.matches("input:not([type=range],[type=checkbox]),textarea") && !!e.value && !(view === "chat" && e.closest(".th"))
}
/** The timeline takes over when the picture is ready, but never while somebody is typing. */
function useTakeover(isReady: boolean, view: ViewMode) {
  const [on, setOn] = useState(isReady)
  if (on && !isReady) setOn(false)
  useEffect(() => {
    if (on || !isReady) return
    const look = () => { if (!isTyping(view)) setOn(true) }, timer = setInterval(look, 400)
    look()
    return () => clearInterval(timer)
  }, [on, isReady, view])
  return on && isReady
}

/** How loud the page is, for the timeline. That takes a moment the first time and changes nothing in the video. */
function usePageSound(p: Video, isWanted: boolean) {
  const [state, setState] = useState({ key: "", why: "" }), key = `${p.sound_code ?? ""} ${p.duration} ${p.version}`
  useEffect(() => {
    if (!isWanted || p.running || p.by_hand || state.key === key) return
    let off = false
    send<Video>(`${p.id}/timeline`, { do: "begin" }).then((q) => { receiveVideo(q); if (!off) setState({ key, why: "" }) }, (e: Error) => { if (!off && !(e instanceof TypeError)) setState({ key, why: e.message }) })
    return () => { off = true }
  }, [isWanted, p.running, key, state.key])
  return { isHeard: state.key === key && !state.why, why: state.key === key ? state.why : "" }
}

/** Where the playhead was when a video was left. */
const left = new Map<string, number>()

export function VideoScreen() {
  const p = useStore((s) => s.p)!, view = useStore(shownView), studio = view === "studio", connected = useStore((s) => hasAgent(s.settings)), byHand = hasTimeline(p), kh = aspectOf(p), floating = useChatStyle() && studio
  const [clock] = useState(() => { const c = new PlayClock(); c.t = left.get(p.id) ?? 0; return c }), root = useRef<HTMLDivElement>(null), [slot, setSlot] = useState<HTMLElement | null>(null), [about, setAbout] = useState<About>(), time = useRef<Frame["time"]["current"]>(() => ({ a: +clock.t.toFixed(2) }))
  const known = Array.isArray(p.timeline?.items), canCut = byHand ? known : known && !p.no_timeline
  const { isHeard, why } = usePageSound(p, canCut && studio), onTimeline = useTakeover(canCut && (!why || !!p.arranged), view)
  // the bar that keeps or discards an edit of a drawn video lives in the chat
  const away = useChatHidden() && studio && (onTimeline || !p.review)
  const marks = useRef<Marks>({})
  useExportNotice(p)
  useLayoutEffect(() => putMarks(root.current, marks.current), [])
  useEffect(() => () => { left.set(p.id, clock.t); clock.close() }, [])
  const toward = useCallback((k: string | null) => root.current?.querySelectorAll<HTMLElement>(".pin,.nb").forEach((e) => e.classList.toggle("toward", !!k && e.dataset.n === k)), [])
  if (byHand && !known) return <div className="he heOld"><p>{$t`This video was edited with a newer version of TakeWorks. Update the app to open it here.`}</p></div>
  const frame: Frame = { p, view, clock, root, marks, slot, time, connected, floating: floating && !away, setAbout }
  return (
    <div className={studio && onTimeline ? "he" : "ws"} ref={root} style={aspectStyle(p)} data-view={view} data-wide={kh.w > kh.h ? "" : undefined} data-floating={floating ? "" : undefined} data-chat={connected && !away ? (floating ? "floating" : "column") : undefined}>
      {(connected || !byHand) && !away && <Conversation p={p} toward={toward} story={floating} time={() => time.current()} about={about} bar={<div style={{ display: "contents" }} ref={setSlot} />} />}
      {onTimeline ? <TimelineBody frame={frame} isHeard={isHeard || !!p.arranged} isApart={isHeard} /> : <Workspace frame={frame} why={studio ? serverText(p.no_timeline || why) : ""} />}
    </div>
  )
}
