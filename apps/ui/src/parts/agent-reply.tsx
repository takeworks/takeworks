// The agent's words in the conversation: the reply frame, the tasks in progress, and questions with ready-made choices
import { useEffect, useMemo, useRef, useState, type ReactNode, type Ref } from "react"
import { Button } from "@/components/ui/knowns/button"
import { ClarifyChoice } from "@/components/ui/knowns/clarify-choice/clarify-choice"
import { formatDuration, ThinkingState, type ThinkingStep } from "@/components/ui/knowns/thinking-state/thinking-state"
import { messageText, serverText } from "@/lib/format"
import { notify, work, elapsed } from "@/lib/store"
import type { Message, JobTime } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon } from "./icon"
import { Effect } from "./effect"
import { ThinkingGlyph, thinkingWords } from "./thinking-glyph"
import { CellButton } from "./cell-button"

const NAMES: Record<string, string> = { codex: "Codex", claude: "Claude Code", agy: "Antigravity", grok: "Grok Build", cursor: "Cursor", byok: "BYOK", api: "OpenRouter" }

/** The tasks the agent does. While running, it stays open and keeps only the few most recent tasks; when done, it folds into one line. */
export function JobList({ started, ended, jobs, name }: { started?: number; ended?: number; jobs: JobTime[]; name?: string }) {
  const current = ended === undefined, mark = useMemo(() => (current && started ? Date.now() - elapsed(started) * 1000 : started ? started * 1000 : undefined), [started, current])
  const V: ThinkingStep[] = jobs.map(([t, a], i) => ({ id: `${i}-${a}`, kind: "step", title: serverText(t), mark: current && i === jobs.length - 1 ? <ThinkingGlyph id={`job ${started} ${i}`} size={13} /> : <Icon n="tick" />, ...(!current && { startedAt: a * 1000, endedAt: (jobs[i + 1]?.[1] ?? ended!) * 1000 }) }))
  return <ThinkingState key={current ? "d" : "x"} variant="compact" className="stepTrail_" steps={current ? V.slice(-5) : V} status={current ? "thinking" : "done"} startedAt={mark} endedAt={ended && ended * 1000} defaultOpen={current}
    label={name || thinkingWords(`job ${started}`)} endedLabel={(_, s) => $t`Worked for ${formatDuration(s ?? 0)}`} summaryLabel={(n) => $t`${n} step(s)`} leading={current ? <ThinkingGlyph id={`job ${started}`} /> : <Icon n="tick" />} />
}

const richText = (s: string): ReactNode[] => s.split(/(\*\*.+?\*\*|`[^`\n]+`)/g).map((x, i) => (i % 2 ? x[0] === "`" ? <code key={i}>{x.slice(1, -1)}</code> : <b key={i}>{x.slice(2, -2)}</b> : x))
/** The agent's text as paragraphs and lists. */
export function RichText({ s }: { s: string }) {
  const K: { type: "p" | "ul" | "ol"; d: string[] }[] = []
  let fresh = true
  for (const l of s.split("\n")) {
    if (!l.trim()) { fresh = true; continue }
    const m = /^\s*(?:([-*•])|\d+[.)])\s+(.*)$/.exec(l), type = m ? (m[1] ? "ul" : "ol") : "p", last = K.at(-1)
    if (last?.type === type && (type !== "p" || !fresh)) last.d.push(m ? m[2] : l); else K.push({ type, d: [m ? m[2] : l.replace(/^#+\s+/, "")] })
    fresh = false
  }
  return <>{K.map((k, i) => k.type === "p" ? <p key={i}>{richText(k.d.join("\n"))}</p> : <k.type key={i}>{k.d.map((x, j) => <li key={j}>{richText(x)}</li>)}</k.type>)}</>
}

/** A long sentence shows only its opening part. Returns the cut position, -1 means no cut. */
function foldPoint(s: string) {
  if (s.length < 300) return -1
  const i = s.indexOf("\n\n")
  if (i >= 60 && i <= 300) return i
  const m = [...s.slice(0, 300).matchAll(/[.!?](?=\s)/g)].at(-1)
  return m && m.index > 50 ? m.index + 1 : -1
}
/** Shared frame: who is speaking, what it just did, then the content. head: only the first message in a turn gets a name. */
function Frame({ m, head, copy, children, ref }: { m: Message; head: boolean; copy?: string; children: ReactNode; ref?: Ref<HTMLElement> }) {
  const [openProject, setProject] = useState(false)
  const runCopy = async () => { try { await navigator.clipboard.writeText(copy!); setProject(true); setTimeout(() => setProject(false), 1600) } catch { notify($t`Could not copy. Select the text and copy it by hand`) } }
  return (
    <article className="tl_" ref={ref} aria-label={$t`Agent reply`}>
      {head && <header>{m.agent && <Effect n={m.agent} />}<b>{NAMES[m.agent ?? ""] ?? "Agent"}</b></header>}
      {m.work && <JobList {...m.work} />}
      <div className="tlc_">{children}</div>
      {copy && <CellButton music={openProject ? $t`Copied` : $t`Copy reply`} size="xs" className="copyReply_" icon={<Icon n={openProject ? "tick" : "copy"} />} onClick={runCopy} />}
    </article>
  )
}
/** What could come next, to click instead of typing. A click sends it as the user's own message. */
function Suggestions({ L }: { L: NonNullable<Message["choices"]> }) {
  const [sent, setSent] = useState(false)
  const send = async (text: string) => { setSent(true); if (!(await work("message", { text, notes: [], pictures: [] }))) setSent(false) }
  return <div className="next_" role="group" aria-label={$t`Suggestions`}>{L.map((c) => <button type="button" key={c.name} disabled={sent} onClick={() => send(c.name)}><b>{c.name}</b>{c.captions && <small>{c.captions}</small>}</button>)}</div>
}
/** next: this is the last word and nobody is at work, so its suggestions can be clicked. */
export function Reply({ m, head, next, ref }: { m: Message; head: boolean; next?: boolean; ref?: Ref<HTMLElement> }) {
  const s = messageText(m), i = foldPoint(s), [open, setOpen] = useState(false)
  return <Frame m={m} head={head} copy={s} ref={ref}>
    <RichText s={i < 0 || open ? s : s.slice(0, i)} />
    {i >= 0 && <Button variant="quiet" size="xs" aria-expanded={open} onClick={() => setOpen(!open)} className="showMore_">{open ? $t`Collapse` : $t`Show more`}</Button>}
    {next && !!m.choices?.length && <Suggestions L={m.choices} />}
  </Frame>
}

/** The agent stops to ask. dang: waiting for an answer. tra: the message the user sent right after, if any. */
export function Question({ m, head, current, answered, ref }: { m: Message; head: boolean; current: boolean; answered?: string; ref?: Ref<HTMLElement> }) {
  const L = (m.choices ?? []).map((c, i) => ({ id: String(i), label: c.name, detail: c.captions || undefined })), o = useRef<HTMLDivElement>(null)
  const [justDone, setJust] = useState<string | null>(null), alreadyPicked = justDone ?? L.find((x) => x.label === answered)?.id ?? null, waiting = current && justDone === null
  // when nothing is being typed, move the cursor into the choices, and pressing a number answers right away
  useEffect(() => { if (current && document.activeElement === document.body) o.current?.querySelector<HTMLElement>("[role=radio]")?.focus({ preventScroll: true }) }, [current])
  const ownChoice = async () => { setJust(""); if (!(await work("approve"))) setJust(null) }
  return (
    <Frame m={m} head={head} ref={ref}>
      <div className="replyBox_" ref={o} data-dragging={waiting || undefined}>
        {L.length > 0 && (waiting || alreadyPicked !== null && alreadyPicked !== "")
          ? <ClarifyChoice question={messageText(m)} options={L} value={alreadyPicked || null} columns={2} pickedLabel={(x) => $t`You picked: ${x.label}`} onChoose={async (i, x) => { setJust(i); if (!(await work("message", { text: x.label, notes: [], pictures: [] }))) setJust(null) }} />
          : <p>{messageText(m)}</p>}
        {waiting ? <footer><small>{L.length ? $t`Or type your own answer below.` : $t`Type your answer below.`}</small><Button variant="secondary" size="sm" onClick={ownChoice}>{$t`Let the agent decide`}</Button></footer>
          : (alreadyPicked === null || alreadyPicked === "") && <small>{answered === undefined ? $t`The agent decided` : $t`You answered below`}</small>}
      </div>
    </Frame>
  )
}
