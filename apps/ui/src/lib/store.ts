// Shared app state and how it talks to the server
import { useSyncExternalStore } from "react"
import { flushSync } from "react-dom"
import { serverText } from "./format"
import { shownTemplates } from "./templates"
import type { Settings, ViewMode, Project, SharedStyle, Note, TemplateJob, Outcome, Template, Video, VideoBrief } from "./types"
import type { Clip, LinkedFolder } from "./footage"
import { changeKept, turnTo } from "./notes"
import { $t, setLang, LANG } from "@/lib/i18n"
import { hasAgent } from "./has-agent"

interface Store {
  id: string | null; page: "start" | "library" | "store" | "footage" | "settings" | "welcome"; /** open page inside Settings */ settingsPage: string; settings: Settings | null; p: Video | null; ds: VideoBrief[]; view: ViewMode; before: boolean; notes: Note[]; open: ReadonlySet<string>
  templates: Template[]; templateTab: "own" | "built" | "shared"; /** template open as a full page */ openTemplate: string | null; /** template jobs running in the background */ learned: TemplateJob | null; projectList: Project[]; shared: SharedStyle; libraryTab: "video" | "style" | "footage"; clips: Clip[]; folders: LinkedFolder[]; /** the system is asking for a folder */ linking: boolean; /** a file being added */ adding: { name: string; part: number } | null; openProject: string | null; lost: boolean; /** video that just finished while the user was elsewhere */ justDone: Readonly<Record<string, Outcome>>; notify: { k: number; s: string; onUndo?: () => void } | null; narrow: boolean; scenesCompact: boolean; drawer: boolean
}
let s: Store = {
  id: null, page: "start", settingsPage: "", settings: null, p: null, ds: [], view: "chat", before: false, notes: [], open: new Set(), templates: [], templateTab: "own", openTemplate: null, learned: null, projectList: [], shared: { who: "", rules: [] }, libraryTab: "video", clips: [], folders: [], linking: false, adding: null, openProject: localStorage.skProject || null, lost: false, // da: the open project, null means all
  notify: null, justDone: {},
  narrow: false, scenesCompact: false, drawer: false, // narrow, scenesCompact: sidebar, the Scenes panel shows only images (written by lib/panels.ts); drawer: sidebar being dragged open
}
const transcribe = new Set<() => void>()
export const subscribe = (f: () => void) => (transcribe.add(f), () => void transcribe.delete(f))
export const read = () => s
/** Edited on a timeline. A video filled in from a form has no agent either, but keeps the usual workspace. */
export const hasTimeline = (p?: { by_hand?: boolean; fill_in_skill?: string | null } | null) => !!p?.by_hand && !p.fill_in_skill
const briefOf = (x: Store) => x.p ?? x.ds.find((p) => p.id === x.id)
/** A video made by hand has nobody to chat with until an agent is connected. */
export const hasChat = (x: Store) => !hasTimeline(briefOf(x)) || hasAgent(x.settings)
/** Chat or Studio, as it is shown. */
export const shownView = (x: Store): ViewMode => (hasChat(x) ? x.view : "studio")
let usual: ViewMode = "chat" // what the user chose last. A video made by hand opens in Studio and leaves this alone
const firstView = (p?: VideoBrief | Video | null): ViewMode => (hasTimeline(p) ? "studio" : usual)
export const patch = (d: Partial<Store>) => { s = { ...s, ...d }; transcribe.forEach((f) => f()) }
export const useStore = <T,>(choices: (s: Store) => T) => useSyncExternalStore(subscribe, () => choices(s))

let offset = 0 // server time minus browser time
export const elapsed = (started: number) => Date.now() / 1000 + offset - started

let noticeTimer = 0
/** onUndo: what the Undo button does, when there is one. */
export const notify = (t: string, onUndo?: () => void) => {
  clearTimeout(noticeTimer)
  patch({ notify: { k: s.notify?.k ?? Date.now(), s: t, onUndo } })
  noticeTimer = window.setTimeout(() => patch({ notify: null }), onUndo ? 6000 : 3500)
}

export async function send<T>(u: string, d?: unknown): Promise<T> {
  const r = await fetch("/api/" + u, d === undefined ? {} : { method: "POST", headers: { "Content-Type": "application/json", "X-SK": "1" }, body: JSON.stringify(d) })
  const j = await r.json()
  if (!r.ok) throw Error(serverText(j.error) || $t`Something went wrong`)
  return j
}
export const call = <T,>(u: string, d?: unknown) => send<T>(u, d).catch((e: Error) => { notify(e.message); throw e })
/** Command for the open video. Returns true if done, so the caller knows to restore what was already shown. */
export const work = (a: string, d: unknown = {}) => workOn(s.id, a, d)
/** The same after a wait: it is for the video it was meant for, whichever is open by then. */
export const workOn = (id: string | null, a: string, d: unknown = {}) => call<Video>(`${id}/${a}`, d).then((p) => (accept(p, true), true), () => false)

/** Changes the notes of a video, open or not. */
export const changeNotes = (id: string, f: (L: Note[]) => Note[]) => { if (s.id === id) patch({ notes: f(s.notes) }); else changeKept(id, f) }

export const receiveVideo = (p: Video) => accept(p, true)
function accept(p: Video, ep = false) {
  if (p.id !== s.id) return
  offset = p.now - Date.now() / 1000
  if (!ep && s.p && s.p.v === p.v && s.p.running === p.running) return
  patch({ p, ...(p.review ? {} : { before: false }), ...(s.p ? {} : { view: firstView(p) }) })
  if (s.openProject && s.openProject !== (p.project ?? null)) setProject(p.project ?? null) // opening a video from another project makes the list on the left follow
  void loadList()
}
let lastList = ""
export async function loadList() {
  const ds = await fetch("/api/videos").then((r) => (r.ok ? (r.json() as Promise<VideoBrief[]>) : Promise.reject()))
  const k = JSON.stringify(ds)
  if (k === lastList) return
  lastList = k
  patch({ ds, justDone: computeJustDone(s.ds, ds) })
}
/** Compare the old and new lists: a video that just stopped running while the user isn't watching it gets remembered so we can notify. If the user stopped it themselves, skip it. */
function computeJustDone(old: VideoBrief[], fresh: VideoBrief[]) {
  const justDone: Record<string, Outcome> = {}, before = new Set(old.filter((p) => p.running).map((p) => p.id))
  for (const p of fresh) {
    if (p.running || p.id === s.id) continue
    const k = before.has(p.id) ? (p.error && !p.needs_user ? "stuck" : p.waiting || p.error ? "waiting" : p.done ? "done" : undefined) : s.justDone[p.id]
    if (k) justDone[p.id] = k
  }
  return justDone
}
export const clearJustDone = (id: string) => { const { [id]: _, ...justDone } = s.justDone; patch({ justDone }) }
const readSettings = (check = "") => send<Settings>("settings" + check).then((settings) => { if (settings.lang && settings.lang !== LANG) return setLang(settings.lang); patch({ settings }) }, () => {}) // if the language is changed in another window, this window follows
/** What was known last shows at once. Then every agent is asked again, and each answer takes its place as it comes. */
export async function loadSettings() {
  if (!s.settings) await readSettings()
  await Promise.all(s.settings?.agents.map((a) => readSettings("?check=" + a.id)) ?? [])
}
export const loadTemplates = () => send<Template[]>("templates").then((templates) => patch({ templates: shownTemplates(templates) }), () => {})

export const setProject = (openProject: string | null) => { if (openProject) localStorage.skProject = openProject; else delete localStorage.skProject; if (openProject !== s.openProject) patch({ openProject }) }
export const loadProjects = () => (void send<SharedStyle>("style").then((shared) => patch({ shared }), () => {}), send<Project[]>("projects").then((projectList) => { patch({ projectList }); if (s.openProject && !projectList.some((d) => d.id === s.openProject)) { setProject(null); if (!s.id && s.page === "library") go("video") } }, () => {}))

let timer = 0
async function pace() {
  clearTimeout(timer)
  const id = s.id
  try {
    if (id) accept(await fetch("/api/" + id).then((r) => (r.ok ? r.json() : Promise.reject())))
    else await loadList()
    if (s.lost) patch({ lost: false })
  } catch { if (!s.lost) patch({ lost: true }) }
  clearTimeout(timer)
  timer = window.setTimeout(pace, live ? 15000 : s.p?.running || !s.id ? 1000 : 2500)
}

// The server reports changes right away, even when the user gives a command from the terminal. If this channel is lost, it goes back to regular polling.
let live = false, stream0: EventSource | null = null, listTimer = 0
function openStream() {
  if (stream0 || document.hidden) return
  stream0 = new EventSource("/api/events")
  stream0.onopen = () => { live = true; void pace(); if (s.id) void loadList().catch(() => {}) } // while the tab is hidden, another video may have finished
  stream0.onerror = () => { live = false; stream0?.close(); stream0 = null; void pace(); setTimeout(openStream, 2000) }
  stream0.onmessage = (m) => {
    const x = JSON.parse(m.data) as { id?: string; footage?: 1; screen?: 1; projects?: 1; templates?: 1; open?: string; view?: ViewMode | null }
    if (x.open) { if (x.open !== s.id) go("v/" + x.open); if (x.view) { const w = x.view; setTimeout(() => view(w), 60) } }
    else if (x.footage) void fetch("/api/footage").then((r) => r.json()).then((clips) => patch({ clips }), () => {}).then(() => fetch("/api/footage-folders")).then((r) => r.json()).then((folders) => Array.isArray(folders) && patch({ folders }), () => {})
    else if (x.screen) dispatchEvent(new Event("screen-changed"))
    else if (x.projects) void loadProjects()
    else if (x.templates) void loadTemplates()
    else if (x.id === s.id) void pace()
    else { clearTimeout(listTimer); listTimer = window.setTimeout(() => void loadList().catch(() => {}), 200) }
  }
}
const pauseStream = () => { if (document.hidden) { stream0?.close(); stream0 = null; live = false } else openStream() } // when the tab is hidden, release the connection, since the browser only allows six at a time

// ---- moving between screens
export const go = (h: string) => { location.hash = h }
/** The idea writing page. A new video goes into whichever project is open. */
export const goHome = () => go("start")
function followHash() {
  const id = location.hash.match(/^#v\/([\w-]+)$/)?.[1] ?? null, openProject = location.hash.match(/^#project\/([\w-]+)$/)?.[1]
  const tv = !!openProject || location.hash === "#video"
  if (tv) setProject(openProject ?? null)
  if (id && s.justDone[id]) clearJustDone(id)
  patch({ id, view: firstView(s.ds.find((p) => p.id === id)), settingsPage: location.hash.match(/^#settings\/(\w+)$/)?.[1] ?? "", page: tv ? "library" : location.hash === "#templates" ? "store" : location.hash === "#footage" ? "footage" : location.hash.startsWith("#settings") ? "settings" : location.hash === "#welcome" ? "welcome" : "start", p: null, notes: turnTo(s.id, s.notes, id), before: false, open: new Set(), drawer: false })
  void pace()
}
export function begin() { if (!location.hash) void send<{ fresh: boolean }>("welcome").then((x) => { if (x.fresh) go("welcome") }, () => {}) // first time opening the app
  addEventListener("hashchange", followHash); addEventListener("visibilitychange", pauseStream); openStream(); void loadList().catch(() => {}); void loadSettings(); followHash(); void loadProjects() }

/** The template just picked in the library, put into the input box when the first page opens. */
export const carry = { templates: "", idea: "", fillIn: "", files: [] as File[], /** code of a song for their timeline */ song: "", /** what to do with these files, sent once they are on the timeline */ ask: null as Record<string, unknown> | null }
export const useTemplate = (name: string) => { carry.templates = name; goHome() }
export const useFillInTemplate = (slug: string) => { carry.fillIn = slug; goHome() }

/** The work screen attaches here to measure the old spot, then lets the frame fly to the new spot. */
export const modeGlide: { measure?: () => () => void } = {}
export function view(w: ViewMode) {
  if (!hasTimeline(briefOf(s))) usual = w
  if (w === s.view || !s.id) return
  const after = modeGlide.measure?.()
  flushSync(() => patch({ view: w, drawer: false }))
  after?.()
}
export const toggleOpen = (k: string) => { const open = new Set(s.open); if (!open.delete(k)) open.add(k); patch({ open }) }

/** Where the text was in the input box, so the bubble flies up from that exact spot. */
export const fly: { started: { x: number; y: number; at: number } | null } = { started: null }
export const rememberSpot = (e: HTMLElement) => { const r = e.getBoundingClientRect(); fly.started = { x: r.left + 16, y: r.top + 12, at: Date.now() } }
