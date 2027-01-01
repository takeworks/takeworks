// Button to pick the agent, model and thinking level right in the message box
import { useEffect, useState } from "react"
import { Menu, type MenuItem, type MenuSection } from "@/components/ui/knowns/menu"
import { go, loadSettings, useStore } from "@/lib/store"
import { PRESETS, changeAgent, saveModel, EFFORT_NAMES, findModel, useModel } from "@/lib/model"
import { $t } from "@/lib/i18n"
import { Icon } from "./icon"
import { Effect } from "./effect"
import { CellButton } from "./cell-button"

export function ModelButton({ lock }: { lock?: boolean }) {
  const c = useStore((s) => s.settings), [open, setOpen] = useState(false), a = c?.agents.find((x) => x.id === c.agent), ds = useModel(a?.id)
  useEffect(() => { if (!c) void loadSettings() }, [])
  if (!c || !a) return null
  const api = a.id === "api", name = (i: string) => (api && PRESETS[i]?.name) || (findModel(ds, i)?.name ?? i), current = findModel(ds, a.model || a.default_model), effort = current?.effort ?? []
  const animate = (m: { id: string; name: string }): MenuItem => ({ id: "m:" + m.id, label: name(m.id), kind: "radio", checked: a.model === m.id })
  const old = ds?.filter((m) => m.old) ?? [], isReady = c.agents.filter((x) => x.signed_in || x.id === a.id)
  const sections: MenuSection[] = [
    { id: "model", label: a.name, items: !ds ? [{ id: "waiting", label: $t`Loading models`, disabled: true }] : [
      { id: "m:", label: $t`Auto (${name(a.default_model)})`, kind: "radio", checked: !a.model }, ...ds.filter((m) => (api ? !!PRESETS[m.id] : !m.old)).map(animate),
      ...(a.model && !ds.some((m) => m.id === a.model) ? [animate({ id: a.model, name: name(a.model) })] : []),
      ...(old.length ? [{ id: "old", label: $t`Older models`, items: old.map(animate) }] : [])] },
    { id: "manual_edits", items: [
      ...(effort.length ? [{ id: "effort", label: $t`Effort`, shortcut: effort.includes(a.effort) ? EFFORT_NAMES[a.effort] : $t`Auto`, items: [{ id: "u:", label: $t`Auto`, kind: "radio" as const, checked: !effort.includes(a.effort) }, ...effort.map((m) => ({ id: "u:" + m, label: EFFORT_NAMES[m], kind: "radio" as const, checked: a.effort === m }))] }] : []),
      ...(isReady.length > 1 ? [{ id: "agent", label: $t`Switch agent`, items: isReady.map((x) => ({ id: "a:" + x.id, label: x.name, icon: <Effect n={x.id} />, kind: "radio" as const, checked: x.id === a.id })) }] : []),
      { id: "cd", label: $t`Open Settings` }] },
  ]
  if (a.id === "byok") sections.shift()
  const choices = (i: MenuItem) => {
    const v = i.id.slice(2)
    if (i.id === "cd") go("settings/agent"); else if (i.id.startsWith("m:")) void saveModel(a, ds, v, a.effort); else if (i.id.startsWith("u:")) void saveModel(a, ds, a.model, v); else if (i.id.startsWith("a:") && v !== a.id) void changeAgent(v)
  }
  const wording = name(a.model || a.default_model), m = a.effort && effort.includes(a.effort) ? EFFORT_NAMES[a.effort] : ""
  return (
    <Menu aria-label={$t`Model and reasoning`} align="end" items={sections} onSelect={choices} open={open} onOpenChange={setOpen} trigger={
      <CellButton music={lock ? $t`Wait for the agent to finish` : $t`Model and reasoning`} disabled={lock} aria-label={$t`Model: ${wording}`} className="nm_">
        <span className="nmc_"><Effect n={a.id} /><span>{wording}</span>{m && <i>{m}</i>}<Icon n="textV" /></span>
      </CellButton>} />
  )
}
