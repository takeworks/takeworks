// What the agent calls while making a video, one line per call in the conversation
import { ReportButton } from "@/parts/problem-report"
import { hasText, aspectStyle } from "@/lib/aspect"
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode, type Ref } from "react"
import { clock, serverText, mmss, decimal, domain } from "@/lib/format"
import { appear, drawTick } from "@/lib/motion"
import { waveform } from "@/lib/playback-clock"
import { go, toggleOpen, work, useStore } from "@/lib/store"
import type { Step, ToolCall, StepName, Video } from "@/lib/types"
import { Icon } from "./icon"
import { List, ElapsedTime, Gap } from "./common"
import { Shimmer, ThinkingGlyph } from "./thinking-glyph"
import { SourceList } from "./source-list"
import { $t } from "@/lib/i18n"

export const STEPS: [StepName, string][] = [["sources", $t`Find sources`], ["script", $t`Write script`], ["voice", $t`Record voice`], ["visuals", $t`Build visuals`], ["check", $t`Self-check`], ["export", $t`Export MP4`]]
// Video from a recording: the server has two steps, listening and fixing text, and the screen shows one line
const RECORDED_STEPS: [StepName, string][] = [["script", $t`Transcribe and correct`], ["voice", $t`Cut and clean audio`], ...STEPS.slice(3)]
const CUT_STEPS: [StepName, string][] = [["sources", $t`Find and download the part`], ["script", $t`Listen and pick lines`], ["voice", $t`Cut and join`], ["visuals", $t`Add titles and captions`], ...STEPS.slice(4)]
const BEAT_STEPS: [StepName, string][] = [["sources", $t`Download footage`], ["script", $t`Pick shots and voices`], ["voice", $t`Cut to the beat`], ["visuals", $t`Add captions and credits`], ...STEPS.slice(4)]
const TOOL_NAMES: Record<string, string> = { find_sources_tool: $t`Find sources`, download_segment: $t`Find and download the part`, pick_sentences: $t`Listen and pick lines`, cut_and_join: $t`Cut and join`, download_footage: $t`Download footage`, pick_shots: $t`Pick shots and voices`, cut_to_beat: $t`Cut to the beat`, place_text: $t`Add titles and captions`, write_script: $t`Write script`, use_given_script: $t`Use your script`, record_voice_tool: $t`Record voice`, no_voice: $t`Set timing and music`, draw_visuals: $t`Build visuals`, self_check: $t`Self-check`, export_mp4: $t`Export MP4` }
/** Whichever action the agent picks is the one shown. Action names match exactly what they do for this video. */
export const stepList = (p: Video): [StepName, string][] => p.chosen_tools?.length && !p.recorded ? p.chosen_tools.map(([t, k]) => [k, t === "place_text" && p.is_beat ? $t`Add captions and credits` : TOOL_NAMES[t] ?? t]) : p.is_beat ? BEAT_STEPS : p.is_cut ? CUT_STEPS : p.recorded ? RECORDED_STEPS : STEPS.filter(([k]) => k !== "sources" || !p.skip_sources).map(([k, t]) => [k, k === "voice" && p.silent ? $t`Set timing and music` : k === "script" && p.given_script ? $t`Use your script` : t])
export const stepOf = (p: Video, k: StepName): Step => {
  const b = p.steps[k], n = p.recorded && k === "script" ? p.steps.transcribe : null
  return n ? { jobs: b.jobs, st: b.st || (n.st !== "done" ? n.st : p.running ? "running" : "stopped"), started: n.started, ended: b.ended || n.ended } : b
}

const SourceTag = ({ p }: { p: Video }) => (
  <div className="rows">{p.sources?.map((x) => (
    <div key={x.url}><a href={/^https?:/.test(x.url) ? x.url : "#"} target="_blank" rel="noreferrer noopener">{x.title}</a><span>{domain(x.url)}</span></div>
  ))}</div>
)
const Saved = ({ L }: { L: string[] }) => <ul className="warnl">{L.map((s, i) => <li key={i}>{s}</li>)}</ul>

/** A package for people who want to finish the edit in other software. If the edit changes, the old package is no longer correct, so please regenerate it. */
export function KeepUsing({ p }: { p: Video }) {
  const g = p.package, running = g?.st === "running", done = g?.st === "done" && g.version === (p.version ?? 0)
  return (
    <div className="file package"><Icon n="open" />
      <div><b>{done ? g.folder : $t`Keep editing in another app`}</b><small role="status">{running ? serverText(g.jobs) : done ? $t`${g.scenes} separate clips, voice, music, ${g.captions ? $t`subtitles, ` : ""}timeline, ${decimal(g.mb!)} MB` : g?.st === "failed" ? serverText(g.jobs) : "Premiere, DaVinci Resolve, CapCut"}</small></div>
      <button type="button" className="sub sm" disabled={running || (!done && p.running)} onClick={() => work(done ? "open_package" : "package")}>{running ? $t`Creating` : done ? $t`Open folder` : g?.st === "failed" ? $t`Try again` : $t`Create`}</button>
    </div>
  )
}

const hasSources = (p: Video) => !!p.sources?.length && p.script.length > 0
function NarrationAction({ p }: { p: Video }) {
  const installed = useStore((s) => s.settings?.checks.find((item) => item.id === "vietnamese")?.installed)
  if (p.running || p.waiting || p.request || p.review || p.by_hand || p.voice_swapped || p.is_cut || p.is_beat || p.language === "en" || p.steps.script.st !== "done") return null
  if (p.silent && installed === false) return <button type="button" className="sub sm" onClick={() => go("settings/voice/vi")}>{$t`Set up Vietnamese voice`}</button>
  return <button type="button" className="sub sm" onClick={() => void work("narration", { id: p.silent ? "free" : "off" })}>{p.silent ? $t`Enable free Vietnamese narration` : $t`Turn off narration`}</button>
}

function than(p: Video, k: StepName): ReactNode {
  if (k === "sources") return <SourceTag p={p} />
  if (k === "script") return <>{!!p.doubts?.length && <Saved L={p.doubts.map((x) => `“${x.sentence}”: ${x.reason.replace(/\s*\[\d+\](?:\s*[-–,]?\s*\[\d+\])*/g, "")}`)} />}{hasSources(p) && <SourceList p={p} />}</>
  if (k === "voice") return p.recorded ? <p className="dim">{$t`From ${mmss(p.source_duration ?? 0)} down to ${mmss(p.duration)}. It is still your own voice.`}</p>
    : p.recheck?.length ? <Saved L={p.recheck.map((i) => $t`Listen again to line ${i + 1}: “${p.sentences?.[i]?.text ?? ""}”`)} /> : <><p className="dim">{p.silent ? $t`No narration, only text and music.` : $t`Listened back. Every line is clear.`}</p><NarrationAction p={p} /></>
  if (k === "check") return p.remaining_issues?.length ? <Saved L={p.remaining_issues.map(serverText)} /> : <p className="dim">{$t`No stray numbers, cut-off text, covered text or empty gaps.`}</p>
  if (k === "export" && p.mp4) return <>
    {!!p.mp4.warnings?.length && <Saved L={p.mp4.warnings.map((s) => $t`Picture: ` + s)} />}
  </>
  return null
}

// ---- each agent call is one line: the action's icon, its result in one sentence, and the thing it made
const PICTURES: Record<StepName, Parameters<typeof Icon>[0]["n"]> = { sources: "find", transcribe: "mic", script: "but", voice: "mic", visuals: "picture", check: "inspect", export: "shortcut" }

/** The real audio waveform of the reading, scaled down. */
function MiniWave({ u }: { u: string }) {
  const [D, patch] = useState<number[] | null>(null)
  useEffect(() => { let leftover = true; waveform(u).then((s) => { if (!leftover) return; const n = 28, k = s.D.length / n; patch(Array.from({ length: n }, (_, i) => Math.max(...s.D.slice((i * k) | 0, Math.max(((i + 1) * k) | 0, ((i * k) | 0) + 1))))) }, () => {}); return () => { leftover = false } }, [u])
  return <span className="tcWave_" aria-hidden="true">{D?.map((v, i) => <i key={i} style={{ height: `${Math.max(12, v * 100)}%` }} />)}</span>
}
const SceneStrip = ({ p }: { p: Video }) => {
  const C = p.scenes ?? [], n = Math.min(5, C.length), L = Array.from({ length: n }, (_, i) => C[Math.round((i * (C.length - 1)) / Math.max(1, n - 1))])
  return <span className="tcScenes_" style={aspectStyle(p)} aria-hidden="true">{L.map((c, i) => <img key={i} src={`/p/${p.id}/shots/${c.picture}?${p.version}`} alt="" loading="lazy" />)}</span>
}

/** The result of that action in one sentence. */
function outcome(p: Video, k: StepName): string {
  if (k === "sources") { const L = p.sources ?? []; return L.length ? $t`${L.length} page(s)` + ": " + [...new Set(L.map((n) => domain(n.url)))].slice(0, 3).join(", ") : "" }
  if (k === "script") return p.script[0] ? `“${p.script[0]}”` : ""
  if (k === "voice") return p.duration ? (p.sentences?.length ? $t`${mmss(p.duration)}, ${p.sentences.length} line(s)` : mmss(p.duration)) : ""
  if (k === "visuals") return p.scenes?.length ? $t`${p.scenes.length} scene(s)` : ""
  if (k === "check") return p.remaining_issues?.length ? $t`${p.remaining_issues.length} thing(s) to look at` : $t`No problems found`
  if (k === "export" && p.mp4) return `${hasText(p)}, ${decimal(p.mp4.mb)} MB`
  return ""
}
const objects = (p: Video, k: StepName) =>
  k === "visuals" && p.scenes?.length ? <SceneStrip p={p} /> : k === "voice" && p.duration ? <MiniWave u={`/p/${p.id}/listen.m4a?${p.duration}`} /> : null

/** Each small step inside a single call, and how long each took. */
const Log = ({ V, ended }: { V: Step["jobs"]; ended?: number }) => (
  <ol className="tcLog_">{V.map((v, i) => <li key={v[1] + v[0]}><span>{serverText(v[0])}</span>{(V[i + 1] || ended) && <time>{clock((V[i + 1]?.[1] ?? ended!) - v[1])}</time>}</li>)}</ol>
)

function OneJob({ p, k, name, story, ref }: { p: Video; k: StepName; name: string; story: ReactNode; ref?: Ref<HTMLElement> }) {
  const open_ = useStore((s) => s.open.has(k)), b = stepOf(p, k), hd = useRef<HTMLLIElement>(null), oldState = useRef(b.st)
  const running = b.st === "running", done = b.st === "done", V = b.jobs ?? [], now = V.at(-1)
  useLayoutEffect(() => { // as soon as it finishes, the tick draws itself and the result appears, once
    if (done && oldState.current === "running") { drawTick(hd.current?.querySelector(".tcDone_"), { delay: 40 }); appear(hd.current?.querySelector(".tcThing_") ?? null) }
    oldState.current = b.st
  }, [b.st])
  const object = done ? objects(p, k) : null, open = !running && open_, T = open ? than(p, k) : null, old = useRef<ReactNode>(null)
  const bar = <>{object && <div className="tcThing_">{object}</div>}{T}{V.length > 1 && <Log V={V} ended={b.ended} />}</>
  if (open) old.current = bar
  const needsReview = done && k === "check" && !!p.remaining_issues?.length
  const captions = running ? (now ? serverText(now[0]) : "") : b.st === "stopped" ? $t`Stopped partway` : outcome(p, k)
  return (
    <li className="tc_" data-st={b.st} data-open={open || undefined} ref={(e) => { hd.current = e; if (typeof ref === "function") ref(e); else if (ref) ref.current = e }}>
      <button type="button" className="tcHead_" data-k={k} aria-expanded={open} disabled={running} onClick={() => toggleOpen(k)}>
        <span className="tcO_">{running ? <ThinkingGlyph id={`${p.id} ${k} ${b.started}`} /> : <Icon n={PICTURES[k]} />}{done && !needsReview && <i className="tcDoneMark_"><Icon n="tick" c="tcDone_" /></i>}{needsReview && <i className="cd tcDot_" />}</span>
        <span className="tcText_"><b>{running ? <Shimmer text={name} /> : name}</b>{captions && <small key={running ? now?.[1] : "x"}>{captions}</small>}</span>
        <span className="tcTime_">{running ? <ElapsedTime started={b.started} /> : b.started && b.ended && b.ended - b.started >= 1 ? clock(b.ended - b.started) : ""}</span>
        <Icon n="textV" c="tcOpen_" />
      </button>
      {b.st === "stopped" && !p.error && <ReportButton id={p.id} />}
      <Gap open={open}><div className="tcBody_">{open ? bar : old.current}</div></Gap>
      {story}
    </li>
  )
}
/** One call to an external tool: the service, the tool, and what was sent. Open it to see the start of the result. */
function ExternalCall({ c, ref }: { c: ToolCall; ref?: Ref<HTMLLIElement> }) {
  const k = "mcp" + c.started, open = useStore((s) => s.open.has(k)), running = c.st === "running"
  return (
    <li className="tc_" data-st={c.st === "failed" ? "stopped" : c.st} data-open={open || undefined} ref={ref}>
      <button type="button" className="tcHead_" aria-expanded={open} disabled={running || !c.result} onClick={() => toggleOpen(k)}>
        <span className="tcO_">{running ? <ThinkingGlyph id={k} /> : <Icon n="forbidden" />}{c.st === "done" && <i className="tcDoneMark_"><Icon n="tick" c="tcDone_" /></i>}{c.st === "failed" && <i className="cd tcDot_" />}</span>
        <span className="tcText_"><b>{c.server} <span className="tcAgent_">{c.name}</span></b>{c.input && <small>{c.input}</small>}</span>
        <span className="tcTime_">{running ? <ElapsedTime started={c.started} /> : c.ended && c.ended - c.started >= 1 ? clock(c.ended - c.started) : ""}</span>
        <Icon n="textV" c="tcOpen_" />
      </button>
      <Gap open={open}><div className="tcBody_"><p className="dim">{c.result}</p></div></Gap>
    </li>
  )
}
/** Shows only the actions the agent called, in the order they were called. Actions that aren't needed get no line. story: the text the agent is writing, placed under the running action. */
export function StepList({ p, joinText }: { p: Video; joinText: ReactNode }) {
  const o = p.editing || !p.current ? null : p.current === "transcribe" ? "script" : p.current
  const L = stepList(p).map(([k, name]) => ({ k, name, b: stepOf(p, k) })).filter((x) => x.b.st).map((x) => ({ ...x, k_: x.k as string, started: x.b.started ?? 0, c: null as ToolCall | null }))
  const M = [...L, ...(p.tools ?? []).map((c) => ({ k: "sources" as StepName, name: "", b: null, k_: "mcp" + c.started, started: c.started, c }))].sort((a, b) => a.started - b.started)
  const ds = <ol className="tcs_" aria-label={$t`What the agent did`}><List ds={M} lock={(x) => x.k_}>{({ k, name, c }) => c ? <ExternalCall c={c} /> : <OneJob p={p} k={k} name={name} story={k === o ? joinText : null} />}</List></ol>
  // when all are done they collapse into one line, so the conversation keeps only the speech and the results
  const compact = !p.running && !p.waiting && !p.error && M.length > 1 && M.every((x) => x.c || x.b?.st === "done"), open = useStore((s) => s.open.has("merged"))
  if (!compact) return ds
  const total = M.reduce((n, x) => { const b = x.c ?? x.b!; return n + (b.started && b.ended ? Math.max(0, b.ended - b.started) : 0) }, 0), view = p.remaining_issues?.length
  return <div className="foldedSteps_" data-open={open || undefined}>
    <button type="button" aria-expanded={open} onClick={() => toggleOpen("merged")}><Icon n="tick" /><span>{total >= 1 ? $t`Worked for ${clock(total)}` : $t`Done|step`}</span><small>{$t`${M.length} step(s)`}{view ? " · " + $t`${view} thing(s) to look at` : ""}</small><Icon n="textV" c="tcOpen_" /></button>
    <Gap open={open}>{ds}</Gap>
  </div>
}
