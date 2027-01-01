// Installs an agent and signs in without a terminal. The app runs the maker's own installer; the sign-in happens in the browser
import { useEffect, useRef, useState } from "react"
import { serverText } from "@/lib/format"
import { patch, call, send, loadSettings, useStore } from "@/lib/store"
import type { Settings } from "@/lib/types"
import type { Agent } from "@/lib/model"
import { $t } from "@/lib/i18n"
import { Command } from "./setup"

interface Progress { work: "install" | "sign_in"; state: "running" | "done" | "failed"; line: string; address: string | null }
type AllProgress = Partial<Record<string, Progress>>
/** Its page can show a code that has to come back here. The others hand it over by themselves. */
const SHOWS_CODE = ["claude"]

export function AgentSetup({ a }: { a: Agent }) {
  const [all, setAll] = useState<AllProgress>({}), [code, setCode] = useState(""), [sent, setSent] = useState(false), t = all[a.id], running = t?.state === "running", active = useStore((s) => s.settings?.agent), before = useRef<string>(undefined)
  const order = (order: object | "stop") => { setSent(false); void call<AllProgress>("agent-setup", { agent: a.id, order }).then(setAll, () => {}) }
  useEffect(() => { send<AllProgress>("agent-setup").then(setAll, () => {}) }, [a.id])
  useEffect(() => {
    if (!running) return
    const h = setInterval(() => send<AllProgress>("agent-setup").then(setAll, () => {}), 1000)
    return () => clearInterval(h)
  }, [running])
  useEffect(() => {
    if (before.current === "running" && t?.state === "done") void (async () => {
      await loadSettings()
      // somebody who just set this agent up wants to use it, unless another one already works
      const c = await send<Settings>("settings").catch(() => null)
      if (c && active !== a.id && !c.agents.find((x) => x.id === active)?.signed_in) patch({ settings: await call<Settings>("settings", { agent: a.id }).catch(() => c) })
    })()
    before.current = t?.state
  }, [t?.state])

  if (running && t) return <div className="agent-setup" aria-live="polite">
    <div className="agent-setup-now"><i className="agent-setup-spin" aria-hidden /><span><b>{t.work === "install" ? $t`Installing ${a.name}` : $t`Sign in in your browser`}</b>
      <small>{t.work === "install" ? t.line || $t`Downloading the installer` : $t`The ${a.name} sign-in page is open. Come back here when you’re done.`}</small></span>
      <button type="button" className="gh sm" onClick={() => order("stop")}>{$t`Stop`}</button></div>
    {t.work === "sign_in" && <>
      {t.address && <p className="agent-setup-page">{$t`No page opened?`} <a href={t.address} target="_blank" rel="noreferrer">{$t`Open the sign-in page`}</a></p>}
      {SHOWS_CODE.includes(a.id) && t.address && <form className="keyForm_" onSubmit={(e) => { e.preventDefault(); if (code.trim()) { order({ code: code.trim() }); setCode(""); setSent(true) } }}>
        <div><input value={code} onChange={(e) => setCode(e.target.value)} placeholder={$t`If the page shows a code, paste it here`} aria-label={$t`Sign-in code for ${a.name}`} autoComplete="off" spellCheck={false} />
          <button className="primary" disabled={!code.trim()}>{$t`Send code`}</button></div>
        {sent && <small>{$t`Code sent. Waiting for ${a.name}`}</small>}
      </form>}
    </>}
  </div>

  return <div className="agent-setup">
    {!a.installed && (a.id === "grok" || a.id === "cursor") ? <p>
      {$t`Install ${a.name} and make sure the command is on PATH.`} <code>{a.id === "grok" ? "grok" : "cursor-agent"}</code>
      {" · "}<a target="_blank" rel="noreferrer" href={a.id === "grok" ? "https://x.ai/cli" : "https://cursor.com/cli"}>{$t`Installation guide`}</a>
      {" "}<button type="button" className="sub sm" onClick={() => void loadSettings()}>{$t`Check again`}</button>
    </p> : <>
    <p>{a.installed ? $t`${a.name} is on this computer and only needs you to sign in.` : $t`${a.name} is not on this computer yet. TakeWorks runs its maker’s official installer, then opens the sign-in page.`}</p>
    {t?.state === "failed" && <p className="errorText_" role="alert">{serverText(t.line)}</p>}
    <div><button type="button" className="primary" onClick={() => order({ start: a.installed ? "sign_in" : "install" })}>{a.installed ? $t`Sign in to ${a.name}` : $t`Install ${a.name} and sign in`}</button></div></>}

    {a.fix && <details><summary>{$t`Do it yourself in Terminal`}</summary><Command s={a.fix} /></details>}
  </div>
}
