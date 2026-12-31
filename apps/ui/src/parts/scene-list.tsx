// Scene list and scene lock
import { useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react"
import { matches, type Cut } from "@/lib/video-kind"
import { decimal } from "@/lib/format"
import { animate, N } from "@/lib/motion"
import { useTime, useTimeValue, type PlayClock } from "@/lib/playback-clock"
import { foldPanel } from "@/lib/panels"
import { work, useStore } from "@/lib/store"
import type { SceneMark, Video } from "@/lib/types"
import { Icon } from "./icon"
import { NumberBox } from "./common"
import { $t } from "@/lib/i18n"

/** What both the timeline and the scene list share. ci: the current scene. */
export function useSceneTools(p: Video, cutNow: Cut | null, dh: PlayClock) {
  const CA = cutNow?.scenes ?? [], ci = useTimeValue(dh, (d) => Math.max(0, CA.findLastIndex((c) => d.t >= c.a - 0.01)))
  const [waiting, setWaiting] = useState<ReadonlyMap<number, boolean>>(new Map())
  // which scene just changed in the pending edit version
  const change = useMemo(() => CA.map((c, i) => {
    const X = p.review, j = X?.changed.find((j) => (X.scenes[j] ? matches(X.scenes[j], c) : j === i))
    return j === undefined ? 0 : X!.outside.includes(j) ? 2 : 1
  }), [cutNow, p.review])
  const isLocked = (i: number) => waiting.get(i) ?? !!p.locked?.some((k) => matches(k, CA[i]))
  const jump = (i: number) => CA[i] && dh.mentions(CA[i].a + 0.01)
  return {
    CA, ci, change, isLocked, jump,
    lockCount: CA.filter((_, i) => isLocked(i)).length,
    layer: (i: number) => `${isLocked(i) ? "kh " : ""}${change[i] ? "dx " : ""}${change[i] === 2 ? "ng" : ""}`,
    /** Lock: shows immediately, and is reverted if the server refuses. */
    lock: async (i: number) => {
      if (!CA[i] || waiting.has(i)) return
      const v = !isLocked(i)
      setWaiting((m) => new Map(m).set(i, v))
      document.querySelectorAll(`.kk[data-k="${i}"] svg`).forEach((e) => animate(e, [{ transform: "none" }, { transform: v ? "translateY(1.5px) scale(.9)" : "translateY(-1.5px) scale(1.06)", offset: 0.4 }, { transform: "none" }], { duration: N.slow }))
      await work("lock", { i, enabled: v })
      setWaiting((m) => { const n = new Map(m); n.delete(i); return n })
    },
    /** Jump to a scene in the edit version: match by name and time, and if not found, by index. */
    toScene: (k: SceneMark | undefined, i: number) => { const n = CA.findIndex((c) => matches(k, c)); jump(Math.min(CA.length - 1, n < 0 ? i : n)) },
  }
}
export type SceneTools = ReturnType<typeof useSceneTools>

export function LockButton({ i, captions }: { i: number; captions: SceneTools }) {
  const v = captions.isLocked(i)
  return <button type="button" className="kk" data-k={i} tabIndex={-1} aria-pressed={v} aria-label={$t`${v ? $t`Unlock` : $t`Lock`} scene ${i + 1}`} data-tip={v ? $t`Unlock this scene` : $t`Lock it so the agent can't change it`} data-shortcut="K" onClick={() => captions.lock(i)}><Icon n="lock" /></button>
}

export function SceneList({ ref, p, cutNow, dh, captions, edit, change }: { /** the Edit panel, shown in place of the scene list */ edit: React.ReactNode; change: React.ReactNode; ref: RefObject<HTMLElement | null>; p: Video; cutNow: Cut | null; dh: PlayClock; captions: SceneTools }) {
  const compact = useStore((s) => s.scenesCompact), { CA, ci } = captions, cl = useRef<HTMLOListElement>(null)
  useTime(dh, () => {
    const c = CA[ci], b = cl.current?.children[ci]?.querySelector<HTMLElement>(".ch>i")
    if (c && b) b.style.transform = `scaleX(${Math.max(0, Math.min(1, (dh.t - c.a) / (c.b - c.a)))})`
  })
  useLayoutEffect(() => {
    const L = cl.current!, h = L.children[ci] as HTMLElement | undefined
    if (!h?.clientHeight || L.matches(":hover")) return
    const y = h.offsetTop - L.offsetTop
    if (y < L.scrollTop || y + h.offsetHeight > L.scrollTop + L.clientHeight) L.scrollTop = y - L.clientHeight / 2
  }, [ci])
  return (
    <section className="center pc" id="scenes-panel" aria-label={$t`Scenes`} ref={ref}>
      <header className="dt"><div className="dtd_">{change}</div><span className="r">{!!captions.lockCount && <span className="sk" data-tip={$t`${captions.lockCount} locked scenes`}><Icon n="lock" />{captions.lockCount}</span>}<span>{CA.length > 0 && <NumberBox c="dc" t={String(ci + 1).padStart(2, "0")} />}<span className="tsc">{CA.length || ""}</span></span></span><button type="button" className="gb" aria-expanded={!compact} aria-label={compact ? $t`Expand scenes panel` : $t`Collapse scenes panel`} data-tip={compact ? $t`Expand` : $t`Collapse`} onClick={() => foldPanel("scenes")}><Icon n="board" /></button></header>
      {edit}
      <ol className="cl" ref={cl} hidden={!!edit}>{CA.map((c, i) => (
        <li key={i} className={captions.layer(i)}>
          <button className="ch" data-c={i} data-tip={compact ? c.name : undefined} aria-label={compact ? $t`Scene ${i + 1}: ${c.name}` : undefined} aria-current={i === ci} onClick={() => captions.jump(i)}>
            <img src={`/p/${p.id}/shots/${c.picture}?${cutNow!.version}`} alt="" /><span>{String(i + 1).padStart(2, "0")}</span><b data-tip={c.name} data-is_cut="">{c.name}</b>
            <small>{["", $t`changed`, $t`also changed`][captions.change[i]] || decimal(c.b - c.a) + "s"}</small><i />
          </button>
          <LockButton i={i} captions={captions} />
        </li>
      ))}</ol>
    </section>
  )
}
