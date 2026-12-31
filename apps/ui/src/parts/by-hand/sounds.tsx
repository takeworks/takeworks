// Music of the library and the sound effects that ship with the app. The app never picks one by itself
import { useEffect, useState } from "react"
import { decimal, mmss } from "@/lib/format"
import { EN } from "@/lib/i18n"
import { send } from "@/lib/store"
import { FPS, soundName, type TrackName } from "@/lib/timeline"
import type { Track } from "@/lib/types"
import { useSample } from "@/lib/voices"
import { $t } from "@/lib/i18n"
import { Icon } from "../icon"
import { useCarry, type Placer } from "./carry"

interface Effect { name: string; group: string; about: string; duration: number; en?: { about: string; group: string } }
interface Row { id: string; name: string; about: string; seconds: number; preview: string; track: TrackName }
const title = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)

function Sound({ x, playing, play, placer }: { x: Row; playing: boolean; play: () => void; placer: Placer }) {
  const c = { footage: x.id, name: x.name, kind: "audio" as const, track: x.track, length: Math.max(1, Math.floor(x.seconds * FPS)) }, hand = useCarry(c, placer)
  return <li className="heSound">
    <button type="button" className="hePlay" aria-pressed={playing} aria-label={playing ? $t`Stop ${x.name}` : $t`Listen to ${x.name}`} data-tip={x.about || undefined} {...hand} onClick={play}>
      <Icon n={playing ? "stop" : "play"} /><b>{x.name}</b><small>{x.seconds < 10 ? `${decimal(x.seconds)} s` : mmss(x.seconds)}</small>
    </button>
    <button type="button" className="hePlus" data-tip={$t`Add at the playhead`} aria-label={$t`Add ${x.name} at the playhead`} onClick={() => placer.add(c)}><Icon n="plus" /></button>
  </li>
}

export function Sounds({ placer }: { placer: Placer }) {
  const [songs, setSongs] = useState<Row[]>([]), [effects, setEffects] = useState<(Row & { group: string })[]>([]), [q, setQ] = useState(""), sample = useSample()
  useEffect(() => {
    void send<Track[]>("music").then((L) => setSongs(L.map((x) => ({ id: `music:${x.code}`, name: x.name, about: "", seconds: x.duration, preview: `/music/${x.code}.m4a`, track: "music" }))), () => {})
    void send<Effect[]>("sounds").then((L) => setEffects(L.map((x) => ({ id: `sound:${x.name}`, name: soundName(x.name), about: title((EN && x.en?.about) || x.about), group: title((EN && x.en?.group) || x.group), seconds: x.duration, preview: `/sounds/${x.name}`, track: "effects" }))), () => {})
  }, [])
  const word = q.trim().toLowerCase(), fits = (x: Row) => `${x.name} ${x.about}`.toLowerCase().includes(word), M = songs.filter(fits), E = effects.filter(fits)
  const list = (L: Row[]) => <ul>{L.map((x) => <Sound key={x.id} x={x} playing={sample.playing === x.id} play={() => sample.toggle(x)} placer={placer} />)}</ul>
  return <>
    <div className="heTools"><input value={q} onChange={(e) => setQ(e.target.value)} placeholder={$t`Search sounds`} aria-label={$t`Search sounds`} /></div>
    <div className="heList">
      {M.length > 0 && <section><h3>{$t`Music`}</h3>{list(M)}</section>}
      {[...new Set(E.map((x) => x.group))].map((g) => <section key={g}><h3>{g}</h3>{list(E.filter((x) => x.group === g))}</section>)}
      {!M.length && !E.length && <p className="heNone">{word ? $t`No sound with that name` : $t`No sounds here yet`}</p>}
    </div>
  </>
}
