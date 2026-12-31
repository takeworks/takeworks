// MCP: external tools plugged into the app, and letting other apps call into TakeWorks
import { useEffect, useState } from "react"
import { call, send } from "./store"

export interface ExternalTool { name: string; description: string; /** read only, changes nothing */ read_only: boolean; enabled: boolean; /** asks before each call */ ask: boolean }
export interface McpServer { id: string; name: string; kind: "http" | "command"; url: string; command: string[]; has_key: boolean; env: string[]; enabled: boolean; projects: string[]; tools: ExternalTool[]; /** why it could not be reached the last time */ problem: string | null; /** last call, in milliseconds */ used: number | null }
export interface McpList { servers: McpServer[]; exposed: boolean }
export interface NewMcp { name: string; url?: string; command?: string; key?: string; env?: Record<string, string> }

/** null: loading, or an old app version doesn't have this part yet. */
export function useMcp() {
  const [d, patch] = useState<McpList | null>(null)
  useEffect(() => { let leftover = true; send<McpList>("mcp").then((x) => { if (leftover && x?.servers) patch(x) }, () => {}); return () => { leftover = false } }, [])
  return {
    d,
    /** Change one option. On error, call reports it itself, and the list then says why. */
    edit: (x: object) => call<McpList>("mcp", x).then((y) => { patch(y); return true }, async () => { await send<McpList>("mcp").then(patch, () => {}); return false }),
    /** Add a server. The error is returned, to show in the form. */
    add: (x: NewMcp) => send<McpList>("mcp", { add: x }).then((y) => { patch(y); return "" }, (e: Error) => e.message),
    /** Connect once and count its tools, without keeping it. */
    test: (x: NewMcp): Promise<{ tools: number } | { error: string }> => send<{ tools: number }>("mcp", { test: x }).catch((e: Error) => ({ error: e.message })),
  }
}
