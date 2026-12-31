// The form for a new MCP server: what was typed, what is wrong with it, what is sent
import { $t } from "./i18n"
import type { NewMcp } from "./mcp"

export interface McpForm { online: boolean; name: string; url: string; command: string; key: string; env: [name: string, value: string][] }
export const EMPTY_FORM: McpForm = { online: true, name: "", url: "", command: "", key: "", env: [] }

const HERE = ["localhost", "127.0.0.1", "[::1]"]
const isSafe = (s: string) => { try { const u = new URL(s); return u.protocol === "https:" || (u.protocol === "http:" && HERE.includes(u.hostname)) } catch { return false } }
const written = (f: McpForm) => f.env.map(([k, v]) => [k.trim(), v.trim()] as const).filter(([k, v]) => k || v)

export type FormProblems = Partial<Record<"name" | "target" | "key" | "env", string>>
export function checkForm(f: McpForm, names: string[], needsKey: boolean): FormProblems {
  const p: FormProblems = {}, name = f.name.trim().toLowerCase()
  if (!name) p.name = $t`Give it a name`
  else if (names.some((n) => n.toLowerCase() === name)) p.name = $t`You already have one with this name`
  if (f.online) {
    if (!f.url.trim()) p.target = $t`Enter its address`
    else if (!isSafe(f.url.trim())) p.target = $t`Use an address that starts with https, except on this computer`
    if (needsKey && !f.key.trim()) p.key = $t`This service needs a key`
  } else {
    if (!f.command.trim()) p.target = $t`Enter the command that starts it`
    if (written(f).some(([k]) => !/^[a-z_]\w*$/i.test(k))) p.env = $t`A name can only have letters, digits and _`
  }
  return p
}

export const toSend = (f: McpForm): NewMcp => f.online
  ? { name: f.name.trim(), url: f.url.trim(), key: f.key.trim() }
  : { name: f.name.trim(), command: f.command.trim(), env: Object.fromEntries(written(f)) }
