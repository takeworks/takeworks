// Parts shared between Settings and the welcome screen: agent, voice key, tools on the machine
import { useEffect, useState, type FormEvent, type ReactNode } from "react"
import { serverText } from "@/lib/format"
import { aspectName, limitsOf, remaining, useQuota } from "@/lib/quota"
import { notify, patch, call, send, loadSettings, useStore } from "@/lib/store"
import type { Settings, Installing, MachineItem } from "@/lib/types"
import { PRESETS, saveModel, EFFORT_NAMES, findModel, useModel, type Agent } from "@/lib/model"
import { $t, decimals } from "@/lib/i18n"
import { CompatibleKey } from "./compatible-key"
import { AgentSetup } from "./agent-setup"
import { Icon } from "./icon"
import { Pick } from "./pick"
import { PlanTick } from "./plan-tick"
import { Effect } from "./effect"

/** One row: name on the left, controls on the right. children is the part that opens below. */
export function SettingRow({ name, captions, head, hand, children }: { name: ReactNode; captions?: ReactNode; head?: ReactNode; hand?: ReactNode; children?: ReactNode }) {
  return <div className="hg_">{head}<div className="rowText_"><b>{name}</b>{captions && <small>{captions}</small>}</div>{hand && <div className="rowActions_">{hand}</div>}{children && <div className="rowBelow_">{children}</div>}</div>
}

/** Command line to copy into Terminal: items installed machine-wide are run by the user themselves. */
export function Command({ s, label }: { s: string; label?: string }) {
  const [openProject, setProject] = useState(false)
  const copy = async () => { try { await navigator.clipboard.writeText(s); setProject(true); setTimeout(() => setProject(false), 1600) } catch { notify($t`Could not copy. Select the text and copy it by hand`) } }
  return <div className="command"><small>{label ?? $t`Run in Terminal`}</small><div><code>{s}</code><button type="button" className="sub sm" onClick={copy} aria-label={label ? $t`Copy ${label}` : $t`Copy command ${s}`}>{openProject ? $t`Copied` : $t`Copy`}</button></div></div>
}
const Head = ({ installed }: { installed: boolean }) => <span className={`readyMark${installed ? "" : " missingMark"}`} role="img" aria-label={installed ? $t`Ready|installed` : $t`Missing`}><Icon n={installed ? "tick" : "x"} /></span>
const lift = (b: number) => (b >= 995e6 ? decimals(b / 1e9) + " GB" : Math.round(b / 1e6) + " MB")

/** Check the machine on open, and check again when the user has just installed something in Terminal and come back. */
export function useMachineCheck() {
  const c = useStore((s) => s.settings), [busy, setBusy] = useState(false), [install, setInstall] = useState<Installing>({}), installing = Object.values(install).some((t) => t.st === "running")
  const probe = async () => { setBusy(true); await loadSettings(); setBusy(false) }
  useEffect(() => { void probe(); send<Installing>("setup").then(setInstall, () => {}) }, [])
  useEffect(() => { const f = () => { if (!document.hidden) void loadSettings() }; document.addEventListener("visibilitychange", f); addEventListener("focus", f); return () => { document.removeEventListener("visibilitychange", f); removeEventListener("focus", f) } }, [])
  // ask for progress every second, only while installing
  useEffect(() => {
    if (!installing) return
    const h = setInterval(() => send<Installing>("setup").then((x) => { setInstall(x); if (Object.keys(x).some((k) => install[k]?.st === "running" && x[k].st !== "running")) void loadSettings() }, () => {}), 1000)
    return () => clearInterval(h)
  }, [installing, install])
  return { c, version: busy, probe, install, runInstall: (item: string, stop = false) => void call<Installing>("setup", { item, stop }).then(setInstall, () => {}) }
}
export const hasEnglishVoice = (c: Settings) => c.has_key || !!c.checks.find((m) => m.id === "english")?.installed
export const stillMissing = (c: Settings) => c.checks.filter((m) => !m.installed && m.needs === "video")

interface ApiKey { installed: boolean; last4: string | null; budget: { left: number | null; used: number | null } | null }

/** OpenRouter key and the spending cap. The key goes straight into the Keychain, and the interface only sees the last four characters. */
function OwnKey({ c }: { c: Settings }) {
  const [k, setK] = useState<ApiKey | null>(null), [v, setV] = useState(""), [open, setOpen] = useState(false), [script, setError] = useState(""), [busy, setBusy] = useState(false), [cap, setCap] = useState(String(c.cap ?? 3))
  useEffect(() => { send<ApiKey>("api-key").then(setK, () => {}) }, [])
  const post = async (d: object, done: string) => {
    if (busy) return
    setBusy(true); setError("")
    try { setK(await send<ApiKey>("api-key", d)); setV(""); setOpen(false); notify(done); await loadSettings() } catch (e) { setError((e as Error).message) }
    setBusy(false)
  }
  const saveCap = async () => { const n = Number(cap.replace(",", ".")); if (n === c.cap) return; try { patch({ settings: await send<Settings>("settings", { cap: n || -1 }) }) } catch (e) { notify((e as Error).message); setCap(String(c.cap ?? 3)) } }
  if (!k) return null
  return <div className="keyRow_">
    {k.installed && !open ? <div className="kd_"><span>{$t`Key ending in ${k.last4 ?? "…"}`}{k.budget?.left != null && <> · {$t`$${k.budget.left.toFixed(2)} left`}</>}</span><button type="button" className="gh sm" onClick={() => setOpen(true)}>{$t`Change key`}</button><button type="button" className="gh sm" disabled={busy} onClick={() => void post({ remove: true }, $t`Key removed from this computer`)}>{$t`Remove key`}</button></div>
      : <form className="keyForm_" onSubmit={(e) => { e.preventDefault(); if (v.trim()) void post({ key: v.trim() }, $t`OpenRouter key saved`) }}>
        <div><input type="password" value={v} onChange={(e) => setV(e.target.value)} placeholder={$t`Paste your key`} aria-label={$t`OpenRouter key`} autoComplete="off" spellCheck={false} aria-describedby="api-key-note" aria-invalid={!!script} />
          {open && <button type="button" className="gh" onClick={() => { setOpen(false); setError("") }}>{$t`Cancel`}</button>}
          <button className="primary" disabled={busy || !v.trim()}>{busy ? $t`Checking key` : $t`Save key`}</button></div>
        <small id="api-key-note" className={script ? "errorText_" : ""} role={script ? "alert" : undefined}>{script || <>{$t`Your key stays in this computer’s password store and is only sent to OpenRouter.`} <a href="https://openrouter.ai/settings/keys" target="_blank" rel="noreferrer">{$t`Get a key`}</a></>}</small>
      </form>}
    {k.installed && <label className="spendLimit_"><span>{$t`Spending limit per video`}<small>{$t`TakeWorks stops before it goes over`}</small></span><span className="usd_">$<input inputMode="decimal" value={cap} onChange={(e) => setCap(e.target.value)} onBlur={saveCap} onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur() }} /></span></label>}
  </div>
}

/** Model and thinking level of the agent in use. Empty means the app chooses. */
function ModelPicker({ a }: { a: Agent }) {
  const ds = useModel(a.id), [typeIn, setTyped] = useState<string | null>(null)
  const name = (i: string) => (a.id === "api" && PRESETS[i]?.name) || (findModel(ds, i)?.name ?? i), installed = findModel(ds, a.model || a.default_model), effort = installed ? installed.effort : ds ? Object.keys(EFFORT_NAMES) : [], save = (model: string, m: string) => saveModel(a, ds, model, m)
  if (!ds) return <small className="dim">{$t`Loading models`}</small>
  return <div className="mh_">
    <div><span>Model</span>{typeIn === null
      ? <Pick name={$t`${a.name} model`} v={a.model} change={(v) => (v === "+" ? setTyped(a.model && !installed ? a.model : "") : void save(v, a.effort))} ds={[
        { value: "", label: $t`Auto (${name(a.default_model)})` }, ...ds.map((m) => a.id === "api" ? { value: m.id, label: name(m.id), description: PRESETS[m.id]?.about, group: PRESETS[m.id] ? $t`TakeWorks levels` : $t`All models` } : ({ value: m.id, label: m.name, group: m.old ? $t`Older models` : undefined })),
        ...(a.model && !ds.some((m) => m.id === a.model) ? [{ value: a.model, label: name(a.model), description: $t`Custom` }] : []), { value: "+", label: $t`Custom model` }]} />
      : <form onSubmit={async (e) => { e.preventDefault(); if (typeIn.trim() && await save(typeIn.trim(), a.effort)) setTyped(null) }}><input value={typeIn} onChange={(e) => setTyped(e.target.value)} onKeyDown={(e) => { if (e.key === "Escape") setTyped(null) }} placeholder={a.default_model} aria-label={$t`Model name`} autoFocus autoComplete="off" spellCheck={false} /><button className="primary sm" disabled={!typeIn.trim()}>{$t`Use`}</button><button type="button" className="gh sm" onClick={() => setTyped(null)}>{$t`Cancel`}</button></form>}</div>
    {effort.length > 0 && <div><span>{$t`Effort`}</span><Pick name={$t`Effort`} v={effort.includes(a.effort) ? a.effort : ""} change={(v) => void save(a.model, v)} ds={[{ value: "", label: $t`Auto` }, ...effort.map((m) => ({ value: m, label: EFFORT_NAMES[m] }))]} /></div>}
    {effort.length > 0 && <small>{a.id === "api" ? $t`Higher effort is more careful, but slower and costs more.` : $t`Higher effort is more careful, but slower and uses more of your plan.`}</small>}
  </div>
}

/** Remaining quota of a logged-in agent. */
function SubPackage({ a }: { a: Agent }) {
  const K = limitsOf(useQuota(a.id), a.model || a.default_model)
  return K.length ? <div className="hmc_ landscape"><PlanTick K={K} /></div> : null
}

const hasQuota = (a: Agent) => ["codex", "claude", "agy"].includes(a.id)
const label = (a: Agent) => a.id === "api" ? "OpenRouter" : a.id === "byok" ? "BYOK · OpenAI-compatible" : a.name + " CLI"

function Condition({ a }: { a: Agent }) {
  const pack_ = useQuota(a.signed_in && hasQuota(a) ? a.id : undefined)?.plan
  if (a.id === "byok") return <>{a.signed_in ? a.default_model : $t`Bring your own key`}</>
  if (a.unchecked) return <>{$t`Checking`}</>
  return <>{a.id === "api" ? (a.signed_in ? $t`Ready · pay as you go with OpenRouter` : $t`Pay as you go, no subscription needed`) : a.signed_in ? $t`Ready` : a.installed ? $t`Installed, not signed in` : $t`Not installed`}{pack_ && <> · {$t`${pack_[0].toUpperCase() + pack_.slice(1)} plan`}</>}</>
}

/** One card per agent. The open card shows what that agent needs or offers. */
export function AgentList({ c, compact }: { c: Settings; compact?: boolean }) {
  const [waiting, setWaiting] = useState(""), [seen, setSeen] = useState("")
  const choose = async (a: Agent) => {
    setSeen(a.id)
    if (!a.signed_in || a.id === c.agent || waiting) return
    setWaiting(a.id); try { patch({ settings: await call<Settings>("settings", { agent: a.id }) }) } catch { /* call already reported it */ } setWaiting("")
  }
  const open = c.agents.find((a) => a.id === (seen || c.agent)) ?? c.agents[0]!
  return <div className="agents">
    <div className="agent-cards" role="group" aria-label="Agent">{c.agents.map((a) => (
      <button type="button" key={a.id} className="agent-card" data-agent={a.id} aria-pressed={a.id === c.agent} data-open={a.id === open.id || undefined} data-off={!a.signed_in || undefined} onClick={() => void choose(a)}>
        <Effect n={a.id} /><span><b>{label(a)}</b><small><Condition a={a} /></small></span>
        {a.id === c.agent && a.signed_in ? <i className="agent-tick"><Icon n="tick" /></i> : waiting === a.id ? <small>{$t`Switching`}</small> : null}
        {!compact && a.signed_in && hasQuota(a) && <AgentBars a={a} />}
      </button>))}</div>
    {(!compact || !open.signed_in) && <div className="agent-more" key={open.id}>
      {open.id === "byok" ? <CompatibleKey /> : open.id === "api" ? <><OwnKey c={c} />{open.id === c.agent && !compact && open.signed_in && <ModelPicker a={open} />}</>
        : !open.signed_in ? <AgentSetup a={{ ...open, name: label(open) }} />
          : open.id === c.agent && <><ModelPicker a={open} />{hasQuota(open) && <SubPackage a={open} />}</>}
    </div>}
  </div>
}

/** What is left of the plan, as two thin bars on the card. The numbers are in the panel below. */
function AgentBars({ a }: { a: Agent }) {
  const K = limitsOf(useQuota(a.id), a.model || a.default_model)
  return K.length ? <span className="agent-bars">{K.map((k) => <span key={k.window + k.group}><small>{aspectName(k)}</small><i><s style={{ width: `${Math.max(2, remaining(k))}%` }} /></i><small>{remaining(k)}%</small></span>)}</span> : null
}

/** Key input box. enough: if given, show the stop button. */
export function KeyInput({ enough, done }: { enough?: () => void; done?: () => void }) {
  const [v, setV] = useState(""), [script, setError] = useState(""), [busy, setBusy] = useState(false)
  const save = async (e: FormEvent) => {
    e.preventDefault()
    if (busy || !v.trim()) return
    setBusy(true); setError("")
    try { patch({ settings: await send<Settings>("settings", { key: v.trim() }) }); setV(""); notify($t`ElevenLabs key saved`); done?.() } catch (e) { setError((e as Error).message) }
    setBusy(false)
  }
  return (
    <form onSubmit={save} className="keyForm_">
      <div><input type="password" value={v} onChange={(e) => setV(e.target.value)} placeholder={$t`Paste your key`} aria-label={$t`ElevenLabs key`} autoComplete="off" spellCheck={false} aria-describedby="voice-key-note" aria-invalid={!!script} autoFocus={!!enough} />
        {enough && <button type="button" className="gh" onClick={enough}>{$t`Cancel`}</button>}
        <button className="primary" disabled={busy || !v.trim()}>{busy ? $t`Checking key` : $t`Save key`}</button></div>
      <small id="voice-key-note" className={script ? "errorText_" : ""} role={script ? "alert" : undefined}>{script || <>{$t`Your key stays on this computer and is only sent to ElevenLabs.`} <a href="https://elevenlabs.io/app/settings/api-keys" target="_blank" rel="noreferrer">{$t`Get a key`}</a></>}</small>
    </form>
  )
}

/** Items the app can install itself, into the app's own folder. If stopped or the network drops, the next time it resumes the download. */
function InstallRow({ m, t, work }: { m: MachineItem; t?: Installing[string]; work: (item: string, stop?: boolean) => void }) {
  if (t?.st === "running") return (
    <div className="installing_">
      <div className="installBar_" role="progressbar" aria-label={$t`Installing ${serverText(m.name)}`} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.floor((t.done / t.total) * 100)}><i style={{ transform: `scaleX(${t.done / t.total})` }} /></div>
      <small>{serverText(t.jobs)}, {lift(t.done)} / {lift(t.total)}</small><button type="button" className="gh sm" onClick={() => work(m.id, true)}>{$t`Stop`}</button>
    </div>
  )
  return t?.st === "failed" ? <small className="errorText_" role="alert">{serverText(t.jobs)}</small> : null
}
const whatFor = (needs: string) => {
  switch (needs) {
    case "video": return $t`Needed before you can make videos`
    case "better Vietnamese": return $t`Optional. Hears Vietnamese more accurately, and faster`
    case "better English": return $t`Optional. Hears English more accurately, and other languages`
    case "more languages": return $t`Optional. Hears languages other than English and Vietnamese`
    default: return $t`Only needed for ${serverText(needs)} videos`
  }
}
export function ItemList({ ds, install, work }: { ds: MachineItem[]; install: Installing; work: (item: string, stop?: boolean) => void }) {
  return <>{ds.map((m) => (
    <SettingRow key={m.id} head={<Head installed={m.installed} />} name={serverText(m.name)} captions={m.installed ? undefined : whatFor(m.needs)}
      hand={!m.installed && m.install && install[m.id]?.st !== "running" && <button type="button" className="primary sm" onClick={() => work(m.id)}>{m.install.measure ? $t`Resume install` : $t`Install`} ({lift(m.install.mb * 1e6)})</button>}>
      {!m.installed && (m.fix || install[m.id]?.st) && <>{m.fix && <Command s={m.fix} />}{m.install && <InstallRow m={m} t={install[m.id]} work={work} />}</>}
    </SettingRow>))}</>
}
