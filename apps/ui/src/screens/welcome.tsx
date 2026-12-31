// First time opening the app: one choice per screen. The stage on the right is the first video being put together: each choice lands on its own track.
import { useEffect, useLayoutEffect, useRef, useState, type ComponentProps, type ReactNode } from "react"
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { C, animate, still, N } from "@/lib/motion"
import { call, carry, loadTemplates, useStore, goHome } from "@/lib/store"
import { chooseVoice, englishOnly, useSample, useVoices } from "@/lib/voices"
import type { Template } from "@/lib/types"
import { $t, LANG } from "@/lib/i18n"
import { TemplatePicture } from "@/parts/template-picture"
import { Effect } from "@/parts/effect"
import { Icon } from "@/parts/icon"
import { Logo } from "@/parts/logo"
import { VoiceBars, VoiceCard } from "@/parts/voice-gallery"
import { AgentList, ItemList, hasEnglishVoice, stillMissing, KeyInput, useMachineCheck } from "@/parts/setup"
import { changeLang, LANGUAGES } from "./settings"
import { EXAMPLES } from "./start"

const LOOKS = ["myth-buster", "paper-cut", "case-file", "chalkboard", "three-ideas", "one-line"], SCENE = 2600

/** The typed idea, one letter at a time. */
function Typed({ text }: { text: string }) {
  const [n, setN] = useState(() => (still() ? text.length : 0))
  useEffect(() => {
    if (still()) return setN(text.length)
    setN(0)
    const h = setInterval(() => setN((x) => { if (x >= text.length) clearInterval(h); return x + 1 }), 34)
    return () => clearInterval(h)
  }, [text])
  return <span aria-label={text} role="img">{text.slice(0, n)}<i className={n < text.length ? "caret" : "caret rest"} /></span>
}

function Track({ name, icon, filled, children }: { name: string; icon: ComponentProps<typeof Icon>["n"]; filled: boolean; children: ReactNode }) {
  const r = useRef<HTMLDivElement>(null), before = useRef(filled)
  useLayoutEffect(() => { if (filled && !before.current) animate(r.current, [{ clipPath: "inset(0 100% 0 0 round 8px)" }, { clipPath: "inset(0 0 0 0 round 8px)" }], { duration: N.go, easing: C.glide }); before.current = filled }, [filled])
  return <div className="track"><span><Icon n={icon} />{name}</span><div className={filled ? "clip" : "clip empty"} ref={r}>{filled && children}</div></div>
}

function Stage({ look, looks, agent, voice, part, idea }: { look?: Template; looks: Template[]; agent?: { id: string; name: string }; voice?: { id: string; name: string }; part: number; idea: string }) {
  const [turn, setTurn] = useState(0), shown = look ?? looks[Math.floor(turn / 3) % Math.max(1, looks.length)], scene = turn % 3
  useEffect(() => { setTurn(0) }, [look?.slug])
  useEffect(() => { const h = setInterval(() => { if (!document.hidden) setTurn((x) => x + 1) }, SCENE); return () => clearInterval(h) }, [look?.slug])
  return (
    <aside className="stage" aria-hidden="true">
      <div className="stage-frame">{shown && [0, 1, 2].map((i) => <span key={shown.slug + i} data-on={i === scene || undefined}><TemplatePicture m={shown} i={i} /></span>)}</div>
      <div className="stage-tracks">
        <Track name={$t`Idea`} icon="but" filled><Typed text={idea} /></Track>
        <Track name={$t`Style`} icon="picture" filled={!!look}>{look && [0, 1, 2].map((i) => <span key={look.slug + i} className="cell" data-on={i === scene || undefined}><TemplatePicture m={look} i={i} /></span>)}</Track>
        <Track name="Agent" icon="chat" filled={!!agent}>{agent && <span className="who"><Effect n={agent.id} />{$t`${agent.name} writes and draws it`}</span>}</Track>
        <Track name={$t`Voice|short`} icon="mic" filled={!!voice}>{voice && <><VoiceBars id={voice.id} count={44} part={part} /><em>{voice.name}</em></>}</Track>
        <s key={turn - scene} style={{ animationDuration: `${SCENE * 3}ms` }} />
      </div>
    </aside>
  )
}

export function WelcomeScreen() {
  const check = useMachineCheck(), { c, version: busy, probe, install, runInstall } = check, all = useStore((s) => s.templates), [step, setStep] = useState(0), [slug, setSlug] = useState<string | null>(null), [idea, setIdea] = useState(EXAMPLES[0]!), [own, setOwn] = useState(""), [counted, setCounted] = useState<boolean | null>(null)
  const { voices } = useVoices(), sample = useSample(), body = useRef<HTMLDivElement>(null), from = useRef(0), title = useRef<HTMLHeadingElement>(null)
  useEffect(() => { void loadTemplates() }, [])
  const looks = LOOKS.map((k) => all.find((m) => m.slug === k && !m.own)).filter((m): m is Template => !!m), look = looks.find((m) => m.slug === slug)
  const agent = c?.agents.find((a) => a.id === c.agent && a.signed_in && !a.unchecked), missing = c ? stillMissing(c) : [], ready = !!c && hasEnglishVoice(c), voice = ready ? voices?.find((v) => v.id === c.english_voice && !v.other) : undefined
  const free = englishOnly(voices ?? []).filter((v) => v.machine), offered = [...(voice && !voice.machine ? [voice] : []), ...free].slice(0, 6)
  const move = (to: number) => { sample.stop(); from.current = step; setStep(to) }
  useLayoutEffect(() => {
    const d = step > from.current ? 1 : -1
    if (step !== from.current) { [...(body.current?.children ?? [])].forEach((e, i) => animate(e, [{ opacity: 0, transform: `translateX(${22 * d}px)` }, {}], { duration: N.glide, delay: 35 * i, easing: C.glide })); title.current?.focus({ preventScroll: true }) }
  }, [step])
  const leave = (text = "") => { sample.stop(); carry.idea = text ? (look ? `#${look.name} ` : "") + text : ""; void call("welcome", {}).catch(() => {}); goHome() }
  const heading = (t: string, about: string) => <><h1 ref={title} tabIndex={-1}>{t}</h1><p className="lead">{about}</p></>
  const next = (label: string, ok = true, other?: ReactNode) => <footer><button type="button" className="primary" disabled={!ok} onClick={() => move(step + 1)}>{label}</button>{other}</footer>
  const later = <button type="button" className="gh" onClick={() => move(step + 1)}>{$t`Later`}</button>, wait = <p className="dim" role="status">{$t`Checking this computer`}</p>
  const text = own.trim() || idea
  const names = [$t`Welcome`, $t`Style`, "Agent", $t`Voice|short`, $t`Your first video`]
  return (
    <div className="welcome" data-step={step}>
      <div className="welcome-main">
        <header data-tauri-drag-region><Logo /><button type="button" className="gh sm" onClick={() => leave()}>{$t`Skip setup`}</button></header>
        <nav aria-label={$t`Steps`}>{names.map((n, i) => <button type="button" key={n} aria-label={n} aria-current={i === step ? "step" : undefined} data-done={i < step || undefined} onClick={() => move(i)}><i /></button>)}</nav>
        <div className="welcome-body" ref={body} key={step}>
          {step === 0 ? <>
            {heading($t`Type a sentence. Get a finished video.`, $t`The agent finds sources, writes, records and draws every scene. You make changes by chatting.`)}
            {next($t`Make your first video`)}
            <div className="welcome-lang"><SegmentedControl size="sm" aria-label={$t`Language`} options={LANGUAGES} value={LANG} onValueChange={changeLang} /></div>
            {c && <label className="welcome-count"><input type="checkbox" checked={counted ?? c.count_use !== false} onChange={(e) => { setCounted(e.target.checked); void call("settings", { count_use: e.target.checked }).catch(() => setCounted(null)) }} /><span>{$t`Let the developer count how many people use TakeWorks`}<small>{$t`Once an hour while you use it: app version, Mac or PC, time and city. Never your name or videos.`}</small></span></label>}
          </> : step === 1 ? <>
            {heading($t`Pick a look you like`, $t`This is for your first video. The app has many more, and you can make your own.`)}
            <div className="look-grid" role="group" aria-label={$t`Look`}>{looks.map((m) => <button type="button" key={m.slug} aria-pressed={m.slug === slug} onClick={() => setSlug(m.slug === slug ? null : m.slug)}><span><TemplatePicture m={m} i={1} /></span><b>{m.name}</b></button>)}</div>
            {next($t`Continue`, !!look, <button type="button" className="gh" onClick={() => { setSlug(null); move(2) }}>{$t`Let the agent choose`}</button>)}
          </> : step === 2 ? <>
            {heading($t`Who makes your videos?`, $t`Use the AI subscription you already have, or pay as you go with an API key.`)}
            {c ? <AgentList c={c} compact /> : wait}
            {next($t`Continue`, !!agent, !agent && <><button type="button" className="gh" disabled={busy} onClick={probe}>{busy ? $t`Checking` : $t`Check again`}</button>{later}</>)}
          </> : step === 3 ? <>
            {heading($t`Choose your narrator`, $t`Free voices run right on this computer and download once.`)}
            {!c ? wait : ready ? <ul className="voice-grid">{offered.map((v) => <VoiceCard key={v.id} v={v} chosen={v.id === c.english_voice} playing={sample.playing === v.id} part={sample.part} play={() => sample.toggle(v)} choose={() => void chooseVoice(v.id)} />)}</ul>
              : <><div className="settingsBlock_"><ItemList ds={c.checks.filter((m) => m.id === "english")} install={install} work={runInstall} /></div><p className="or">{$t`Or use your ElevenLabs key`}</p><KeyInput /></>}
            {c && c.checks.some((m) => m.id === "vietnamese" && !m.installed) && <><p className="or">{$t`Making videos in Vietnamese? Add this voice too. It is optional`}</p><div className="settingsBlock_"><ItemList ds={c.checks.filter((m) => m.id === "vietnamese")} install={install} work={runInstall} /></div></>}
            {next($t`Continue`, !!voice, !voice && later)}
          </> : <>
            {heading($t`What is your first video about?`, $t`Nothing runs until you press Start on the next screen.`)}
            <div className="ideas" role="group" aria-label={$t`Idea`}>{EXAMPLES.map((x) => <button type="button" key={x} aria-pressed={!own.trim() && x === idea} onClick={() => { setOwn(""); setIdea(x) }}>{x}</button>)}
              <input value={own} maxLength={200} onChange={(e) => setOwn(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter" && !e.nativeEvent.isComposing) leave(text) }} placeholder={$t`Or write your own idea`} aria-label={$t`Or write your own idea`} /></div>
            {!c ? wait : missing.length > 0 && <div className="needs"><b>{$t`This computer needs ${missing.length} free tool(s) before it can make a video`}</b><div className="settingsBlock_"><ItemList ds={missing} install={install} work={runInstall} /></div></div>}
            <footer><button type="button" className="primary" onClick={() => leave(text)}>{$t`Use this idea`}</button><button type="button" className="gh" onClick={() => leave()}>{$t`Later`}</button>{missing.length > 0 && <button type="button" className="gh" disabled={busy} onClick={probe}>{busy ? $t`Checking` : $t`Check again`}</button>}</footer>
          </>}
        </div>
      </div>
      <Stage look={look} looks={looks} agent={step > 1 ? agent : undefined} voice={step > 2 ? voices?.find((v) => v.id === sample.playing) ?? voice : undefined} part={sample.playing ? sample.part : 0} idea={step === 4 ? text : EXAMPLES[0]!} />
    </div>
  )
}
