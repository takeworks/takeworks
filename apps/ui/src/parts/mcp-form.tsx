// Add an MCP server: a ready-made one, or an address or command of your own
import { useId, useRef, useState, type FormEvent } from "react"
import { Button } from "@/components/ui/knowns/button"
import { Dialog } from "@/components/ui/knowns/dialog"
import { Field, Input } from "@/components/ui/knowns/input"
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { serverText } from "@/lib/format"
import { $t } from "@/lib/i18n"
import type { NewMcp, useMcp } from "@/lib/mcp"
import { EMPTY_FORM, checkForm, toSend, type McpForm } from "@/lib/new-mcp"
import { Icon } from "./icon"

export interface ReadyMade { name: string; about: string; url: string; needsKey: boolean; keyPage: string }

export function McpFormDialog({ ready, names, add, test, close }: { ready: ReadyMade | null; names: string[]; add: (x: NewMcp) => Promise<string>; test: ReturnType<typeof useMcp>["test"]; close: () => void }) {
  const id = useId(), [f, setForm] = useState<McpForm>(ready ? { ...EMPTY_FORM, name: ready.name, url: ready.url } : EMPTY_FORM)
  const [checked, setChecked] = useState(false), [busy, setBusy] = useState<"" | "test" | "add">(""), [says, setSays] = useState<{ text: string; bad?: boolean } | null>(null), round = useRef(0)
  const problems = checked ? checkForm(f, names, !!ready?.needsKey) : {}
  // an answer about the old values says nothing about the new ones
  const change = (x: Partial<McpForm>) => { round.current++; setForm({ ...f, ...x }); setSays(null); setBusy("") }
  const changeEnv = (i: number, k: string, v: string) => change({ env: f.env.map((e, j) => (j === i ? [k, v] : e)) })
  const run = async (what: "test" | "add") => {
    setChecked(true)
    if (busy || Object.keys(checkForm(f, names, !!ready?.needsKey)).length) return
    const mine = ++round.current
    setBusy(what); setSays(what === "test" ? { text: $t`Connecting. The first time can take a minute.` } : null)
    if (what === "add") {
      const error = await add(toSend(f))
      if (!error) return close()
      if (mine === round.current) setSays({ text: serverText(error), bad: true })
    } else {
      const x = await test(toSend(f))
      if (mine === round.current) setSays("error" in x ? { text: serverText(x.error), bad: true } : { text: $t`It works: ${x.tools} tool(s) found` })
    }
    if (mine === round.current) setBusy("")
  }
  return <Dialog open onOpenChange={(o) => { if (!o) close() }} sheet title={ready ? $t`Add ${ready.name}` : $t`Add a server`} description={ready?.about ?? $t`Keys stay on this computer and the agent never sees them.`}
    footer={<><Button type="button" variant="secondary" className="mr-auto" loading={busy === "test"} disabled={busy === "add"} onClick={() => void run("test")}>{$t`Try it`}</Button><Button type="button" variant="ghost" onClick={close}>{$t`Cancel`}</Button><Button type="submit" form={id} loading={busy === "add"} disabled={busy === "test"}>{$t`Add`}</Button></>}>
    <form id={id} className="mcpForm_" noValidate onSubmit={(e: FormEvent) => { e.preventDefault(); void run("add") }}>
      {!ready && <>
        <SegmentedControl size="sm" aria-label={$t`Where it runs`} value={f.online ? "web" : "here"} onValueChange={(v) => change({ online: v === "web" })} options={[{ value: "web", label: $t`Online` }, { value: "here", label: $t`On this computer` }]} />
        <Field label={$t`Name`} id={id + "name"} error={problems.name}><Input id={id + "name"} data-autofocus="" maxLength={40} autoComplete="off" value={f.name} onChange={(e) => change({ name: e.target.value })} /></Field>
        {f.online
          ? <Field label={$t`Address`} id={id + "url"} error={problems.target}><Input id={id + "url"} type="url" autoComplete="off" spellCheck={false} placeholder="https://example.com/mcp" value={f.url} onChange={(e) => change({ url: e.target.value })} /></Field>
          : <Field label={$t`Command`} id={id + "run"} error={problems.target} hint={$t`This command runs with your permissions on this computer. Only add what you trust.`}><Input id={id + "run"} autoComplete="off" spellCheck={false} placeholder="npx -y my-mcp-server" value={f.command} onChange={(e) => change({ command: e.target.value })} /></Field>}
      </>}
      {f.online && <Field label={ready?.needsKey ? $t`Key` : $t`Key (optional)`} id={id + "key"} error={problems.key}><Input id={id + "key"} type="password" data-autofocus={ready ? "" : undefined} autoComplete="off" spellCheck={false} value={f.key} onChange={(e) => change({ key: e.target.value })} /></Field>}
      {ready && <a className="mcpKeyPage_" href={ready.keyPage} target="_blank" rel="noreferrer">{$t`Get a key`}</a>}
      {!f.online && <fieldset className="mcpEnv_" aria-describedby={problems.env ? id + "env" : undefined}>
        <legend>{$t`Environment variables`}</legend>
        {f.env.map(([k, v], i) => <div key={i}>
          <Input aria-label={$t`Name of variable ${i + 1}`} autoComplete="off" spellCheck={false} placeholder="API_KEY" value={k} onChange={(e) => changeEnv(i, e.target.value, v)} />
          <Input aria-label={$t`Value of variable ${i + 1}`} type="password" autoComplete="off" value={v} onChange={(e) => changeEnv(i, k, e.target.value)} />
          <Button type="button" variant="ghost" size="sm" icon={<Icon n="trash" />} aria-label={$t`Remove variable ${i + 1}`} data-tip={$t`Remove`} onClick={() => change({ env: f.env.filter((_, j) => j !== i) })} />
        </div>)}
        {problems.env && <small id={id + "env"} role="alert" className="mcpBad_">{problems.env}</small>}
        <Button type="button" variant="ghost" size="sm" icon={<Icon n="plus" />} aria-label={$t`Add a variable`} data-tip={$t`Add a variable`} onClick={() => change({ env: [...f.env, ["", ""]] })} />
      </fieldset>}
      <p role="status" className={says?.bad ? "mcpBad_" : undefined}>{says?.text}</p>
    </form>
  </Dialog>
}
