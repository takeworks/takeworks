import { useSyncExternalStore } from "react"
import { patch, send } from "@/lib/store"
import { shownTemplates } from "@/lib/templates"
import type { Template } from "@/lib/types"

/** The community site and this app's connection to it. */
export interface Community {
  /** false until the site exists */
  open: boolean
  site?: string
  joined?: boolean
  /** shown on shared templates; empty until the person picks one */
  name?: string
  /** the browser is asking the person to allow this app */
  waiting?: { code: string; url: string }
  error?: string
  /** what happened to the person's templates, by slug in this app */
  shared?: Record<string, { status: "waiting" | "live" | "declined" | "removed"; note: string }>
}

let now: Community | null = null
const listeners = new Set<() => void>()
const keep = (next: Community) => { now = next; listeners.forEach((f) => f()); return next }

export const useCommunity = () => useSyncExternalStore((f) => { listeners.add(f); return () => void listeners.delete(f) }, () => now)
export const lookAtCommunity = () => send<Community>("community").then(keep)
export const tellCommunity = (command: { do: "join" | "leave" } | { do: "name"; name: string } | { do: "share"; slug: string; agree: boolean }) => send<Community>("community", command).then(keep)

/** Asks the site for new templates. Without a connection the ones already here stay. */
export const refreshTemplates = () => send<{ templates: Template[] }>("community", { do: "refresh" }).then((x) => patch({ templates: shownTemplates(x.templates) }), () => {})
