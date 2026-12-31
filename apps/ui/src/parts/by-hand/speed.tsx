// How fast clips and sounds are played. The steps most people want, and any value in between
import { useEffect, useState } from "react"
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { edit } from "@/lib/editor"
import { FASTEST, SLOWEST, speedName, type Placed } from "@/lib/timeline"
import { $t } from "@/lib/i18n"
import { Group } from "./group"
import { NumberField } from "./number-field"

export const SPEEDS = [0.25, 0.5, 1, 1.5, 2, 4]
/** One change, whatever is selected. */
export const playAt = (L: Placed[], speed: number) => edit({ do: "speed", ids: L.map((x) => x.id), speed })

export function SpeedPanel({ L }: { L: Placed[] }) {
  const all = [...new Set(L.map((x) => x.speed ?? 1))], one = all.length === 1 ? all[0]! : undefined, [own, setOwn] = useState<number | null>(null), now = own ?? (one ?? 1) * 100
  useEffect(() => setOwn(null), [one])
  return <Group id="speed" name={$t`Speed`} value={one === 1 ? "" : one ? speedName(one) : $t`Different|speeds`} reset={() => playAt(L, 1)}>
    <SegmentedControl size="sm" className="heSpeeds" aria-label={$t`Speed`} value={one ? String(one) : ""} onValueChange={(v) => void playAt(L, +v)} options={SPEEDS.map((v) => ({ value: String(v), label: speedName(v) }))} />
    <div className="heFit"><span>{$t`Any speed`}</span><NumberField name={$t`Speed in percent`} unit="%" v={now} min={SLOWEST * 100} max={FASTEST * 100} read={(n) => (n <= FASTEST ? n * 100 : n)} live={setOwn} change={(v) => { setOwn(v); void playAt(L, v / 100).then((ok) => { if (!ok) setOwn(null) }) }} cancel={() => setOwn(null)} /></div>
  </Group>
}
