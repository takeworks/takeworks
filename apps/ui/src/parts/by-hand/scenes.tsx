// The scenes in the order they are shown, to go to one or to keep the agent away from it
import { useLayoutEffect, useRef, useState } from "react"
import { useTimeValue, type PlayClock } from "@/lib/playback-clock"
import { sceneOf, type Drawn } from "@/lib/page"
import type { ChangeKind } from "@/lib/review"
import { work } from "@/lib/store"
import { FPS, nameOf, stamp, type Placed } from "@/lib/timeline"
import { matches } from "@/lib/video-kind"
import type { Scene, Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon } from "../icon"
import { MARKS } from "./tracks"

export const isLocked = (p: Video, scene?: Scene) => !!scene && !!p.locked?.some((k) => matches(k, scene))
/** Keeps the agent away from a scene, or lets it change it again. */
export const lockScene = (p: Video, scene: Scene, enabled = !isLocked(p, scene)) => work("lock", { i: p.scenes!.indexOf(scene), enabled })

function LockScene({ p, scene, i }: { p: Video; scene: Scene; i: number }) {
  const [own, setOwn] = useState<boolean | null>(null), on = own ?? isLocked(p, scene)
  return <button type="button" className="kk" aria-pressed={on} disabled={own !== null} aria-label={$t`${on ? $t`Unlock` : $t`Lock`} scene ${i + 1}`} data-tip={on ? $t`Unlock this scene` : $t`Lock it so the agent can't change it`} data-shortcut="K" onClick={async () => { setOwn(!on); await lockScene(p, scene, !on); setOwn(null) }}><Icon n="lock" /></button>
}

export function Scenes({ p, main, drawn, clock, marks, go }: { p: Video; main: Placed[]; drawn: Map<string, Drawn>; clock: PlayClock; marks?: Map<string, ChangeKind>; go: (x: Placed) => void }) {
  const now = useTimeValue(clock, (c) => { const n = Math.floor(c.t * FPS + 0.001), i = main.findIndex((x) => n < x.end); return i < 0 ? main.length - 1 : i }), list = useRef<HTMLOListElement>(null)
  useLayoutEffect(() => { const L = list.current; if (L && !L.matches(":hover")) L.children[now]?.scrollIntoView({ block: "nearest" }) }, [now])
  if (!main.length) return <p className="heNone">{$t`Nothing is on the timeline.`}</p>
  return <ol className="cl heScenes" ref={list}>{main.map((x, i) => {
    const scene = sceneOf(p, x.file), mark = marks?.get(x.id), src = drawn.get(x.media)?.picture ?? (x.file.kind === "scene" ? undefined : `/footage/${x.file.footage}/thumb`)
    return <li key={x.id} className={isLocked(p, scene) ? "kh" : ""}>
      <button type="button" className="ch" aria-current={i === now} onClick={() => go(x)}>
        {src ? <img src={src} alt="" onError={(e) => { e.currentTarget.style.visibility = "hidden" }} /> : <i className="heBlank" />}<span>{String(i + 1).padStart(2, "0")}</span><b title={nameOf(x.file)}>{nameOf(x.file)}</b><small>{mark ? MARKS[mark] : stamp(x.length)}</small>
      </button>
      {scene && <LockScene p={p} scene={scene} i={i} />}
    </li>
  })}</ol>
}
