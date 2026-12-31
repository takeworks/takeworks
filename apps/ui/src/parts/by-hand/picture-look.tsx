// How the picture of a clip itself looks: which part is seen, its corners, what lies behind it, and its colours
import { edit, editor, placedNow, set, setEditor, sketch, useEditor } from "@/lib/editor"
import { useChoices } from "@/lib/lettering"
import { BLACK, filterOf, isCut, isToned, PLAIN, sameTone, UNCUT, type Tone } from "@/lib/look"
import type { PlayClock } from "@/lib/playback-clock"
import { FPS, type Placed } from "@/lib/timeline"
import { $t } from "@/lib/i18n"
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { Icon } from "../icon"
import { Group } from "./group"
import { Slider } from "./look"
import { isUsual } from "./on-picture"
import { Colours, Row } from "./text-look"

const FILTERS: Record<string, string> = { vivid: $t`Vivid|filter`, warm: $t`Warm|filter`, cool: $t`Cool|filter`, soft: $t`Soft|filter`, faded: $t`Faded|filter`, mono: $t`Mono|filter` }
const TONES: [keyof Tone, string][] = [["light", $t`Light|colour`], ["contrast", $t`Contrast`], ["saturation", $t`Saturation`], ["warmth", $t`Warmth`]]
const signed = (v: number) => (v > 0 ? `+${v}` : `${v}`)

/** Shows all of the picture, to choose the part that is seen. */
function crop(x: Placed, clock: PlayClock) {
  if (editor().cropping === x.id) return setEditor({ cropping: null })
  const n = Math.floor(clock.t * FPS + 0.001)
  clock.a.pause()
  if (n < x.start || n >= x.end) clock.mentions((x.start + 0.02) / FPS)
  setEditor({ cropping: x.id })
}

/** `L`: the clips, photos and scenes that are selected, either on the main row or over it. */
export function PictureLook({ L, clock, picture }: { L: Placed[]; clock: PlayClock; /** the picture of a drawn scene */ picture?: string }) {
  const cropping = useEditor((s) => s.cropping), filters = useChoices()?.filters ?? [], x = L[0]!, one = L.length === 1, drawn = L.some((y) => y.file.kind === "scene"), over = x.track === "layer", usual = over ? "fit" : "fill", /** what follows clicks covers the frame, though its sides are still there */ fit = x.follows ? "fill" : x.fit
  const tone = x.tone ?? PLAIN, look = filters.find((f) => sameTone(f.tone, tone)), round = Math.round((x.round ?? 0) * 100), behind = x.behind ?? BLACK, isSeen = !over && L.some((y) => !isUsual(y) || y.round || (y.behind ?? BLACK) !== BLACK)
  const what = [isCut(x) && $t`Cropped`, (x.mirror_x || x.mirror_y) && $t`Mirrored`, !drawn && fit !== usual && (over ? $t`Fill` : $t`Show all`), round > 0 && $t`Round corners`].filter(Boolean).join(", ")
  const toned = isToned(x), thumb = picture ?? `/footage/${x.file.footage}/thumb`, all = placedNow().filter((y) => y.track === "main" || (y.track === "layer" && !!y.media)), others = one ? all.filter((y) => y.id !== x.id && !sameTone(y.tone ?? PLAIN, tone)) : []
  return <>
    <Group id="picture" name={$t`Picture`} value={what} reset={() => set({ round: 0, ...(!drawn && { crop: UNCUT, mirror_x: false, mirror_y: false, ...(!x.follows && { fit: usual as Placed["fit"] }) }) })}>
      {!drawn && <>
        <div className="heFit"><span id="heFit">{$t`In the frame`}</span><SegmentedControl size="sm" aria-label={$t`In the frame`} value={fit} onValueChange={(v) => void set({ fit: v as Placed["fit"] })} options={[{ value: "fill", label: $t`Fill` }, { value: "fit", label: $t`Show all` }]} /></div>
        <div className="heMotions" role="group" aria-label={$t`Picture`}>
          <button type="button" className="gh sq" data-tip={$t`Crop`} aria-label={$t`Crop`} aria-pressed={cropping === x.id} disabled={!one || !x.file.w || x.file.copy === "failed"} onClick={() => crop(x, clock)}><Icon n="crop" /></button>
          <button type="button" className="gh sq" data-tip={$t`Swap left and right`} aria-label={$t`Swap left and right`} aria-pressed={!!x.mirror_x} onClick={() => void set({ mirror_x: !x.mirror_x })}><Icon n="mirror" /></button>
          <button type="button" className="gh sq heUp" data-tip={$t`Swap up and down`} aria-label={$t`Swap up and down`} aria-pressed={!!x.mirror_y} onClick={() => void set({ mirror_y: !x.mirror_y })}><Icon n="mirror" /></button>
        </div>
      </>}
      <Slider name={$t`Round corners`} v={round} max={100} step={1} text={(v) => `${v}%`} live={(v) => sketch({ round: v / 100 })} change={(v) => void set({ round: v / 100 })} />
    </Group>
    {isSeen && <Group id="behind" name={$t`Behind it`} value={behind === BLACK ? "" : behind === "blur" ? $t`Blurred` : $t`Color`} reset={() => set({ behind: BLACK })}>
      <Colours name={$t`Color`} value={behind === "blur" ? null : behind} black change={(c, done) => (done ? void set({ behind: c ?? BLACK }) : sketch({ behind: c ?? BLACK }))} />
      {!drawn && <Row name={$t`Blurred`}><button type="button" className="gh sq" data-tip={$t`The picture itself, large and blurred`} aria-label={$t`The picture itself, large and blurred`} aria-pressed={behind === "blur"} onClick={() => void set({ behind: behind === "blur" ? BLACK : "blur" })}><Icon n="blur" /></button></Row>}
    </Group>}
    <Group id="colour" name={$t`Color`} value={!toned ? "" : look ? FILTERS[look.filter] ?? "" : $t`Changed|colour`} reset={() => set({ tone: PLAIN })}>
      <div className="heFilters" role="group" aria-label={$t`Colors that are ready`}>
        {[{ filter: "none", tone: PLAIN }, ...filters].map((f) => <button type="button" key={f.filter} aria-pressed={sameTone(f.tone, tone)} onClick={() => void set({ tone: f.tone })}><span><img src={thumb} alt="" style={{ filter: filterOf(f.tone) }} /></span><small>{f.filter === "none" ? $t`As it was` : FILTERS[f.filter]}</small></button>)}
      </div>
      {TONES.map(([k, name]) => <Slider key={k} name={name} v={Math.round(tone[k] * 100)} min={-100} max={100} step={1} text={signed} live={(v) => sketch({ tone: { [k]: v / 100 } })} change={(v) => void set({ tone: { [k]: v / 100 } })} />)}
      {others.length > 0 && <button type="button" className="sub sm" onClick={() => void edit({ do: "set", ids: all.map((y) => y.id), tone })}>{$t`Same for all clips`}</button>}
    </Group>
  </>
}
