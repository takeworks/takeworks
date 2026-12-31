// The captions as text: every line can be corrected, split with Enter and joined with Backspace, as in a document
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react"
import { flushSync } from "react-dom"
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { captionAt, captionItems, captionParts, stepPicture, whole, wordsOf, type CaptionPart } from "@/lib/captions"
import { captionTargets, edit, makeCaptions, pick, removeCaptions, setEditor, sketch, stopCaptions, useEditor } from "@/lib/editor"
import { mmss, serverText } from "@/lib/format"
import { missingIn, pictureOf, useChoices } from "@/lib/lettering"
import { useTimeValue, type PlayClock } from "@/lib/playback-clock"
import { read } from "@/lib/store"
import { FPS, stamp, type Command, type Look } from "@/lib/timeline"
import type { Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon, type IconName } from "../icon"
import { useMachineCheck } from "../setup"
import { mb, Slider } from "./look"
import { Colours, Finer, FontPicker, paintOf } from "./text-look"

const NAMES: Record<string, string> = { clean: $t`Clean|look`, spoken: $t`Spoken word|look`, box: $t`Box|look`, pair: $t`Two words|look`, single: $t`One word|look`, film: $t`Film|look` }

/** Puts the cursor into a line of the list, as soon as it is there. */
export function toLine(id: string, start: number, at = 0) {
  requestAnimationFrame(() => {
    const e = document.querySelector<HTMLTextAreaElement>(`.heLines [data-line="${id} ${start}"] textarea`)
    if (!e) return
    e.focus({ preventScroll: true })
    e.setSelectionRange(at, at)
    e.closest("li")!.scrollIntoView({ block: "nearest" })
  })
}
const partOf = (value: string, icon: IconName, name: string) => ({ value, label: "", icon: <Icon n={icon} />, title: name, ariaLabel: name })
const linesNow = () => { const p = read().p; return p ? captionParts(p.captions, p.timeline?.items) : [] }

export function CaptionPanel({ p, clock, seek }: { p: Video; clock: PlayClock; seek: (picture: number) => void }) {
  const draft = useEditor((s) => s.draft), items = draft ?? p.timeline!.items, L = captionParts(p.captions, items), has = captionItems(p.timeline).length > 0, [part, setPart] = useState<"words" | "look">("words"), c = p.captioning
  if (!c) return null
  const { running, step, file, problem } = c.state
  const progress = running && <div className="heFail" role="status"><p>{step === "Listening" && file ? $t`Listening to “${file}”` : serverText(step) || $t`Starting`}</p><button type="button" className="gh sq" data-tip={$t`Stop|job`} aria-label={$t`Stop|job`} onClick={() => void stopCaptions()}><Icon n="stop" /></button></div>
  const failed = !running && problem && <p className="heFail" role="alert">{serverText(problem)}</p>
  if (!has) return <div className="heLook heBegin">
    <header><b>{$t`Captions`}</b><small>{$t`What is said, written on the picture`}</small></header>
    {progress}{failed}
    {!running && (c.files ? <Make c={c}>{$t`Make captions`}</Make> : <p className="heHint">{$t`Nobody speaks on this timeline yet, or the scenes show captions of their own. Add a clip with speech.`}</p>)}
    <p className="heHint">{$t`The app listens on this computer. Nothing is sent anywhere, and no agent is needed.`}</p>
  </div>
  return <>
    <div className="heTools"><SegmentedControl size="sm" aria-label={$t`Captions`} value={part} onValueChange={(v) => setPart(v as "words" | "look")} options={[partOf("words", "row", $t`Words`), partOf("look", "text", $t`Look`)]} /></div>
    {(progress || failed || c.missing > 0) && <div className="heNote_">{progress}{failed}{!running && c.missing > 0 && <Make c={c} small>{c.missing === 1 ? $t`Caption 1 more clip` : $t`Caption ${c.missing} more clips`}</Make>}</div>}
    {part === "words" ? <Lines L={L} clock={clock} seek={seek} /> : <CaptionLook p={p} L={L} running={running} />}
  </>
}

/** Makes them, or first gets what the app needs to hear. */
function Make({ c, small, children }: { c: NonNullable<Video["captioning"]>; small?: boolean; children: string }) {
  if (c.listens && !c.can_listen) return <Install />
  return <button type="button" className={small ? "sub sm" : "primary"} onClick={() => void makeCaptions()}>{children}</button>
}
function Install() {
  const { c, install, runInstall } = useMachineCheck(), need = c?.checks.find((x) => x.id === "transcribe"), state = install.transcribe, isHere = !!need?.installed, was = useRef(isHere)
  useEffect(() => { if (isHere && !was.current) void makeCaptions(); was.current = isHere }, [isHere]) // it was asked for already
  if (!need) return null
  if (isHere) return <button type="button" className="primary" onClick={() => void makeCaptions()}>{$t`Make captions`}</button>
  if (state?.st === "running") return <div className="heFail" role="status"><p>{$t`Getting the speech model, ${state.total ? Math.round((state.done / state.total) * 100) : 0}%`}</p><button type="button" className="gh sq" data-tip={$t`Stop|job`} aria-label={$t`Stop|job`} onClick={() => void runInstall("transcribe", true)}><Icon n="stop" /></button></div>
  return <div className="heFail"><p>{$t`To hear speech the app needs a model once, about ${mb((need.install?.mb ?? 76) * 1e6)}. It stays on this computer.`}</p>{state?.st === "failed" && <p role="alert">{serverText(state.jobs)}</p>}<button type="button" className="primary" onClick={() => void runInstall("transcribe")}>{$t`Get the model`}</button></div>
}

function Lines({ L, clock, seek }: { L: CaptionPart[]; clock: PlayClock; seek: (picture: number) => void }) {
  const list = useRef<HTMLOListElement>(null), now = useTimeValue(clock, () => captionAt(L, Math.floor(clock.t * FPS + 0.001)))
  useEffect(() => { // goes along with the video, unless somebody is writing
    const e = list.current?.children[now]
    if (e && !list.current!.contains(document.activeElement)) e.scrollIntoView({ block: "nearest" })
  }, [now])
  return <ol className="heLines" ref={list} aria-label={$t`Captions`}>
    {L.map((x, i) => <Line key={`${x.id} ${x.start}`} x={x} before={L[i - 1]} next={L[i + 1]} on={i === now} seek={seek} />)}
    {!L.length && <li className="heNone">{$t`The parts with captions were cut out. They come back when you bring those parts back.`}</li>}
  </ol>
}

function Line({ x, before, next, on, seek }: { x: CaptionPart; before?: CaptionPart; next?: CaptionPart; on: boolean; seek: (picture: number) => void }) {
  const [own, setOwn] = useState<string | null>(null), last = useRef(own), field = useRef<HTMLTextAreaElement>(null), text = own ?? x.line.text
  const write = (s: string | null) => { last.current = s; setOwn(s) }
  useLayoutEffect(() => { const e = field.current!; e.style.height = "0"; e.style.height = `${e.scrollHeight}px` }, [text])
  /** What was typed, as a command. It is asked for once. */
  const typed = (): Command[] => {
    const s = last.current?.replace(/\s+/g, " ").trim()
    write(null)
    if (s === undefined || s === x.line.text) return []
    const words = whole(x, s)
    return [words ? { do: "set", ids: [x.id], words } : { do: "delete", ids: [x.id] }]
  }
  const save = () => { const c = typed(); if (c.length) void edit(...c) }
  const leave = useRef(save); leave.current = save
  useEffect(() => () => leave.current(), [])
  const divide = async (at: number) => {
    const s = last.current ?? x.line.text, left = wordsOf(s.slice(0, at)).length, word = x.line.first + left
    if (!left || left >= wordsOf(s).length) return
    const start = x.start
    if (!(await edit(...typed(), { do: "split_caption", id: x.id, word }))) return
    const now = linesNow(), y = now[now.findIndex((z) => z.id === x.id && z.start === start) + 1]
    if (y) toLine(y.id, y.start)
  }
  const join = async (a: CaptionPart, b: CaptionPart, at: number) => {
    if (a.media !== b.media || a.id === b.id) return
    if (await edit(...typed(), { do: "join_captions", ids: [a.id, b.id] })) toLine(a.id, a.start, at)
  }
  const key = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    const f = e.currentTarget, { selectionStart: a, selectionEnd: b } = f
    if (e.nativeEvent.isComposing) return
    if (e.key === "Enter") { e.preventDefault(); if (e.metaKey || e.ctrlKey) f.blur(); else void divide(a) }
    else if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); flushSync(() => write(null)); f.blur() }
    else if (e.key === "Backspace" && a === 0 && b === 0 && before) { e.preventDefault(); void join(before, x, before.line.text.length + 1) }
    else if (e.key === "Delete" && a === f.value.length && b === a && next) { e.preventDefault(); void join(x, next, f.value.trim().length + 1) }
    else if (e.key === "ArrowUp" && a === 0 && b === 0 && before) { e.preventDefault(); toLine(before.id, before.start, before.line.text.length) }
    else if (e.key === "ArrowDown" && a === f.value.length && next) { e.preventDefault(); toLine(next.id, next.start) }
  }
  return <li data-line={`${x.id} ${x.start}`} data-on={on ? "" : undefined}>
    <button type="button" tabIndex={-1} aria-label={$t`Go to ${stamp(x.start)}`} onClick={() => { seek(x.start); pick([x.id]) }}>{mmss(x.start / FPS)}</button>
    <textarea ref={field} rows={1} maxLength={600} value={text} spellCheck={false} aria-label={$t`Caption at ${stamp(x.start)}`} onChange={(e) => write(e.target.value.replace(/\n/g, " "))} onKeyDown={key} onBlur={save}
      onFocus={() => { if (!on) seek(x.start); setEditor({ picked: [x.id] }) }} />
  </li>
}

function CaptionLook({ p, L, running }: { p: Video; L: CaptionPart[]; running: boolean }) {
  const choices = useChoices(), picked = useEditor((s) => s.picked), together = useEditor((s) => s.together), x = L.find((y) => picked.includes(y.id)) ?? L[0], [missing, setMissing] = useState("")
  const t = x?.text, pace = x?.caption, url = t ? pictureOf(p, t) : ""
  useEffect(() => { let here = true; if (url) void missingIn(url).then((s) => { if (here) setMissing(s) }); return () => { here = false } }, [url])
  if (!x || !t || !pace) return null
  const change = (look: Look, done = true) => { const ids = captionTargets(); if (done) void edit({ do: "set", ids, ...look }); else sketch(look, ids) }
  const looks = (a: typeof t, at_once: number, light?: string | null) => ({ ...paintOf(a), size: a.size, at_once, light: light ?? null })
  const now = JSON.stringify(looks(t, pace.at_once, pace.light))
  return <div className="heLook">
    {missing && <p className="heFail">{$t`These characters cannot be shown on the picture: ${missing}`}</p>}
    <div className="heStyles" data-many="" role="group" aria-label={$t`Look`}>{choices?.captions.map((c) => {
      const words = c.at_once === 1 ? $t`Hello` : $t`Hello there`, look = looks(c.text, c.at_once, c.light)
      return <button type="button" key={c.look} aria-pressed={JSON.stringify(look) === now} onClick={() => change(look)}><span><img src={stepPicture({ ...p, aspect: undefined }, { text: { ...c.text, size: 80 }, caption: { words: [], at_once: c.at_once, light: c.light } }, [0, 1, words, c.light ? 0 : null])} alt="" /></span><small>{NAMES[c.look]}</small></button>
    })}</div>
    <label className="heMute"><input type="checkbox" checked={together} onChange={(e) => setEditor({ together: e.target.checked })} />{$t`Change all captions together`}</label>
    <div className="heFit"><span>{$t`Words at once`}</span><SegmentedControl size="sm" aria-label={$t`Words at once`} value={String(pace.at_once)} onValueChange={(v) => change({ at_once: +v })} options={[...new Set([1, 2, 3, pace.at_once].filter(Boolean))].map((n) => ({ value: String(n), label: String(n) })).concat({ value: "0", label: $t`All|words` })} /></div>
    <FontPicker font={t.font} change={(font) => change({ font })} />
    <Slider name={$t`Size`} v={Math.round(t.size)} min={24} max={240} step={2} text={String} change={(size) => change({ size })} live={(size) => change({ size }, false)} />
    <Colours name={$t`Color`} value={t.color} change={(c, done) => change({ color: c! }, done)} />
    <Colours name={$t`Spoken|colour`} none value={pace.light ?? null} change={(light, done) => change({ light }, done)} />
    <Colours name={$t`Box|text`} none value={t.background ?? null} change={(background, done) => change({ background }, done)} />
    <Colours name={$t`Edge|text`} none value={t.outline ?? null} change={(outline, done) => change({ outline }, done)} />
    <Finer t={t} change={change} />
    <div className="heEnd"><button type="button" className="gh sq" disabled={running} data-tip={$t`Make them again. This replaces every caption, also those you corrected.`} aria-label={$t`Make them again`} onClick={() => void makeCaptions(true)}><Icon n="renew" /></button><button type="button" className="gh sq" data-tip={$t`Remove captions`} aria-label={$t`Remove captions`} onClick={() => void removeCaptions()}><Icon n="trash" /></button></div>
  </div>
}
