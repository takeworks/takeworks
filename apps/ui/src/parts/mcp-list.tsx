// The MCP servers the agent can use: one settings row each, its tools below
import { useId, useState } from "react"
import { Button } from "@/components/ui/knowns/button"
import { Dialog } from "@/components/ui/knowns/dialog"
import { serverText } from "@/lib/format"
import { $t } from "@/lib/i18n"
import type { ExternalTool, McpServer, useMcp } from "@/lib/mcp"
import { Icon } from "./icon"
import { McpFormDialog, type ReadyMade } from "./mcp-form"
import { Pick } from "./pick"
import { SettingRow } from "./setup"
import { Toggle } from "./toggle"

type Mcp = ReturnType<typeof useMcp>
type Change = (x: object) => Promise<boolean>

function ago(at: number) {
  const m = Math.floor((Date.now() - at) / 6e4)
  return m < 1 ? $t`just now` : m < 60 ? $t`${m} min ago` : $t`${Math.floor(m / 60)} hr ago`
}

function ToolRow({ t, lock, change }: { t: ExternalTool; lock: boolean; change: Change }) {
  const set = (v: string) => void change({ tools: t.name, ...(v === "off" ? { enabled_tool: false } : { enabled_tool: true, ask: v === "ask" }) })
  return <li>
    <div><b>{t.name}</b><small>{t.read_only ? $t`only reads` : $t`can change data`}{t.description && <> · {t.description}</>}</small></div>
    <fieldset disabled={lock}><Pick name={$t`When the agent may use ${t.name}`} v={!t.enabled ? "off" : t.ask ? "ask" : "always"} change={set} drawer ds={[{ value: "off", label: $t`Off` }, { value: "ask", label: $t`Ask first` }, { value: "always", label: $t`Always|allow` }]} /></fieldset>
  </li>
}

function ServerRow({ s, projects, change, remove }: { s: McpServer; projects: { id: string; name: string }[]; change: Change; remove: () => void }) {
  const [open, setOpen] = useState(false), [busy, setBusy] = useState(false), below = useId(), bad = s.enabled && !!s.problem
  const connect = async () => { setBusy(true); await change({ probe: true }); setBusy(false) }
  const about = busy ? $t`Connecting` : bad ? serverText(s.problem!) : !s.enabled ? $t`Off` : <>{s.tools.length ? $t`${s.tools.length} tool(s)` : $t`This server has no tools`} · {s.used ? $t`Used ${ago(s.used)}` : $t`Not used since the app opened`}</>
  return <SettingRow name={s.name} captions={<span role="status" className={bad && !busy ? "mcpBad_" : undefined}>{about}</span>} hand={<>
    <Button size="sm" variant="ghost" className="mcpOpen_" icon={<Icon n="chevron" />} aria-expanded={open} aria-controls={below} aria-label={$t`Tools of ${s.name}`} data-tip={$t`Tools of ${s.name}`} onClick={() => setOpen(!open)} />
    <Toggle enabled={s.enabled} name={$t`Turn on ${s.name}`} change={(b) => void change({ enabled: b })} />
  </>}>
    <div id={below} hidden={!open} className="mcpMore_">
      <div className="mcpAt_"><code>{s.kind === "http" ? s.url : s.command.join(" ")}</code>
        <Button size="sm" variant="ghost" icon={<Icon n="renew" />} loading={busy} disabled={!s.enabled} aria-label={$t`Connect again`} data-tip={$t`Connect again`} onClick={() => void connect()} />
        <Button size="sm" variant="ghost" icon={<Icon n="trash" />} aria-label={$t`Remove ${s.name}?`} data-tip={$t`Remove`} onClick={remove} /></div>
      {projects.length > 0 && <div className="mcpFor_" role="group" aria-label={$t`Use for`}><span>{$t`Use for`}</span>
        <button type="button" aria-pressed={!s.projects.length} onClick={() => void change({ projects: [] })}>{$t`All videos|scope`}</button>
        {projects.map((p) => <button type="button" key={p.id} aria-pressed={s.projects.includes(p.id)} onClick={() => void change({ projects: s.projects.includes(p.id) ? s.projects.filter((x) => x !== p.id) : [...s.projects, p.id] })}>{p.name}</button>)}
      </div>}
      {s.tools.length > 0 && <ul className="mcpTools_">{s.tools.map((t) => <ToolRow key={t.name} t={t} lock={!s.enabled} change={change} />)}</ul>}
    </div>
  </SettingRow>
}

export function McpList({ mcp, servers, readyMade, projects }: { mcp: Mcp; servers: McpServer[]; readyMade: ReadyMade[]; projects: { id: string; name: string }[] }) {
  const [adding, setAdding] = useState<ReadyMade | "own" | null>(null), [removing, setRemoving] = useState<McpServer | null>(null)
  const plus = (label: string, what: ReadyMade | "own") => <Button size="sm" variant="ghost" icon={<Icon n="plus" />} aria-label={label} data-tip={label} onClick={() => setAdding(what)} />
  return <div className="settingsBlock_">
    {servers.map((s) => <ServerRow key={s.id} s={s} projects={projects} change={(x) => mcp.edit({ id: s.id, ...x })} remove={() => setRemoving(s)} />)}
    {readyMade.map((r) => <SettingRow key={r.name} name={r.name} captions={r.about} hand={plus($t`Add ${r.name}`, r)} />)}
    <SettingRow name={$t`Custom MCP`} captions={$t`A web address, or a command that runs on this computer`} hand={plus($t`Add a server`, "own")} />
    {adding && <McpFormDialog ready={adding === "own" ? null : adding} names={servers.map((s) => s.name)} add={mcp.add} test={mcp.test} close={() => setAdding(null)} />}
    <Dialog open={!!removing} onOpenChange={(o) => { if (!o) setRemoving(null) }} size="sm" title={$t`Remove ${removing?.name}?`} description={$t`The agent can no longer use its tools. The key saved here is deleted too.`}
      footer={<><Button variant="ghost" onClick={() => setRemoving(null)}>{$t`Cancel`}</Button><Button variant="destructive" onClick={() => { void mcp.edit({ id: removing!.id, remove: true }); setRemoving(null) }}>{$t`Remove`}</Button></>} />
  </div>
}
