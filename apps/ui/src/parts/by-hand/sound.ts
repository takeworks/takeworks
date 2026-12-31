// What is heard while a timeline plays
import { useLayoutEffect, useRef } from "react"
import { hash } from "@/lib/format"
import type { PlayClock } from "@/lib/playback-clock"
import { FPS, lengthOf, placed } from "@/lib/timeline"
import type { Video } from "@/lib/types"
import { pageSound } from "@/lib/video-kind"

/** The sound of the timeline. It is another file whenever something that is heard changed.
 *  What nobody cut yet is heard as it is in Chat, so there is nothing to wait for. */
export function useSound(clock: PlayClock, p: Video, isBefore: boolean) {
  const t = p.timeline!, L = placed(t), D = lengthOf(L) / FPS
  const heard = L.filter((x) => x.file.sound && !x.muted && !x.silent).map((x) => [x.file.clip, x.file.copy === "ready" || x.file.progress > 0, x.start, x.from, x.length, x.volume, x.keys?.volume, x.fade_in, x.fade_out, x.file.first, x.file.frames, ...(x.steps_back ? [1] : []), ...(x.clear_voice && x.clear_voice !== "off" ? [{ cv: x.clear_voice }] : []), ...((x.speed ?? 1) !== 1 ? [{ speed: x.speed }] : []), ...(x.sounds ? [x.sounds] : [])])
  // A transition on any main-track item (even a photo or muted clip) changes the sound beside it.
  const crossings = L.filter((x) => x.track === "main" && !x.hidden && x.transition).map((x) => [x.id, x.start, x.length, x.transition!.way, x.transition!.length, x.transition!.blend_sound !== false])
  const url = !D ? "" : !p.by_hand && !p.arranged && !isBefore ? pageSound(p) : `/p/${p.id}/timeline${isBefore ? "-before" : ""}.wav?${hash(JSON.stringify([D, heard, crossings, p.sound_code]))}`
  const last = useRef(url)
  if (p.current !== "voice" || !last.current) last.current = url // while a new voice is made, the old one goes on
  usePlay(clock, last.current, D)
}
function usePlay(clock: PlayClock, url: string, D: number) {
  useLayoutEffect(() => {
    if (!url) { clock.off(); clock.D = 1 / FPS; return clock.mentions(0) }
    const on = clock.current
    clock.nap(url, D)
    if (on) clock.running()
  }, [url, D])
}
