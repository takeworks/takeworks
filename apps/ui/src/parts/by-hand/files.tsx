// The user's own files next to the timeline: drag one onto it, or press + to put it in at the playhead
import { useEffect, useMemo, useState } from "react"
import { mmss } from "@/lib/format"
import { levels, loadClips, stem, visible, type Clip } from "@/lib/footage"
import { useStore } from "@/lib/store"
import type { PlayClock } from "@/lib/playback-clock"
import { useScreen } from "@/lib/screen"
import { FPS } from "@/lib/timeline"
import type { Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { AddButton, Preview } from "../footage"
import { Icon } from "../icon"
import { useCarry, type Placer } from "./carry"
import { RecordButton, RecordProblem } from "./record-screen"

const carried = (c: Clip) => ({ footage: c.id, name: stem(c.name), kind: c.kind, length: c.kind === "image" ? 3 * FPS : Math.max(1, Math.floor((c.seconds ?? 1) * FPS)) })

function File({ c, placer }: { c: Clip; placer: Placer }) {
  const hand = useCarry(carried(c), placer), [see, setSee] = useState(false), name = stem(c.name)
  return <li className="heFile" data-kind={c.kind}>
    <button type="button" className="heShow" aria-label={$t`Preview ${name}`} {...hand} onClick={() => setSee(true)}>
      <span>{c.kind === "audio" ? <Icon n="music" /> : <img src={`/footage/${c.id}/thumb`} alt="" loading="lazy" draggable={false} />}{!!c.seconds && <i>{mmss(c.seconds)}</i>}</span>
      <b title={c.name}>{name}</b>
    </button>
    <button type="button" className="hePlus" data-tip={$t`Add at the playhead`} aria-label={$t`Add ${name} at the playhead`} onClick={() => placer.add(carried(c))}><Icon n="plus" /></button>
    {see && <Preview c={c} done={() => setSee(false)} />}
  </li>
}

export function Files({ p, placer, clock }: { p: Video; placer: Placer; clock: PlayClock }) {
  const all = useStore((s) => s.clips), [q, setQ] = useState(""), screen = useScreen()
  useEffect(() => { void loadClips() }, [])
  const L = useMemo(() => visible(all, levels(p.id, p.project)), [all, p.id, p.project]), word = q.trim().toLowerCase(), shown = L.filter((c) => c.name.toLowerCase().includes(word))
  return <>
    <div className="heTools">
      <input value={q} onChange={(e) => setQ(e.target.value)} placeholder={$t`Search by name`} aria-label={$t`Search by name`} />
      <RecordButton video={p.id} clock={clock} screen={screen} />
      <AddButton scope={`video:${p.id}`} variant="secondary" bare>{$t`Add files`}</AddButton>
    </div>
    <RecordProblem video={p.id} screen={screen} />
    <div className="heList">{shown.length ? <ul className="heGrid">{shown.map((c) => <File key={c.id} c={c} placer={placer} />)}</ul> : <p className="heNone">{word ? $t`No file with that name` : $t`Clips, photos and sounds you add show up here. Then drag them onto the timeline.`}</p>}</div>
  </>
}
