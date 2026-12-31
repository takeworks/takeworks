// Sends one of the user's templates to the community. The first time, the browser connects this app and the user picks a name.
import { useEffect, useState, type FormEvent } from "react"
import { createPortal } from "react-dom"
import { Spinner } from "@/components/ui/knowns/spinner"
import { lookAtCommunity, tellCommunity, useCommunity, type Community } from "@/lib/community"
import { $t, translate } from "@/lib/i18n"
import { notify } from "@/lib/store"
import type { Template } from "@/lib/types"
import { Icon } from "./icon"
import { useBox } from "./use-box"

export function ShareTemplate({ m, done }: { m: Template; done: () => void }) {
  const { d, exit, ruler } = useBox(done), c = useCommunity(), [problem, setProblem] = useState(""), [busy, setBusy] = useState(false), [agree, setAgree] = useState(false), [name, setName] = useState("")
  const waiting = !!c?.waiting && !c.joined
  useEffect(() => {
    if (!waiting) return
    const timer = setInterval(() => void lookAtCommunity().catch(() => {}), 2000)
    return () => clearInterval(timer)
  }, [waiting])
  const run = async (work: () => Promise<Community>) => {
    if (busy) return
    setProblem(""); setBusy(true)
    try { return await work() } catch (e) { setProblem(translate((e as Error).message)) } finally { setBusy(false) }
  }
  const close = () => { if (waiting) void tellCommunity({ do: "leave" }).catch(() => {}); exit() }
  const submit = async (e: FormEvent) => {
    e.preventDefault()
    if (!c?.joined) return void run(() => tellCommunity({ do: "join" }))
    if (!c.name && !(await run(() => tellCommunity({ do: "name", name })))) return
    if (await run(() => tellCommunity({ do: "share", slug: m.slug, agree }))) { exit(); notify($t`Sent. It shows up in Community once it’s reviewed`) }
  }
  const error = problem || (c?.error ? translate(c.error) : "")
  return createPortal(
    <dialog className="sm_ share-box" {...ruler} onCancel={(e) => { e.preventDefault(); close() }} ref={d} aria-label={$t`Share this skill`}>
      <form onSubmit={(e) => void submit(e)}>
        <h2>{$t`Share this skill`}</h2>
        {!c?.joined ? waiting ? <>
          <p>{$t`Your browser just opened. Allow it only if that page shows this same code.`}</p>
          <p className="share-code" aria-label={$t`Connection code`}>{c.waiting!.code}</p>
          <p className="share-wait" role="status"><Spinner />{$t`Waiting for you to allow it.`} <a href={c.waiting!.url} target="_blank" rel="noreferrer">{$t`Open the page again`}</a></p>
        </> : <p>{$t`Sign in with your browser to send skills under your name. You don’t need an account to use the app or get skills.`}</p>
          : <>
            <p>{$t`Others will see its name, its text and the demo pictures. Your videos and reference links stay on this computer.`}</p>
            <div className="share-pictures">{m.pictures!.map((src) => <img key={src} src={src} alt="" />)}</div>
            {!c.name && <label>{$t`Name shown on your skills`}<input value={name} onChange={(e) => setName(e.target.value)} minLength={2} maxLength={40} required autoComplete="nickname" /></label>}
            <label className="share-agree"><input type="checkbox" checked={agree} onChange={(e) => setAgree(e.target.checked)} /><span>{$t`I have the right to share this skill, and anyone may use and change it for free.`}</span></label>
          </>}
        <div className="err" role="alert" hidden={!error}>{error}</div>
        <footer><button type="button" className="gh cancelled" onClick={close}>{$t`Cancel`}</button>
          {!waiting && <button className="primary" disabled={busy || (!!c?.joined && !agree)}>{busy && <Spinner />}{c?.joined ? $t`Send for review` : <><Icon n="link" />{$t`Sign in`}</>}</button>}</footer>
      </form>
    </dialog>, document.body)
}

/** What happened to a template after it was sent. */
export function ShareState({ slug }: { slug: string }) {
  const sent = useCommunity()?.shared?.[slug]
  if (!sent) return null
  const text = { waiting: $t`Waiting for review`, live: $t`Live in Community`, declined: $t`Needs changes before it can be shared`, removed: $t`Taken down from Community` }[sent.status]
  return <p className="share-state" data-state={sent.status}><b>{text}</b>{sent.note && <span>{sent.note}</span>}</p>
}
