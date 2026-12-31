// What is in a scene an agent drew, in rows under the main one: name, eye, and when it is seen. A click on a row and a click on the picture select the same thing
import { Fragment, useEffect, useRef, useState } from "react"
import { editOf, isFixed, manual_edits, pickThing, samePlace, useEdits } from "@/lib/edits"
import { pick } from "@/lib/editor"
import type { PlayClock } from "@/lib/playback-clock"
import { sceneOf } from "@/lib/page"
import { keyOf, lookAgain, lookOf, rowsOf, stretches, useAsk, useOpenScene, usePictures, useSeen, type Thing, type ThingPicture, type ThingRow } from "@/lib/things"
import { FPS, nameOf, stamp, type Media, type Placed } from "@/lib/timeline"
import type { ManualEdit, Video } from "@/lib/types"
import { aspectOf } from "@/lib/aspect"
import { $t } from "@/lib/i18n"
import { Icon } from "../icon"
import { ThingTile } from "./thing-picture"
import { BarPoints } from "./thing-points"

export interface Inside { media?: Media; canOpen: (x: Placed) => boolean; toggle: (x?: Placed) => void; /** how many rows it takes */ count: number; rows: ThingRow[]; more: number; all: boolean; setAll: (all: boolean) => void; state: "" | "looking" | "failed" | "empty"; again: () => void; ask: { key: string; look: string; media: Media } | null; video: string; /** small ones of the things, and one of the whole scene */ pictures?: Record<string, ThingPicture>; still?: string }

/** `isOff`: a change waits for a yes, so nothing can be opened. */
export function useInside(p: Video, isOff: boolean, clock: PlayClock): Inside {
  const [open, setOpen] = useOpenScene(p), media = isOff || p.by_hand ? undefined : open, key = media ? keyOf(p, media) : "", seen = useSeen(key), [all, setAll] = useState(false)
  const edits = useEdits((s) => s.L), item = useEdits((s) => s.item), { rows, rest } = Array.isArray(seen) && seen.length ? rowsOf(seen, edits) : { rows: [], rest: [] }
  // pictures of the things are taken again when nobody has changed anything for a moment, and never while the video plays
  const pictures = usePictures(key), now = lookOf(edits), [look, setLook] = useState(now), isOpen = !!media, scene = sceneOf(p, media)
  useEffect(() => {
    if (look === now) return
    if (!isOpen) return setLook(now)
    const timer = setInterval(() => { if (!clock.current) setLook(now) }, 800)
    return () => clearInterval(timer)
  }, [look, now, isOpen, clock])
  const isStale = Array.isArray(seen) && seen.length > 0 && pictures?.look !== look
  // what was picked on the picture always has its row
  const listed = all ? [...rows, ...rest] : [...rows, ...rest.filter((r) => item && r.things.some((x) => isPicked(x, item)))], state = !media ? "" : !seen ? "looking" : seen === "failed" ? "failed" : seen.length ? "" : "empty"
  return {
    media, rows: listed, more: rest.length, all, setAll, state, again: () => lookAgain(key), ask: media && (!seen || isStale) ? { key, look, media } : null, video: p.id, pictures: pictures?.L, still: scene?.picture ? `/p/${p.id}/shots/${scene.picture}?${p.version}` : undefined, count: !media ? 0 : state ? 1 : listed.length + (rest.length ? 1 : 0),
    canOpen: (x) => !isOff && !!sceneOf(p, x.file), toggle: (x) => { setAll(false); setOpen(x && x.media !== media?.id ? x.file : undefined) },
  }
}
const isPicked = (x: Thing, item: { k: string; i: string; p?: (string | number)[] }) => (x.k === "3d" ? item.k === "3d" : item.k !== "3d" && samePlace(x, item))

/** A copy of the page that nobody sees goes through the scene. It is there only until it has answered. */
export function LookInside({ p, ask }: { p: Video; ask: { key: string; media: Media } }) {
  const frame = useRef<HTMLIFrameElement>(null), kh = aspectOf(p), edits = useEdits((s) => s.L)
  useAsk(ask.key, frame, ask.media, edits)
  return <iframe ref={frame} className="heAsk" sandbox="allow-scripts" aria-hidden="true" tabIndex={-1} style={{ width: kh.w, height: kh.h }} src={`/p/${p.id}/web/index.html?${p.version}`} />
}

export function InsideRows({ inside, L, top, height, gap, label, zoom, clock, isHidden, seek }: { inside: Inside; L: Placed[]; top: number; height: number; gap: number; label: number; zoom: number; clock: PlayClock; /** items change places right now */ isHidden: boolean; seek: (picture: number) => void }) {
  const edits = useEdits((s) => s.L), item = useEdits((s) => s.item), { media, state } = inside
  if (!media) return null
  const at = (i: number) => ({ top: top + i * (height + gap), height }), name = nameOf(media), isHiddenThing = (x: Thing) => editOf(edits, x)?.hidden === 1, all = inside.rows.flatMap((r) => r.things)
  const around = (x: Thing) => x.inside.some((k) => all.some((y) => y.key === k && isHiddenThing(y)))
  const go = (x: Thing, bar: { start: number; end: number; best: number }) => {
    const now = Math.floor(clock.t * FPS + 0.001)
    clock.a.pause()
    if (now < bar.start || now >= bar.end) seek(bar.best)
    pick([]); pickThing(x)
  }
  return <div role="group" aria-label={$t`In “${name}”`}>
    {state && <div className="heRow" data-track="inside" style={at(0)}><span className="heName" data-inside /><span className="heSays" role="status">{state === "looking" ? $t`Looking at what is in this scene` : state === "failed" ? $t`This scene could not be read` : $t`Nothing in this scene can be picked`}{state === "failed" && <button type="button" className="gh sq" data-tip={$t`Try again`} aria-label={$t`Try again`} onPointerDown={(e) => e.stopPropagation()} onClick={inside.again}><Icon n="renew" /></button>}</span></div>}
    {inside.rows.map((r, i) => {
      const first = r.things[0]!, hidden = isHiddenThing(first), outside = !hidden && around(first)
      return <div className="heRow" data-track="inside" key={r.key} style={at(i)} role="group" aria-label={r.name}>
        <span className="heName" data-inside><i data-tip={r.about}><ThingTile video={inside.video} picture={r.things.length === 1 ? inside.pictures?.[first.key] : undefined} still={first.k === "3d" ? inside.still : undefined} icon={r.icon} /></i><span>{r.name}</span>{!isFixed(first) && <span className="heMarks"><Eye r={r} first={first} hidden={hidden} outside={outside} edits={edits} /></span>}</span>
        {!isHidden && r.things.flatMap((x) => stretches(L, media, x).map((b) => {
          const on = !!item && isPicked(x, item), text = x.k === "captions" || (x.k === "text" && x.called) ? (edits.find((o) => o.i !== "cap" && samePlace(o, x))?.t ?? x.words ?? x.label) : r.name
          return <Fragment key={`${x.key} ${b.start}`}><button type="button" className="heThing" data-on={on ? "" : undefined} data-hidden={hidden || outside ? "" : undefined} aria-pressed={on} style={{ left: label + b.start * zoom, width: Math.max(4, (b.end - b.start) * zoom - 1) }}
            data-tip={first.k === "3d" ? r.about : $t`${text}, ${stamp(b.start)} to ${stamp(b.end)}. When it is seen is set in the scene: ask the agent to change it.`} aria-label={[text, $t`starts at ${stamp(b.start)}`, $t`${((b.end - b.start) / FPS).toFixed(1)} seconds long`, hidden && $t`hidden`].filter(Boolean).join(", ")}
            onPointerDown={(e) => e.stopPropagation()} onClick={() => go(x, b)}><span>{text}</span></button>{on && !isFixed(x) && <BarPoints x={x} o={editOf(edits, x)} bar={b} label={label} zoom={zoom} clock={clock} />}</Fragment>
        }))}
      </div>
    })}
    {!state && inside.more > 0 && <div className="heRow" data-track="inside" data-more style={at(inside.rows.length)}><span className="heName" data-inside><button type="button" className="heMore" aria-expanded={inside.all} onPointerDown={(e) => e.stopPropagation()} onClick={() => inside.setAll(!inside.all)}><Icon n="chevron" />{inside.all ? $t`Fewer` : $t`${inside.more} more`}</button></span></div>}
  </div>
}

function Eye({ r, first, hidden, outside, edits }: { r: ThingRow; first: Thing; hidden: boolean; outside: boolean; edits: ManualEdit[] }) {
  const about = outside ? $t`Hidden together with what is around it` : hidden ? $t`Show again` : $t`Hide|in a scene`
  return <button type="button" className="gh sq" aria-pressed={hidden} aria-label={`${r.name}: ${about}`} data-tip={about} disabled={outside} onPointerDown={(e) => e.stopPropagation()} onClick={() => manual_edits({ hidden: editOf(edits, first)?.hidden ? undefined : 1 }, "", first)}><Icon n={hidden || outside ? "hidden" : "eye"} /></button>
}
